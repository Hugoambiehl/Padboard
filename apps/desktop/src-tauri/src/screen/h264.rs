//! H.264 access units (Annex B) as the tablet needs them: its decoder
//! starts on a key frame only with the parameter sets (SPS, PPS) before
//! it. An encoder that sends them once (Media Foundation's) gets them
//! repeated here before every key frame. Pure, tested on every platform.

/// NAL unit types: sequence and picture parameter sets.
const SPS: u8 = 7;
const PPS: u8 = 8;

/// The NAL units of an Annex B access unit: (type, the unit with its
/// start code).
fn units(data: &[u8]) -> Vec<(u8, &[u8])> {
    // Start code positions (00 00 01, possibly after one more 00).
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            let begin = if i > 0 && data[i - 1] == 0 { i - 1 } else { i };
            starts.push((begin, i + 3));
            i += 3;
        } else {
            i += 1;
        }
    }
    starts
        .iter()
        .enumerate()
        .filter_map(|(n, &(begin, header))| {
            let end = starts.get(n + 1).map_or(data.len(), |&(next, _)| next);
            let kind = data.get(header)? & 0x1f;
            Some((kind, &data[begin..end]))
        })
        .collect()
}

/// Remembers the last parameter sets and puts them before key frames
/// that come without.
#[derive(Debug, Default)]
pub struct ParameterSets {
    stored: Vec<u8>,
}

impl ParameterSets {
    /// Parameter sets known before the first frame (Media Foundation's
    /// `MF_MT_MPEG_SEQUENCE_HEADER`, Annex B).
    pub fn remember(&mut self, header: &[u8]) {
        let sets: Vec<u8> = units(header)
            .into_iter()
            .filter(|(kind, _)| matches!(*kind, SPS | PPS))
            .flat_map(|(_, unit)| unit.iter().copied())
            .collect();
        if !sets.is_empty() {
            self.stored = sets;
        }
    }

    /// `frame` as sent: a key frame without parameter sets gets the last
    /// ones in front.
    #[must_use]
    pub fn complete(&mut self, frame: Vec<u8>, key_frame: bool) -> Vec<u8> {
        let kinds: Vec<u8> = units(&frame).iter().map(|(kind, _)| *kind).collect();
        if kinds.contains(&SPS) && kinds.contains(&PPS) {
            self.remember(&frame);
            return frame;
        }
        if !key_frame || self.stored.is_empty() {
            return frame;
        }
        let mut out = Vec::with_capacity(self.stored.len() + frame.len());
        out.extend_from_slice(&self.stored);
        out.extend_from_slice(&frame);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPS_UNIT: [u8; 7] = [0, 0, 0, 1, 0x67, 0x42, 0x00];
    const PPS_UNIT: [u8; 6] = [0, 0, 0, 1, 0x68, 0xce];
    const IDR: [u8; 6] = [0, 0, 1, 0x65, 0x88, 0x84];
    const P: [u8; 6] = [0, 0, 1, 0x41, 0x9a, 0x00];

    #[test]
    fn units_are_split_on_both_start_codes() {
        let au = [&SPS_UNIT[..], &PPS_UNIT, &IDR].concat();
        let kinds: Vec<u8> = units(&au).iter().map(|(k, _)| *k).collect();
        assert_eq!(kinds, [7, 8, 5]);
        assert_eq!(units(&au)[2].1, IDR);
    }

    #[test]
    fn a_key_frame_without_parameter_sets_gets_the_last_ones() {
        let mut sets = ParameterSets::default();
        // Nothing known yet: unchanged.
        assert_eq!(sets.complete(IDR.to_vec(), true), IDR);
        let first = [&SPS_UNIT[..], &PPS_UNIT, &IDR].concat();
        assert_eq!(sets.complete(first.clone(), true), first);
        // P-frames are left alone; a later key frame gets them.
        assert_eq!(sets.complete(P.to_vec(), false), P);
        assert_eq!(sets.complete(IDR.to_vec(), true), first);
    }

    #[test]
    fn a_sequence_header_known_beforehand_is_used() {
        let mut sets = ParameterSets::default();
        sets.remember(&[&SPS_UNIT[..], &PPS_UNIT].concat());
        assert_eq!(
            sets.complete(IDR.to_vec(), true),
            [&SPS_UNIT[..], &PPS_UNIT, &IDR].concat()
        );
    }
}
