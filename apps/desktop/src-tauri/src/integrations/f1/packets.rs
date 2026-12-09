//! The parts of EA SPORTS F1 25's UDP packets the buttons show, in the
//! game's two formats: « UDP Format 2025 » (F1 25) and « 2026 » (the
//! « 2026 Season » update, 1.27: 24 cars, larger packets). Offsets from
//! EA's specifications (packed little-endian structs; 2025: the MIT C++
//! header of MacManley/f1-25-udp, 2026: the README of MacManley/f1-26-udp,
//! MIT), checked against the packet sizes they list: a packet of another
//! size is never read. The fields read here sit at the same offsets in
//! both formats; only the car count, two per-car sizes and the packet
//! sizes change. The 2026 layout is also checked against packets of the
//! real game (`fixtures/f1-25-format-2026.txt`, Windows test plan 41).

/// `PacketHeader`: 29 bytes in both formats.
const HEADER: usize = 29;

const SESSION: u8 = 1;
const LAP_DATA: u8 = 2;
const CAR_TELEMETRY: u8 = 6;
const CAR_STATUS: u8 = 7;

/// What differs between the formats read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub format: u16,
    /// Cars in every per-car array.
    cars: usize,
    session_size: usize,
    lap_data_size: usize,
    car_telemetry_size: usize,
    car_status_size: usize,
    /// `LapData`, `CarTelemetryData`, `CarStatusData` sizes.
    lap: usize,
    telemetry: usize,
    status: usize,
}

pub const FORMAT_2025: Layout = Layout {
    format: 2025,
    cars: 22,
    session_size: 753,
    lap_data_size: 1285,
    car_telemetry_size: 1352,
    car_status_size: 1239,
    lap: 57,
    telemetry: 60,
    status: 55,
};

/// The engine temperature became one byte (telemetry), four ERS bytes
/// were added (status), 24 cars.
pub const FORMAT_2026: Layout = Layout {
    format: 2026,
    cars: 24,
    session_size: 926,
    lap_data_size: 1399,
    car_telemetry_size: 1448,
    car_status_size: 1445,
    lap: 57,
    telemetry: 59,
    status: 59,
};

/// The formats this version reads.
pub const LAYOUTS: [Layout; 2] = [FORMAT_2025, FORMAT_2026];

/// The layout of `format`, if this version reads it.
#[must_use]
pub fn layout(format: u16) -> Option<&'static Layout> {
    LAYOUTS.iter().find(|l| l.format == format)
}

/// What the header says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub format: u16,
    pub id: u8,
    pub session: u64,
    /// 255 when there is none (spectating).
    pub player: u8,
}

/// A packet's useful part, for the player's car.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Packet {
    Session {
        /// 0 outside races.
        total_laps: u8,
        /// 0 none, 1 full, 2 virtual, 3 formation lap.
        safety_car: u8,
    },
    Lap {
        position: u8,
        lap: u8,
    },
    Telemetry {
        drs_open: bool,
    },
    Status {
        /// -1 unknown, 0 none, 1 green, 2 blue, 3 yellow, 4 red.
        flag: i8,
        drs_allowed: bool,
        /// The MFD's « laps of fuel left » (negative: short).
        fuel_laps: f32,
    },
}

/// The header, if `bytes` is long enough for one.
#[must_use]
pub fn header(bytes: &[u8]) -> Option<Header> {
    if bytes.len() < HEADER {
        return None;
    }
    Some(Header {
        format: u16::from_le_bytes([bytes[0], bytes[1]]),
        id: bytes[6],
        session: u64::from_le_bytes(bytes[7..15].try_into().ok()?),
        player: bytes[27],
    })
}

/// The useful part of a packet in a format this version reads; `None`
/// for the others, a packet of the wrong size or without a player car.
#[must_use]
pub fn read(bytes: &[u8]) -> Option<(Header, Packet)> {
    let h = header(bytes)?;
    let l = layout(h.format)?;
    let car = usize::from(h.player);
    let size = bytes.len();
    let packet = match h.id {
        SESSION if size == l.session_size => Packet::Session {
            total_laps: bytes[HEADER + 3],
            // After 19 bytes of session data and 21 marshal zones of 5.
            safety_car: bytes[HEADER + 19 + 21 * 5],
        },
        LAP_DATA if size == l.lap_data_size && car < l.cars => {
            let at = HEADER + car * l.lap;
            Packet::Lap {
                position: bytes[at + 32],
                lap: bytes[at + 33],
            }
        }
        CAR_TELEMETRY if size == l.car_telemetry_size && car < l.cars => {
            let at = HEADER + car * l.telemetry;
            Packet::Telemetry {
                drs_open: bytes[at + 18] == 1,
            }
        }
        CAR_STATUS if size == l.car_status_size && car < l.cars => {
            let at = HEADER + car * l.status;
            Packet::Status {
                fuel_laps: f32::from_le_bytes(bytes[at + 13..at + 17].try_into().ok()?),
                drs_allowed: bytes[at + 22] == 1,
                flag: i8::from_le_bytes([bytes[at + 28]]),
            }
        }
        _ => return None,
    };
    Some((h, packet))
}

/// Packets as the game writes them, for the tests.
#[cfg(test)]
pub mod fake {
    use super::*;

    fn with_header(l: &Layout, id: u8, size: usize, session: u64, player: u8) -> Vec<u8> {
        let mut b = vec![0; size];
        b[0..2].copy_from_slice(&l.format.to_le_bytes());
        b[2] = 25; // game year
        b[5] = 1; // packet version
        b[6] = id;
        b[7..15].copy_from_slice(&session.to_le_bytes());
        b[27] = player;
        b[28] = 255;
        b
    }

    #[must_use]
    pub fn session(l: &Layout, session: u64, total_laps: u8, safety_car: u8) -> Vec<u8> {
        let mut b = with_header(l, SESSION, l.session_size, session, 0);
        b[HEADER + 3] = total_laps;
        b[HEADER + 19 + 21 * 5] = safety_car;
        b
    }

    #[must_use]
    pub fn lap(l: &Layout, session: u64, player: u8, position: u8, lap: u8) -> Vec<u8> {
        let mut b = with_header(l, LAP_DATA, l.lap_data_size, session, player);
        // Other cars hold other values: the player's must be picked.
        for car in 0..l.cars {
            let at = HEADER + car * l.lap;
            b[at + 32] = 20;
            b[at + 33] = 99;
        }
        // 255: spectating, no player car to write.
        if usize::from(player) < l.cars {
            let at = HEADER + usize::from(player) * l.lap;
            b[at + 32] = position;
            b[at + 33] = lap;
        }
        b
    }

    #[must_use]
    pub fn telemetry(l: &Layout, session: u64, player: u8, drs_open: bool) -> Vec<u8> {
        let mut b = with_header(l, CAR_TELEMETRY, l.car_telemetry_size, session, player);
        b[HEADER + usize::from(player) * l.telemetry + 18] = u8::from(drs_open);
        b
    }

    #[must_use]
    pub fn status(
        l: &Layout,
        session: u64,
        player: u8,
        flag: i8,
        drs_allowed: bool,
        fuel_laps: f32,
    ) -> Vec<u8> {
        let mut b = with_header(l, CAR_STATUS, l.car_status_size, session, player);
        let at = HEADER + usize::from(player) * l.status;
        b[at + 13..at + 17].copy_from_slice(&fuel_laps.to_le_bytes());
        b[at + 22] = u8::from(drs_allowed);
        b[at + 28] = flag.to_le_bytes()[0];
        b
    }
}

/// Packets of the real game, format 2026 (Windows test plan 41, rc.2):
/// a 5-lap race, the player (car 21) P22 on lap 2, under a yellow flag
/// then green. One per line: `… id=N taille=SIZE … base64=…`.
#[cfg(test)]
pub fn real_2026() -> Vec<(u8, Vec<u8>)> {
    use base64::Engine as _;
    include_str!("fixtures/f1-25-format-2026.txt")
        .lines()
        .filter_map(|line| {
            let id = line.split_once(" id=")?.1.split(' ').next()?.parse().ok()?;
            let data = line.rsplit_once("base64=")?.1.trim();
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .ok()?;
            Some((id, bytes))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_cars_values_are_read_in_both_formats() {
        for l in &LAYOUTS {
            assert_eq!(
                read(&fake::session(l, 7, 58, 2)).map(|(_, p)| p),
                Some(Packet::Session {
                    total_laps: 58,
                    safety_car: 2
                })
            );
            let (h, p) = read(&fake::lap(l, 7, 3, 4, 12)).unwrap();
            assert_eq!((h.format, h.session, h.player), (l.format, 7, 3));
            assert_eq!(
                p,
                Packet::Lap {
                    position: 4,
                    lap: 12
                }
            );
            assert_eq!(
                read(&fake::telemetry(l, 7, 21, true)).map(|(_, p)| p),
                Some(Packet::Telemetry { drs_open: true })
            );
            assert_eq!(
                read(&fake::status(l, 7, 5, 3, true, -0.4)).map(|(_, p)| p),
                Some(Packet::Status {
                    flag: 3,
                    drs_allowed: true,
                    fuel_laps: -0.4
                })
            );
        }
        // The cars 22 and 23 exist in 2026 only.
        assert!(read(&fake::lap(&FORMAT_2026, 1, 23, 5, 2)).is_some());
        assert!(read(&fake::lap(&FORMAT_2025, 1, 23, 5, 2)).is_none());
    }

    #[test]
    fn the_sizes_match_the_specifications() {
        for l in &LAYOUTS {
            // Header, then the cars; Lap Data and Car Telemetry end with
            // 2 and 3 bytes for all cars.
            assert_eq!(l.lap_data_size, HEADER + l.cars * l.lap + 2);
            assert_eq!(l.car_telemetry_size, HEADER + l.cars * l.telemetry + 3);
            assert_eq!(l.car_status_size, HEADER + l.cars * l.status);
        }
    }

    #[test]
    fn the_real_games_2026_packets_are_read() {
        let packets = real_2026();
        assert_eq!(packets.len(), 11, "every fixture line decoded");
        let read_ones: Vec<Packet> = packets
            .iter()
            .filter_map(|(id, bytes)| {
                let h = header(bytes).unwrap();
                assert_eq!((h.format, h.id, h.player), (2026, *id, 21));
                read(bytes).map(|(_, p)| p)
            })
            .collect();
        // Events (BUTN, OVTK) are not read.
        assert_eq!(read_ones.len(), 5);
        assert_eq!(
            read_ones[0],
            Packet::Lap {
                position: 22,
                lap: 2
            }
        );
        assert_eq!(read_ones[1], Packet::Telemetry { drs_open: false });
        assert_eq!(
            read_ones[2],
            Packet::Session {
                total_laps: 5,
                safety_car: 0
            }
        );
        let Packet::Status {
            flag,
            drs_allowed,
            fuel_laps,
        } = read_ones[3]
        else {
            panic!("{:?}", read_ones[3]);
        };
        assert_eq!((flag, drs_allowed), (3, false), "the last yellow packet");
        assert!((0.57..0.61).contains(&fuel_laps), "{fuel_laps}");
        assert!(
            matches!(read_ones[4], Packet::Status { flag: 1, .. }),
            "the first one after the yellow: green"
        );
    }

    #[test]
    fn other_formats_sizes_and_players_are_not_read() {
        let mut old = fake::lap(&FORMAT_2025, 1, 0, 1, 1);
        old[0..2].copy_from_slice(&2024_u16.to_le_bytes());
        assert_eq!(header(&old).map(|h| h.format), Some(2024));
        assert_eq!(read(&old), None);

        // A 2025 packet labelled 2026 (wrong size) is not read.
        let mut mixed = fake::status(&FORMAT_2025, 1, 0, 0, false, 1.0);
        mixed[0..2].copy_from_slice(&2026_u16.to_le_bytes());
        assert_eq!(read(&mixed), None);

        let mut short = fake::status(&FORMAT_2025, 1, 0, 0, false, 1.0);
        short.pop();
        assert_eq!(read(&short), None);

        // Spectating: no player car.
        assert_eq!(read(&fake::lap(&FORMAT_2026, 1, 255, 1, 1)), None);
        assert_eq!(read(&[0; 10]), None);
        // Motion and the other packets are not read.
        let mut motion = fake::session(&FORMAT_2025, 1, 1, 0);
        motion[6] = 0;
        assert_eq!(read(&motion), None);
    }
}
