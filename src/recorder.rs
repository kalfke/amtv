//! Turns the packet stream into complete laps.

use crate::protocol::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The game sends the official lap time a short time after the car crosses the line.
const OFFICIAL_TIME_WAIT_MS: u64 = 3_000;
const SESSION_GAP_MS: u64 = 30 * 60 * 1000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LapMeta {
    /// The store sets this value.
    #[serde(default)]
    pub id: String,
    /// Unix time in milliseconds.
    pub recorded_at: u64,
    pub session_id: u64,
    pub session: String,
    pub track: String,
    pub layout: String,
    pub track_length: f32,
    pub car: String,
    pub class: String,
    pub driver: String,
    pub lap: u8,
    pub time: f32,
    /// Empty if the app did not see both sector lines.
    pub sectors: Vec<f32>,
    pub valid: bool,
    /// The car was in the pit lane during the lap.
    pub pit: bool,
    pub top_speed: f32,
    pub fuel_used: f32,
    pub ambient: i8,
    pub track_temp: i8,
    pub rain: u8,
    /// The user imported this lap from a file.
    #[serde(default)]
    pub imported: bool,
}

macro_rules! channels {
    ($($name:ident),*) => {
        /// One value for each sample in each channel.
        #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
        pub struct Channels { $(pub $name: Vec<f32>),* }
        impl Channels {
            pub fn len(&self) -> usize { self.time.len() }
            pub fn clear(&mut self) { $(self.$name.clear();)* }
            /// True if all channels have the same length.
            pub fn is_consistent(&self) -> bool { $(self.$name.len() == self.len())&&* }
        }
    };
}
channels!(
    time, dist, speed, throttle, brake, clutch, steer, gear, rpm, lat_g, long_g, x, z, fuel, tyre_fl, tyre_fr, tyre_rl,
    tyre_rr, brake_fl, brake_fr, brake_rl, brake_rr
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lap {
    pub meta: LapMeta,
    pub channels: Channels,
}

/// The current state of the car, for the live page.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Live {
    pub playing: bool,
    pub track: String,
    pub layout: String,
    pub track_length: f32,
    pub car: String,
    pub class: String,
    pub driver: String,
    pub session: &'static str,
    pub lap: u8,
    pub race_position: u8,
    pub time: f32,
    pub last: f32,
    pub best: f32,
    pub valid: bool,
    pub pit: bool,
    pub dist: f32,
    pub x: f32,
    pub z: f32,
    pub speed: f32,
    pub throttle: f32,
    pub brake: f32,
    pub clutch: f32,
    pub steer: f32,
    pub gear: i8,
    pub rpm: u16,
    pub max_rpm: u16,
    pub fuel: f32,
    pub tyre_temp: [u8; 4],
    pub tyre_wear: [f32; 4],
    pub brake_temp: [i16; 4],
    pub ambient: i8,
    pub track_temp: i8,
}

struct Buffer {
    viewed: usize,
    number: u8,
    sector: u8,
    splits: Vec<f32>,
    valid: bool,
    pit: bool,
    ch: Channels,
}

struct Pending {
    lap: Lap,
    viewed: usize,
    deadline: u64,
}

#[derive(Default)]
pub struct Recorder {
    telemetry: Telemetry,
    race: Race,
    game: GameState,
    participant: Participant,
    names: Vec<String>,
    zero_based_pages: bool,
    vehicles: HashMap<u16, (String, u32)>,
    classes: HashMap<u32, String>,
    stats: Vec<LapStats>,
    /// The official time that belongs to an earlier lap.
    used_official: f32,
    current: Option<Buffer>,
    pending: Option<Pending>,
    session: Option<(String, u64, u64)>,
}

impl Recorder {
    /// Handles 1 packet. Returns a lap when the lap is complete.
    pub fn handle(&mut self, packet: Packet, now: u64) -> Option<Lap> {
        match packet {
            Packet::Telemetry(t) => self.telemetry = *t,
            Packet::Race(r) => {
                if r != self.race {
                    self.current = None;
                    self.race = r;
                }
            }
            Packet::GameState(g) => {
                if g.session != self.game.session {
                    self.current = None;
                }
                self.game = g;
            }
            Packet::Participants { page, names } => {
                self.zero_based_pages |= page == 0;
                let page = if self.zero_based_pages { page } else { page - 1 } as usize;
                if page * NAMES_PER_PACKET < MAX_PARTICIPANTS {
                    self.names.resize(MAX_PARTICIPANTS, String::new());
                    self.names[page * NAMES_PER_PACKET..][..NAMES_PER_PACKET].clone_from_slice(&names);
                }
            }
            Packet::Vehicles(list) => {
                self.vehicles.extend(list.into_iter().map(|v| (v.index, (v.name, v.class))));
            }
            Packet::Classes(list) => self.classes.extend(list),
            Packet::TimeStats(stats) => self.stats = stats,
            Packet::Timings(t) => {
                let viewed = self.telemetry.viewed.max(0) as usize;
                if let Some(p) = t.participants.get(viewed) {
                    self.participant = *p;
                    self.sample(viewed, now);
                }
            }
        }
        self.poll(now)
    }

    /// Returns the waiting lap when its official time is known, or when the wait is over.
    pub fn poll(&mut self, now: u64) -> Option<Lap> {
        let p = self.pending.as_mut()?;
        let official = self.stats.get(p.viewed).map_or(0.0, |s| s.last);
        if official > 0.0 && official != self.used_official && (official - p.lap.meta.time).abs() < 0.5 {
            p.lap.meta.time = official;
        } else if now < p.deadline {
            return None;
        }
        self.used_official = official;
        let mut lap = self.pending.take()?.lap;
        let m = &mut lap.meta;
        if let [s1, s2, s3] = m.sectors[..] {
            m.sectors[2] = m.time - s1 - s2;
            if s3 <= 0.0 || m.sectors[2] <= 0.0 {
                m.sectors.clear();
            }
        }
        Some(lap)
    }

    fn sample(&mut self, viewed: usize, now: u64) {
        let p = self.participant;
        if self.game.game != PLAYING {
            return;
        }
        if p.time < 0.0 || self.race.track_length <= 0.0 {
            self.current = None;
            return;
        }
        if self.current.as_ref().is_some_and(|b| b.viewed != viewed) {
            self.current = None;
        }
        let rolled = self.current.as_ref().is_some_and(|b| {
            let last = b.ch.time.last().copied().unwrap_or(0.0);
            b.number != p.lap || p.time < last - 0.5
        });
        if rolled && let Some(done) = self.current.take() {
            self.finish(done, now);
        }

        let length = self.race.track_length;
        let t = &self.telemetry;
        let buf = self.current.get_or_insert_with(|| Buffer {
            viewed,
            number: p.lap,
            sector: p.sector,
            splits: vec![],
            valid: true,
            pit: false,
            ch: Channels::default(),
        });
        let raw = p.lap_distance as f32 + 0.5;
        // An official time that is present in the first part of a lap belongs to an earlier lap.
        if self.pending.is_none() && p.time > 5.0 && raw < length * 0.9 {
            self.used_official = self.stats.get(viewed).map_or(0.0, |s| s.last);
        }
        let dist = match (buf.ch.time.last(), buf.ch.dist.last()) {
            // The game repeats a value when it is paused.
            (Some(&time), _) if p.time <= time => return,
            (Some(&time), Some(&dist)) => {
                if raw < dist - length / 2.0 {
                    if buf.ch.dist[0] < length * 0.05 {
                        // The lap is complete. The game changes the lap number some ticks after the distance.
                        return;
                    }
                    // The car crossed the line after the start of a race. Drop the samples from the grid.
                    buf.ch.clear();
                    raw
                } else {
                    // The game rounds the distance to 1 m. Use the speed to get a smooth value.
                    let guess = dist + t.speed * (p.time - time);
                    let guess = if (guess - raw).abs() > 3.0 { raw } else { guess + (raw - guess) * 0.03 };
                    guess.max(dist)
                }
            }
            _ => raw,
        };

        // Ignore a sector change at the start: the game can update the sector a short time after the line.
        if p.sector != buf.sector {
            if p.time > 2.0 && raw < length * 0.98 {
                buf.splits.push(p.time);
            }
            buf.sector = p.sector;
        }
        buf.valid &= !p.lap_invalid;
        buf.pit |= p.pit_mode != 0;

        let pos = if t.position == [0.0; 3] { p.position } else { t.position };
        let c = &mut buf.ch;
        c.time.push(p.time);
        c.dist.push(round(dist, 100.0));
        c.speed.push(round(t.speed * 3.6, 100.0));
        c.throttle.push(round(t.throttle * 100.0, 10.0));
        c.brake.push(round(t.brake * 100.0, 10.0));
        c.clutch.push(round(t.clutch * 100.0, 10.0));
        c.steer.push(round(t.steering * 100.0, 10.0));
        c.gear.push(t.gear as f32);
        c.rpm.push(t.rpm as f32);
        c.lat_g.push(round(t.lat_g, 1000.0));
        c.long_g.push(round(t.long_g, 1000.0));
        c.x.push(round(pos[0], 100.0));
        c.z.push(round(pos[2], 100.0));
        c.fuel.push(round(t.fuel_litres, 1000.0));
        let [a, b, d, e] = t.tyre_temp.map(f32::from);
        c.tyre_fl.push(a);
        c.tyre_fr.push(b);
        c.tyre_rl.push(d);
        c.tyre_rr.push(e);
        let [a, b, d, e] = t.brake_temp.map(f32::from);
        c.brake_fl.push(a);
        c.brake_fr.push(b);
        c.brake_rl.push(d);
        c.brake_rr.push(e);
    }

    fn finish(&mut self, b: Buffer, now: u64) {
        let length = self.race.track_length;
        let (Some(&first), Some(&last), Some(&time)) = (b.ch.dist.first(), b.ch.dist.last(), b.ch.time.last()) else {
            return;
        };
        // Keep only laps that the app saw from line to line.
        if b.ch.len() < 50 || first > length * 0.05 || last < length * 0.95 {
            return;
        }
        let speed = b.ch.speed.last().copied().unwrap_or(0.0) / 3.6;
        let rest = if speed > 1.0 { ((length - last) / speed).clamp(0.0, 0.5) } else { 0.0 };
        let sectors = match b.splits[..] {
            [s1, s2] => vec![s1, s2 - s1, time + rest - s2],
            _ => vec![],
        };
        let fuel = b.ch.fuel.first().unwrap_or(&0.0) - b.ch.fuel.last().unwrap_or(&0.0);
        let (car, class) = self.car();
        let session = session_name(self.game.session).to_string();
        let key = format!("{}|{}|{}|{}", self.race.track, self.race.layout, car, session);
        let session_id = match &self.session {
            Some((k, id, seen)) if *k == key && now.saturating_sub(*seen) < SESSION_GAP_MS => *id,
            _ => now,
        };
        self.session = Some((key, session_id, now));
        self.pending = Some(Pending {
            viewed: b.viewed,
            deadline: now + OFFICIAL_TIME_WAIT_MS,
            lap: Lap {
                meta: LapMeta {
                    id: String::new(),
                    recorded_at: now,
                    session_id,
                    session,
                    track: self.race.track.clone(),
                    layout: self.race.layout.clone(),
                    track_length: length,
                    car,
                    class,
                    driver: self.names.get(b.viewed).cloned().unwrap_or_default(),
                    lap: b.number,
                    time: time + rest,
                    sectors,
                    valid: b.valid,
                    pit: b.pit,
                    top_speed: b.ch.speed.iter().copied().fold(0.0, f32::max),
                    fuel_used: fuel.max(0.0),
                    ambient: self.game.ambient,
                    track_temp: self.game.track_temp,
                    rain: self.game.rain,
                    imported: false,
                },
                channels: b.ch,
            },
        });
    }

    fn car(&self) -> (String, String) {
        match self.vehicles.get(&self.participant.car_index) {
            Some((name, class)) => (name.clone(), self.classes.get(class).cloned().unwrap_or_default()),
            None => ("Unknown car".into(), String::new()),
        }
    }

    pub fn live(&self) -> Live {
        let (t, p) = (&self.telemetry, &self.participant);
        let viewed = t.viewed.max(0) as usize;
        let stats = self.stats.get(viewed).copied().unwrap_or_default();
        let (car, class) = self.car();
        let buf = self.current.as_ref();
        let pos = if t.position == [0.0; 3] { p.position } else { t.position };
        Live {
            playing: self.game.game == PLAYING,
            track: self.race.track.clone(),
            layout: self.race.layout.clone(),
            track_length: self.race.track_length,
            car,
            class,
            driver: self.names.get(viewed).cloned().unwrap_or_default(),
            session: session_name(self.game.session),
            lap: p.lap,
            race_position: p.race_position,
            time: p.time,
            last: stats.last,
            best: stats.fastest,
            valid: buf.is_none_or(|b| b.valid),
            pit: p.pit_mode != 0,
            dist: buf.and_then(|b| b.ch.dist.last().copied()).unwrap_or(p.lap_distance as f32),
            x: pos[0],
            z: pos[2],
            speed: t.speed * 3.6,
            throttle: t.throttle * 100.0,
            brake: t.brake * 100.0,
            clutch: t.clutch * 100.0,
            steer: t.steering * 100.0,
            gear: t.gear,
            rpm: t.rpm,
            max_rpm: t.max_rpm,
            fuel: t.fuel_litres,
            tyre_temp: t.tyre_temp,
            tyre_wear: t.tyre_wear,
            brake_temp: t.brake_temp,
            ambient: self.game.ambient,
            track_temp: self.game.track_temp,
        }
    }
}

fn round(v: f32, scale: f32) -> f32 {
    (v * scale).round() / scale
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTH: f32 = 2000.0;

    /// A car that drives at 50 m/s and sends 50 packets for each second.
    struct Car {
        rec: Recorder,
        now: u64,
        laps: Vec<Lap>,
        viewed: i8,
        p: Participant,
    }

    impl Car {
        fn new() -> Self {
            let mut rec = Recorder::default();
            rec.handle(Packet::Race(race("Interlagos")), 0);
            rec.handle(Packet::GameState(GameState { game: PLAYING, session: 1, ..Default::default() }), 0);
            Self { rec, now: 0, laps: vec![], viewed: 0, p: Participant { lap: 1, sector: 1, ..Default::default() } }
        }

        fn send(&mut self, packet: Packet) {
            self.laps.extend(self.rec.handle(packet, self.now));
        }

        fn tick(&mut self) {
            self.now += 20;
            self.send(Packet::Telemetry(Box::new(Telemetry {
                viewed: self.viewed,
                speed: 50.0,
                ..Default::default()
            })));
            self.send(Packet::Timings(Timings { participants: vec![self.p; 2] }));
        }

        /// Drives from one part of the lap to a different part. The values are from 0 to 1.
        fn drive(&mut self, from: f32, to: f32) {
            for i in (from * LENGTH) as u16..(to * LENGTH) as u16 {
                self.p.lap_distance = i;
                self.p.time = i as f32 / 50.0 + 0.001;
                self.p.sector = 1 + (i as f32 / LENGTH * 3.0) as u8;
                self.tick();
            }
        }

        /// Crosses the line and waits until the time for the official lap time is over.
        fn next_lap(&mut self) {
            self.p.lap += 1;
            self.drive(0.0, 0.1);
        }
    }

    fn race(track: &str) -> Race {
        Race { track_length: LENGTH, track: track.into(), layout: "GP".into() }
    }

    #[test]
    fn records_a_complete_lap() {
        let mut car = Car::new();
        car.drive(0.0, 1.0);
        car.next_lap();
        let m = &car.laps[0].meta;
        assert_eq!((car.laps.len(), m.lap, m.track.as_str(), m.session.as_str()), (1, 1, "Interlagos", "Practice"));
        assert!((m.time - 40.0).abs() < 0.05, "{}", m.time);
        assert!(m.valid && !m.pit && m.sectors.len() == 3 && m.top_speed == 180.0);
        assert_eq!(m.car, "Unknown car");
    }

    #[test]
    fn ignores_a_lap_that_is_not_complete() {
        let mut car = Car::new();
        car.drive(0.3, 1.0); // the app started late
        car.next_lap();
        car.drive(0.1, 0.6); // the driver restarted
        car.p.lap = 1;
        car.drive(0.0, 0.1);
        assert!(car.laps.is_empty());
    }

    #[test]
    fn marks_invalid_laps_and_pit_laps() {
        let mut car = Car::new();
        car.drive(0.0, 0.5);
        car.p.lap_invalid = true;
        car.drive(0.5, 0.6);
        car.p.lap_invalid = false;
        car.drive(0.6, 1.0);
        car.next_lap();
        car.p.pit_mode = 1;
        car.drive(0.1, 0.2);
        car.p.pit_mode = 0;
        car.drive(0.2, 1.0);
        car.next_lap();
        let flags: Vec<_> = car.laps.iter().map(|l| (l.meta.valid, l.meta.pit)).collect();
        assert_eq!(flags, [(false, false), (true, true)]);
    }

    #[test]
    fn a_pause_does_not_change_the_lap() {
        let mut car = Car::new();
        car.drive(0.0, 0.5);
        for _ in 0..100 {
            car.tick();
        }
        car.drive(0.5, 1.0);
        car.next_lap();
        assert_eq!(car.laps[0].channels.len(), 2000);
    }

    #[test]
    fn a_race_start_before_the_line_gives_a_complete_lap() {
        let mut car = Car::new();
        for d in 1900..2000 {
            car.p.lap_distance = d;
            car.p.time = (d - 1900) as f32 / 50.0 + 0.001;
            car.tick();
        }
        for d in 0..2000 {
            car.p.lap_distance = d;
            car.p.time = d as f32 / 50.0 + 2.001;
            car.tick();
        }
        car.next_lap();
        assert_eq!(car.laps.len(), 1);
        assert!(car.laps[0].channels.dist[0] < 1.0);
        assert!((car.laps[0].meta.time - 42.0).abs() < 0.05);
    }

    #[test]
    fn a_different_car_or_track_stops_the_lap() {
        let mut car = Car::new();
        car.drive(0.0, 0.5);
        car.viewed = 1;
        car.drive(0.5, 1.0);
        car.next_lap();
        car.drive(0.1, 0.5);
        car.send(Packet::Race(race("Imola")));
        car.drive(0.5, 1.0);
        car.next_lap();
        assert!(car.laps.is_empty());
    }

    #[test]
    fn reads_driver_pages_that_start_at_0_or_1() {
        let page = |n: &str| (0..NAMES_PER_PACKET).map(|i| format!("{n}{i}")).collect::<Vec<_>>();
        for first in [0, 1] {
            let mut rec = Recorder::default();
            rec.handle(Packet::Participants { page: first, names: page("a") }, 0);
            rec.handle(Packet::Participants { page: first + 1, names: page("b") }, 0);
            // A bad page number must not cause a panic.
            rec.handle(Packet::Participants { page: 200, names: page("c") }, 0);
            assert_eq!((rec.names[0].as_str(), rec.names[16].as_str()), ("a0", "b0"));
        }
    }

    #[test]
    fn finds_the_car_and_the_class() {
        let mut car = Car::new();
        car.p.car_index = 7;
        car.send(Packet::Vehicles(vec![Vehicle { index: 7, class: 3, name: "Porsche 911 GT3 R".into() }]));
        car.send(Packet::Classes(vec![(3, "GT3".into())]));
        car.tick();
        let live = car.rec.live();
        assert_eq!((live.car.as_str(), live.class.as_str(), live.playing), ("Porsche 911 GT3 R", "GT3", true));
    }
}
