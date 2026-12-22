//! Parser for the "Project CARS 2" UDP protocol, which Automobilista 2 also sends.
//!
//! All values are little-endian. Each packet starts with a 12-byte header.

pub const HEADER_LEN: usize = 12;
pub const MAX_PARTICIPANTS: usize = 32;
pub const NAMES_PER_PACKET: usize = 16;

pub const TELEMETRY_LEN: usize = 555;
pub const RACE_LEN: usize = 304;
pub const PARTICIPANTS_LEN: usize = 1136;
pub const TIMINGS_LEN: usize = 1057;
pub const GAME_STATE_LEN: usize = 22;
pub const TIME_STATS_LEN: usize = 1040;
pub const VEHICLES_LEN: usize = 1164;
pub const CLASSES_LEN: usize = 1452;

pub const PLAYING: u8 = 2;

#[derive(Debug, Clone)]
pub enum Packet {
    Telemetry(Box<Telemetry>),
    Race(Race),
    /// `page` starts at 0 or 1. The references do not agree on this.
    Participants {
        page: u8,
        names: Vec<String>,
    },
    Timings(Timings),
    GameState(GameState),
    TimeStats(Vec<LapStats>),
    Vehicles(Vec<Vehicle>),
    Classes(Vec<(u32, String)>),
}

#[derive(Debug, Clone, Default)]
pub struct Telemetry {
    pub viewed: i8,
    pub throttle: f32,
    pub brake: f32,
    pub clutch: f32,
    /// -1 (left) to +1 (right).
    pub steering: f32,
    pub fuel_litres: f32,
    /// Metres per second.
    pub speed: f32,
    pub rpm: u16,
    pub max_rpm: u16,
    /// -1 is reverse, 0 is neutral.
    pub gear: i8,
    pub lat_g: f32,
    /// Positive when the car accelerates.
    pub long_g: f32,
    /// Degrees Celsius. The order is FL, FR, RL, RR.
    pub tyre_temp: [u8; 4],
    /// 0 is a new tyre, 1 is a fully worn tyre.
    pub tyre_wear: [f32; 4],
    pub brake_temp: [i16; 4],
    pub position: [f32; 3],
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Race {
    pub track_length: f32,
    pub track: String,
    pub layout: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Participant {
    pub position: [f32; 3],
    pub lap_distance: u16,
    pub race_position: u8,
    pub sector: u8,
    pub pit_mode: u8,
    pub car_index: u16,
    pub lap_invalid: bool,
    pub lap: u8,
    /// Seconds. Negative when the game has no lap time.
    pub time: f32,
}

#[derive(Debug, Clone)]
pub struct Timings {
    pub participants: Vec<Participant>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct GameState {
    pub game: u8,
    pub session: u8,
    pub ambient: i8,
    pub track_temp: i8,
    pub rain: u8,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LapStats {
    pub fastest: f32,
    pub last: f32,
}

#[derive(Debug, Clone)]
pub struct Vehicle {
    pub index: u16,
    pub class: u32,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParseError {
    TooShort,
    /// The type is valid, but this app does not use it.
    Unused(u8),
}

fn arr<const N: usize>(b: &[u8], at: usize) -> [u8; N] {
    b[at..at + N].try_into().unwrap()
}
fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(arr(b, at))
}
fn i16_at(b: &[u8], at: usize) -> i16 {
    i16::from_le_bytes(arr(b, at))
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(arr(b, at))
}
/// Reads a float. NaN and infinity become 0, because JSON cannot hold them.
fn f32_at(b: &[u8], at: usize) -> f32 {
    let v = f32::from_le_bytes(arr(b, at));
    if v.is_finite() { v } else { 0.0 }
}
fn vec3_at(b: &[u8], at: usize) -> [f32; 3] {
    std::array::from_fn(|i| f32_at(b, at + i * 4))
}
fn str_at(b: &[u8], at: usize, len: usize) -> String {
    let s = &b[at..at + len];
    let end = s.iter().position(|&c| c == 0).unwrap_or(len);
    String::from_utf8_lossy(&s[..end]).trim().to_string()
}

pub fn parse(b: &[u8]) -> Result<Packet, ParseError> {
    let need = |n: usize| if b.len() < n { Err(ParseError::TooShort) } else { Ok(()) };
    need(HEADER_LEN)?;
    match b[10] {
        0 => {
            need(TELEMETRY_LEN)?;
            Ok(Packet::Telemetry(Box::new(telemetry(b))))
        }
        1 => {
            need(RACE_LEN)?;
            // Use the translated name. Use the internal name only if the translated name is empty.
            let pick = |a, z| {
                let s = str_at(b, a, 64);
                if s.is_empty() { str_at(b, z, 64) } else { s }
            };
            Ok(Packet::Race(Race { track_length: f32_at(b, 44), track: pick(176, 48), layout: pick(240, 112) }))
        }
        2 => {
            need(PARTICIPANTS_LEN)?;
            Ok(Packet::Participants {
                page: b[8],
                names: (0..NAMES_PER_PACKET).map(|i| str_at(b, 16 + i * 64, 64)).collect(),
            })
        }
        3 => {
            need(TIMINGS_LEN)?;
            Ok(Packet::Timings(Timings {
                participants: (0..MAX_PARTICIPANTS).map(|i| participant(&b[33 + i * 32..])).collect(),
            }))
        }
        4 => {
            need(GAME_STATE_LEN)?;
            Ok(Packet::GameState(GameState {
                game: b[14] & 7,
                session: (b[14] >> 3) & 7,
                ambient: b[15] as i8,
                track_temp: b[16] as i8,
                rain: b[17],
            }))
        }
        7 => {
            need(TIME_STATS_LEN)?;
            Ok(Packet::TimeStats(
                (0..MAX_PARTICIPANTS)
                    .map(|i| LapStats { fastest: f32_at(b, 16 + i * 32), last: f32_at(b, 20 + i * 32) })
                    .collect(),
            ))
        }
        // Type 8 has 2 layouts. The class list is the longer one.
        8 if b.len() >= CLASSES_LEN => Ok(Packet::Classes(
            (0..60)
                .map(|i| (u32_at(b, 12 + i * 24), str_at(b, 16 + i * 24, 20)))
                .filter(|(_, name)| !name.is_empty())
                .collect(),
        )),
        8 => {
            need(VEHICLES_LEN)?;
            Ok(Packet::Vehicles(
                (0..NAMES_PER_PACKET)
                    .map(|i| 12 + i * 72)
                    .map(|at| Vehicle { index: u16_at(b, at), class: u32_at(b, at + 4), name: str_at(b, at + 8, 64) })
                    .filter(|v| !v.name.is_empty())
                    .collect(),
            ))
        }
        t => Err(ParseError::Unused(t)),
    }
}

fn telemetry(b: &[u8]) -> Telemetry {
    const G: f32 = 9.80665;
    let unit = |at: usize| b[at] as f32 / 255.0;
    let gear = match b[45] & 0x0f {
        15 => -1,
        g => g as i8,
    };
    // The forward axis can have either sign. The local velocity shows which sign is forward.
    let forward = if f32_at(b, 72) > 0.0 { 1.0 } else { -1.0 };
    Telemetry {
        viewed: b[12] as i8,
        brake: unit(29),
        throttle: unit(30),
        clutch: unit(31),
        fuel_litres: f32_at(b, 32) * b[28] as f32,
        speed: f32_at(b, 36),
        rpm: u16_at(b, 40),
        max_rpm: u16_at(b, 42),
        steering: (b[44] as i8 as f32 / 127.0).max(-1.0),
        gear,
        lat_g: f32_at(b, 100) / G,
        long_g: f32_at(b, 108) * forward / G,
        tyre_temp: arr(b, 176),
        tyre_wear: std::array::from_fn(|i| unit(196 + i)),
        brake_temp: std::array::from_fn(|i| i16_at(b, 208 + i * 2)),
        position: vec3_at(b, 542),
    }
}

fn participant(b: &[u8]) -> Participant {
    Participant {
        position: std::array::from_fn(|i| i16_at(b, i * 2) as f32),
        lap_distance: u16_at(b, 12),
        race_position: b[14] & 0x7f,
        sector: b[15] & 7,
        pit_mode: b[17] & 7,
        car_index: u16_at(b, 18) & 0x7fff,
        lap_invalid: b[20] & 8 != 0,
        lap: b[21],
        time: f32_at(b, 22),
    }
}

pub fn session_name(session: u8) -> &'static str {
    match session {
        1 => "Practice",
        2 => "Test",
        3 => "Qualifying",
        4 => "Formation lap",
        5 => "Race",
        6 => "Time attack",
        _ => "Session",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_short_and_unknown_packets() {
        assert_eq!(parse(&[0; 5]).unwrap_err(), ParseError::TooShort);
        assert_eq!(parse(&[0; 100]).unwrap_err(), ParseError::TooShort);
        let mut b = [0; 100];
        b[10] = 5;
        assert_eq!(parse(&b).unwrap_err(), ParseError::Unused(5));
    }

    #[test]
    fn reads_telemetry_fields_at_the_documented_offsets() {
        let mut b = vec![0u8; 556];
        b[28] = 100;
        b[30] = 255;
        b[32..36].copy_from_slice(&0.5f32.to_le_bytes());
        b[36..40].copy_from_slice(&50f32.to_le_bytes());
        b[40..42].copy_from_slice(&7200u16.to_le_bytes());
        b[44] = -127i8 as u8;
        b[45] = 0x6f; // 6 gears, reverse selected
        b[542..546].copy_from_slice(&12.5f32.to_le_bytes());
        let Ok(Packet::Telemetry(t)) = parse(&b) else { panic!() };
        assert_eq!((t.throttle, t.speed, t.rpm, t.gear), (1.0, 50.0, 7200, -1));
        assert_eq!((t.steering, t.fuel_litres, t.position[0]), (-1.0, 50.0, 12.5));
    }

    #[test]
    fn separates_participant_flag_bits() {
        let mut b = vec![0u8; 1059];
        b[10] = 3;
        let at = 33 + 32; // participant 1
        b[at + 12..at + 14].copy_from_slice(&1234u16.to_le_bytes());
        b[at + 14] = 0x80 | 4;
        b[at + 18..at + 20].copy_from_slice(&(0x8000u16 | 77).to_le_bytes());
        b[at + 20] = 8 | 2;
        let Ok(Packet::Timings(t)) = parse(&b) else { panic!() };
        let p = t.participants[1];
        assert_eq!((p.lap_distance, p.race_position, p.car_index, p.lap_invalid), (1234, 4, 77, true));
    }

    fn put(b: &mut [u8], at: usize, v: &[u8]) {
        b[at..at + v.len()].copy_from_slice(v);
    }

    #[test]
    fn separates_game_state_and_session_state() {
        let mut b = [0; 24];
        (b[10], b[14], b[15]) = (4, PLAYING | 5 << 3, -3i8 as u8);
        let Ok(Packet::GameState(g)) = parse(&b) else { panic!() };
        assert_eq!((g.game, session_name(g.session), g.ambient), (2, "Race", -3));
    }

    #[test]
    fn prefers_the_translated_track_name() {
        let mut b = vec![0; 308];
        b[10] = 1;
        put(&mut b, 44, &4309f32.to_le_bytes());
        put(&mut b, 48, b"internal");
        put(&mut b, 112, b"GP");
        put(&mut b, 176, b"Interlagos");
        let Ok(Packet::Race(r)) = parse(&b) else { panic!() };
        assert_eq!((r.track.as_str(), r.layout.as_str(), r.track_length), ("Interlagos", "GP", 4309.0));
    }

    #[test]
    fn separates_the_vehicle_list_from_the_class_list() {
        let mut b = vec![0; VEHICLES_LEN];
        b[10] = 8;
        put(&mut b, 12 + 72, &[7, 0, 0, 0, 3]);
        put(&mut b, 12 + 72 + 8, b"Porsche");
        let Ok(Packet::Vehicles(v)) = parse(&b) else { panic!() };
        assert_eq!((v.len(), v[0].index, v[0].class, v[0].name.as_str()), (1, 7, 3, "Porsche"));

        let mut b = vec![0; CLASSES_LEN];
        b[10] = 8;
        put(&mut b, 12, &[3]);
        put(&mut b, 16, b"GT3");
        let Ok(Packet::Classes(c)) = parse(&b) else { panic!() };
        assert_eq!(c, [(3, "GT3".to_string())]);
    }

    #[test]
    fn random_data_does_not_cause_a_panic() {
        let mut seed = 1u32;
        for len in (0..1500).step_by(7) {
            for kind in 0..10 {
                let mut b: Vec<u8> = (0..len)
                    .map(|_| {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        (seed >> 24) as u8
                    })
                    .collect();
                if len > 10 {
                    b[10] = kind;
                }
                if let Ok(Packet::Telemetry(t)) = parse(&b) {
                    assert!(t.speed.is_finite() && t.position.iter().all(|v| v.is_finite()));
                }
            }
        }
    }
}
