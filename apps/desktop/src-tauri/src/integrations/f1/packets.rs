//! The parts of EA SPORTS F1 25's UDP packets (format 2025) the buttons
//! show. Offsets from EA's « F1 25 UDP specification » (packed
//! little-endian structs), checked against the packet sizes it lists:
//! a packet of another size is never read.

/// The packet format this version reads (F1 25's « UDP Format 2025 »).
pub const FORMAT: u16 = 2025;

/// `PacketHeader`: 29 bytes.
const HEADER: usize = 29;
/// Cars in every per-car array.
const CARS: usize = 22;

const SESSION: u8 = 1;
const LAP_DATA: u8 = 2;
const CAR_TELEMETRY: u8 = 6;
const CAR_STATUS: u8 = 7;

const SESSION_SIZE: usize = 753;
const LAP_DATA_SIZE: usize = 1285;
const CAR_TELEMETRY_SIZE: usize = 1352;
const CAR_STATUS_SIZE: usize = 1239;

/// `LapData`, `CarTelemetryData`, `CarStatusData` sizes.
const LAP: usize = 57;
const TELEMETRY: usize = 60;
const STATUS: usize = 55;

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

/// The useful part of a format 2025 packet; `None` for the others, a
/// packet of the wrong size or without a player car.
#[must_use]
pub fn read(bytes: &[u8]) -> Option<(Header, Packet)> {
    let h = header(bytes)?;
    if h.format != FORMAT {
        return None;
    }
    let car = usize::from(h.player);
    let packet = match h.id {
        SESSION if bytes.len() == SESSION_SIZE => Packet::Session {
            total_laps: bytes[HEADER + 3],
            // After 19 bytes of session data and 21 marshal zones of 5.
            safety_car: bytes[HEADER + 19 + 21 * 5],
        },
        LAP_DATA if bytes.len() == LAP_DATA_SIZE && car < CARS => {
            let at = HEADER + car * LAP;
            Packet::Lap {
                position: bytes[at + 32],
                lap: bytes[at + 33],
            }
        }
        CAR_TELEMETRY if bytes.len() == CAR_TELEMETRY_SIZE && car < CARS => {
            let at = HEADER + car * TELEMETRY;
            Packet::Telemetry {
                drs_open: bytes[at + 18] == 1,
            }
        }
        CAR_STATUS if bytes.len() == CAR_STATUS_SIZE && car < CARS => {
            let at = HEADER + car * STATUS;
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

    fn with_header(id: u8, size: usize, session: u64, player: u8) -> Vec<u8> {
        let mut b = vec![0; size];
        b[0..2].copy_from_slice(&FORMAT.to_le_bytes());
        b[2] = 25; // game year
        b[5] = 1; // packet version
        b[6] = id;
        b[7..15].copy_from_slice(&session.to_le_bytes());
        b[27] = player;
        b[28] = 255;
        b
    }

    #[must_use]
    pub fn session(session: u64, total_laps: u8, safety_car: u8) -> Vec<u8> {
        let mut b = with_header(SESSION, SESSION_SIZE, session, 0);
        b[HEADER + 3] = total_laps;
        b[HEADER + 19 + 21 * 5] = safety_car;
        b
    }

    #[must_use]
    pub fn lap(session: u64, player: u8, position: u8, lap: u8) -> Vec<u8> {
        let mut b = with_header(LAP_DATA, LAP_DATA_SIZE, session, player);
        // Other cars hold other values: the player's must be picked.
        for car in 0..CARS {
            let at = HEADER + car * LAP;
            b[at + 32] = 20;
            b[at + 33] = 99;
        }
        // 255: spectating, no player car to write.
        if usize::from(player) < CARS {
            let at = HEADER + usize::from(player) * LAP;
            b[at + 32] = position;
            b[at + 33] = lap;
        }
        b
    }

    #[must_use]
    pub fn telemetry(session: u64, player: u8, drs_open: bool) -> Vec<u8> {
        let mut b = with_header(CAR_TELEMETRY, CAR_TELEMETRY_SIZE, session, player);
        b[HEADER + usize::from(player) * TELEMETRY + 18] = u8::from(drs_open);
        b
    }

    #[must_use]
    pub fn status(
        session: u64,
        player: u8,
        flag: i8,
        drs_allowed: bool,
        fuel_laps: f32,
    ) -> Vec<u8> {
        let mut b = with_header(CAR_STATUS, CAR_STATUS_SIZE, session, player);
        let at = HEADER + usize::from(player) * STATUS;
        b[at + 13..at + 17].copy_from_slice(&fuel_laps.to_le_bytes());
        b[at + 22] = u8::from(drs_allowed);
        b[at + 28] = flag.to_le_bytes()[0];
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_cars_values_are_read() {
        assert_eq!(
            read(&fake::session(7, 58, 2)).map(|(_, p)| p),
            Some(Packet::Session {
                total_laps: 58,
                safety_car: 2
            })
        );
        let (h, p) = read(&fake::lap(7, 3, 4, 12)).unwrap();
        assert_eq!((h.session, h.player), (7, 3));
        assert_eq!(
            p,
            Packet::Lap {
                position: 4,
                lap: 12
            }
        );
        assert_eq!(
            read(&fake::telemetry(7, 21, true)).map(|(_, p)| p),
            Some(Packet::Telemetry { drs_open: true })
        );
        assert_eq!(
            read(&fake::status(7, 5, 3, true, -0.4)).map(|(_, p)| p),
            Some(Packet::Status {
                flag: 3,
                drs_allowed: true,
                fuel_laps: -0.4
            })
        );
    }

    #[test]
    fn other_formats_sizes_and_players_are_not_read() {
        let mut old = fake::lap(1, 0, 1, 1);
        old[0..2].copy_from_slice(&2024_u16.to_le_bytes());
        assert_eq!(header(&old).map(|h| h.format), Some(2024));
        assert_eq!(read(&old), None);

        let mut short = fake::status(1, 0, 0, false, 1.0);
        short.pop();
        assert_eq!(read(&short), None);

        // Spectating: no player car.
        assert_eq!(read(&fake::lap(1, 255, 1, 1)), None);
        assert_eq!(read(&[0; 10]), None);
        // Motion and the other packets are not read.
        let mut motion = fake::session(1, 1, 0);
        motion[6] = 0;
        assert_eq!(read(&motion), None);
    }
}
