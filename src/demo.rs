//! A simulated car that sends the same UDP packets as the game.
//! It lets you use and test the app without Automobilista 2.

use crate::protocol::*;
use std::f32::consts::TAU;

const TICK: f32 = 1.0 / 60.0;
const STEP: f32 = 2.0;
const G: f32 = 9.80665;
/// Control points of an imaginary circuit, in metres.
const POINTS: [[f32; 2]; 18] = [
    [0.0, 0.0],
    [260.0, 5.0],
    [520.0, 0.0],
    [640.0, 60.0],
    [610.0, 170.0],
    [500.0, 200.0],
    [430.0, 270.0],
    [480.0, 370.0],
    [620.0, 420.0],
    [640.0, 540.0],
    [520.0, 600.0],
    [330.0, 560.0],
    [230.0, 460.0],
    [120.0, 440.0],
    [20.0, 520.0],
    [-130.0, 480.0],
    [-190.0, 270.0],
    [-150.0, 70.0],
];

struct Node {
    x: f32,
    z: f32,
    curvature: f32,
}

pub struct Demo {
    path: Vec<Node>,
    length: f32,
    /// Target speed at each node, for the current lap.
    target: Vec<f32>,
    dist: f32,
    speed: f32,
    lap: u8,
    time: f32,
    last: f32,
    best: f32,
    throttle: f32,
    brake: f32,
    steer: f32,
    fuel: f32,
    tyres: [f32; 4],
    discs: [f32; 4],
    ticks: u64,
    seed: u32,
    packet: u32,
}

impl Demo {
    /// Laps with the same seed are equal.
    pub fn new(seed: u32) -> Self {
        let path = build_path();
        let length = path.len() as f32 * STEP;
        let mut d = Self {
            path,
            length,
            target: vec![],
            dist: length - 200.0,
            speed: 45.0,
            lap: 0,
            time: 0.0,
            last: 0.0,
            best: 0.0,
            throttle: 1.0,
            brake: 0.0,
            steer: 0.0,
            fuel: 60.0,
            tyres: [72.0; 4],
            discs: [250.0; 4],
            ticks: 0,
            seed,
            packet: 0,
        };
        d.plan_lap();
        d
    }

    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Makes a new speed plan. Each corner gets a different grip, so that the laps differ.
    fn plan_lap(&mut self) {
        let grip: Vec<f32> = (0..12).map(|_| 0.93 + 0.09 * self.random()).collect();
        let n = self.path.len();
        let mut v: Vec<f32> = (0..n)
            .map(|i| {
                let mu = 1.55 * G * grip[i * grip.len() / n];
                (mu / self.path[i].curvature.abs().max(1e-5)).sqrt().min(72.0)
            })
            .collect();
        // Go backward 2 times around the lap to find the braking points.
        for i in (0..2 * n).rev() {
            let next = v[(i + 1) % n];
            v[i % n] = v[i % n].min((next * next + 2.0 * 1.25 * G * STEP).sqrt());
        }
        self.target = v;
    }

    /// Moves the car by 1 tick and returns the packets for that tick.
    pub fn tick(&mut self) -> Vec<Vec<u8>> {
        let ahead = |d: f32| ((self.dist + d) / STEP) as usize % self.path.len();
        let here = &self.path[ahead(0.0)];
        let (x, z, curvature) = (here.x, here.z, here.curvature);
        let target = self.target[ahead(self.speed * 0.1 + 1.0)];
        let error = target - self.speed;
        let ease = |now: f32, goal: f32, rate: f32| now + (goal - now).clamp(-rate * TICK, rate * TICK);
        self.throttle = ease(self.throttle, if error > 0.2 { (error * 0.5).clamp(0.15, 1.0) } else { 0.0 }, 7.0);
        self.brake = ease(self.brake, (-error * 0.45 - 0.05).clamp(0.0, 0.95), 9.0);
        self.steer = ease(self.steer, (curvature * 22.0).clamp(-1.0, 1.0), 3.0);

        let power = (10.5 * 28.0 / self.speed.max(28.0)) * self.throttle;
        let accel = power - 1.6 * G * self.brake - 0.0006 * self.speed * self.speed - 0.15;
        self.speed = (self.speed + accel * TICK).max(5.0);
        self.dist += self.speed * TICK;
        self.time += TICK;
        self.fuel = (self.fuel - self.throttle * 0.0006).max(5.0);
        let load = (curvature * self.speed * self.speed / G).abs();
        for i in 0..4 {
            let outside = if (curvature > 0.0) == (i % 2 == 0) { 1.0 } else { 0.4 };
            self.tyres[i] += ((70.0 + 22.0 * load * outside) - self.tyres[i]) * TICK * 0.12;
            let heat = self.brake * self.speed * if i < 2 { 9.0 } else { 5.5 };
            self.discs[i] += (heat - (self.discs[i] - 120.0) * 0.22) * TICK;
        }

        let mut out = vec![];
        if self.dist >= self.length {
            self.dist -= self.length;
            let over = self.dist / self.speed;
            if self.lap > 0 {
                self.last = self.time - over;
                if self.best == 0.0 || self.last < self.best {
                    self.best = self.last;
                }
            }
            self.time = over;
            self.lap = self.lap.wrapping_add(1).max(1);
            self.plan_lap();
            out.push(self.time_stats());
        }
        if self.ticks.is_multiple_of(120) {
            out.extend([self.race(), self.names(), self.vehicles(), self.classes(), self.game_state()]);
        }
        out.push(self.telemetry(x, z, curvature, accel));
        out.push(self.timings(x, z));
        self.ticks += 1;
        out
    }

    fn header(&mut self, kind: u8, len: usize) -> Vec<u8> {
        self.packet += 1;
        let mut b = vec![0; len];
        put(&mut b, 0, self.packet.to_le_bytes());
        (b[8], b[9], b[10], b[11]) = (1, 1, kind, 1);
        b
    }

    fn telemetry(&mut self, x: f32, z: f32, curvature: f32, accel: f32) -> Vec<u8> {
        const TOP: [f32; 6] = [24.0, 34.0, 44.0, 54.0, 64.0, 78.0];
        let gear = TOP.iter().position(|&t| self.speed < t).unwrap_or(5);
        let rpm = (7600.0 * self.speed / TOP[gear]).max(2200.0);
        let mut b = self.header(0, 556);
        b[28] = 100;
        b[29] = (self.brake * 255.0) as u8;
        b[30] = (self.throttle * 255.0) as u8;
        put(&mut b, 32, (self.fuel / 100.0).to_le_bytes());
        put(&mut b, 36, self.speed.to_le_bytes());
        put(&mut b, 40, (rpm as u16).to_le_bytes());
        put(&mut b, 42, 8000u16.to_le_bytes());
        b[44] = (self.steer * 127.0) as i8 as u8;
        b[45] = 0x60 | (gear as u8 + 1);
        put(&mut b, 72, (-self.speed).to_le_bytes());
        put(&mut b, 100, (curvature * self.speed * self.speed).to_le_bytes());
        put(&mut b, 108, (-accel).to_le_bytes());
        for i in 0..4 {
            b[176 + i] = self.tyres[i] as u8;
            b[196 + i] = (self.lap as f32 * 1.5) as u8;
            put(&mut b, 208 + i * 2, (self.discs[i] as i16).to_le_bytes());
        }
        put(&mut b, 542, x.to_le_bytes());
        put(&mut b, 550, z.to_le_bytes());
        b
    }

    fn timings(&mut self, x: f32, z: f32) -> Vec<u8> {
        let part = self.dist / self.length;
        let mut b = self.header(3, 1059);
        b[12] = 1;
        put(&mut b, 33, (x as i16).to_le_bytes());
        put(&mut b, 37, (z as i16).to_le_bytes());
        put(&mut b, 45, (self.dist as u16).to_le_bytes());
        b[47] = 0x81;
        b[48] = 1 + (part * 3.0) as u8;
        put(&mut b, 51, (0x8000u16 | 42).to_le_bytes());
        // Lap 5 is an invalid lap, to show the flag.
        b[53] = if self.lap % 8 == 5 && part > 0.4 { 2 | 8 } else { 2 };
        b[54] = self.lap;
        put(&mut b, 55, if self.lap == 0 { -1.0 } else { self.time }.to_le_bytes());
        b
    }

    fn time_stats(&mut self) -> Vec<u8> {
        let mut b = self.header(7, 1040);
        put(&mut b, 16, self.best.to_le_bytes());
        put(&mut b, 20, self.last.to_le_bytes());
        b
    }

    fn race(&mut self) -> Vec<u8> {
        let mut b = self.header(1, 308);
        put(&mut b, 44, self.length.to_le_bytes());
        for (at, s) in [(48, "Demo Circuit"), (112, "Grand Prix"), (176, "Demo Circuit"), (240, "Grand Prix")] {
            text(&mut b, at, s);
        }
        b
    }

    fn names(&mut self) -> Vec<u8> {
        let mut b = self.header(2, 1136);
        text(&mut b, 16, "Demo Driver");
        b
    }

    fn vehicles(&mut self) -> Vec<u8> {
        let mut b = self.header(8, 1164);
        put(&mut b, 12, 42u16.to_le_bytes());
        put(&mut b, 16, 9u32.to_le_bytes());
        text(&mut b, 20, "Demo GT Car");
        b
    }

    fn classes(&mut self) -> Vec<u8> {
        let mut b = self.header(8, 1452);
        put(&mut b, 12, 9u32.to_le_bytes());
        text(&mut b, 16, "GT3");
        b
    }

    fn game_state(&mut self) -> Vec<u8> {
        let mut b = self.header(4, 24);
        (b[14], b[15], b[16]) = (PLAYING | 1 << 3, 24, 31);
        b
    }
}

fn put<const N: usize>(b: &mut [u8], at: usize, v: [u8; N]) {
    b[at..at + N].copy_from_slice(&v);
}
fn text(b: &mut [u8], at: usize, s: &str) {
    b[at..at + s.len()].copy_from_slice(s.as_bytes());
}

/// Makes a closed Catmull-Rom curve and puts nodes on it at equal distances.
fn build_path() -> Vec<Node> {
    let n = POINTS.len();
    let mut fine: Vec<[f32; 2]> = vec![];
    for i in 0..n {
        let p = |k: usize| POINTS[(i + k + n - 1) % n];
        let (a, b, c, d) = (p(0), p(1), p(2), p(3));
        for s in 0..200 {
            let t = s as f32 / 200.0;
            fine.push(std::array::from_fn(|k| {
                0.5 * (2.0 * b[k]
                    + (c[k] - a[k]) * t
                    + (2.0 * a[k] - 5.0 * b[k] + 4.0 * c[k] - d[k]) * t * t
                    + (3.0 * b[k] - a[k] - 3.0 * c[k] + d[k]) * t * t * t)
            }));
        }
    }
    let mut even = vec![];
    let mut walked = 0.0;
    for i in 0..fine.len() {
        let (a, b) = (fine[i], fine[(i + 1) % fine.len()]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        while even.len() as f32 * STEP < walked + len {
            let t = (even.len() as f32 * STEP - walked) / len;
            even.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
        walked += len;
    }
    let m = even.len();
    let heading = |i: usize| {
        let (a, b) = (even[i % m], even[(i + 1) % m]);
        (b[1] - a[1]).atan2(b[0] - a[0])
    };
    let raw: Vec<f32> = (0..m)
        .map(|i| {
            let turn = heading(i + 1) - heading(i);
            (turn + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0
        })
        .map(|turn| turn / STEP)
        .collect();
    (0..m)
        .map(|i| Node {
            x: even[i][0],
            z: even[i][1],
            curvature: (0..15).map(|k| raw[(i + k + m - 7) % m]).sum::<f32>() / 15.0,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorder::{Lap, Recorder};

    fn run(seconds: u64, mut edit: impl FnMut(&mut Vec<u8>)) -> Vec<Lap> {
        let (mut demo, mut rec, mut laps) = (Demo::new(7), Recorder::default(), vec![]);
        for i in 0..seconds * 60 {
            for mut b in demo.tick() {
                edit(&mut b);
                if let Ok(p) = parse(&b) {
                    laps.extend(rec.handle(p, i * 1000 / 60));
                }
            }
        }
        laps
    }

    #[test]
    fn records_complete_laps_with_the_official_time() {
        let mut official = vec![];
        let laps = run(600, |b| {
            if b[10] == 7 {
                official.push(f32::from_le_bytes(b[20..24].try_into().unwrap()));
            }
        });
        assert!(laps.len() >= 5, "{} laps", laps.len());
        // The first message is for the out lap and has no time.
        let times: Vec<f32> = laps.iter().map(|l| l.meta.time).collect();
        assert_eq!(times, official[1..=laps.len()]);
        for lap in &laps {
            let (m, c) = (&lap.meta, &lap.channels);
            assert!(c.is_consistent());
            assert!(c.dist.is_sorted() && c.time.is_sorted());
            assert!((m.sectors.iter().sum::<f32>() - m.time).abs() < 0.01 && m.sectors.len() == 3);
            assert_eq!((m.car.as_str(), m.class.as_str(), m.driver.as_str()), ("Demo GT Car", "GT3", "Demo Driver"));
            assert_eq!(m.valid, m.lap % 8 != 5);
        }
        assert!(laps.iter().all(|l| l.meta.session_id == laps[0].meta.session_id));
    }

    #[test]
    fn uses_an_estimate_when_the_official_time_is_absent() {
        let real = run(300, |_| {});
        let guess = run(300, |b| {
            if b[10] == 7 {
                b[10] = 5;
            }
        });
        assert_eq!(real.len(), guess.len());
        for (a, b) in real.iter().zip(&guess) {
            assert!((a.meta.time - b.meta.time).abs() < 0.05, "{} {}", a.meta.time, b.meta.time);
        }
    }

    /// The game can reset the distance and the sector some ticks before the lap number and the lap time.
    #[test]
    fn keeps_the_lap_when_the_distance_resets_first() {
        let normal = run(300, |_| {});
        let (mut lap, mut time) = (0, 0.0);
        let late = run(300, |b| {
            if b[10] != 3 {
                return;
            }
            let now = f32::from_le_bytes(b[55..59].try_into().unwrap());
            if lap > 0 && (0.0..0.05).contains(&now) {
                time += TICK;
                b[54] = lap;
                put(b, 55, time.to_le_bytes());
            } else {
                (lap, time) = (b[54], now);
            }
        });
        assert_eq!(late.len(), normal.len());
        assert!(late.iter().all(|l| l.meta.sectors.len() == 3));
    }

    /// If the app starts during a session, the first official time belongs to a lap that it did not record.
    #[test]
    fn does_not_use_the_time_of_an_earlier_lap() {
        let real = run(150, |_| {}).remove(0).meta.time;
        let old = real + 0.3;
        let (mut demo, mut rec) = (Demo::new(7), Recorder::default());
        let mut stats = demo.time_stats();
        put(&mut stats, 20, old.to_le_bytes());
        rec.handle(parse(&stats).unwrap(), 0);
        let lap = (0..9000).find_map(|i| {
            let packets = demo.tick();
            packets.iter().filter(|b| b[10] != 7).find_map(|b| rec.handle(parse(b).unwrap(), i * 1000 / 60))
        });
        let time = lap.unwrap().meta.time;
        assert!((time - real).abs() < 0.05, "{time} is not {real}");
    }

    #[test]
    fn records_nothing_when_the_game_does_not_run() {
        assert!(
            run(300, |b| if b[10] == 4 {
                b[14] = 1
            })
            .is_empty()
        );
    }
}
