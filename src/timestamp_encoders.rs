use crate::io::{BitReader, BitWriter};

const TIERS: &[u8] = &[0, 14, 17, 20, 64];
const MAX_BIT: usize = 4;

pub(crate) struct TimestampEncoder {
    prev_t: i64,
    prev_delta: i64,
    count: u64,
}

impl TimestampEncoder {
    pub fn new() -> Self {
        return Self {
            prev_t: 0,
            prev_delta: 0,
            count: 0,
        };
    }

    pub fn encode(&mut self, w: &mut BitWriter, t: i64) {
        let delta = t - self.prev_t;
        let dod = delta.wrapping_sub(self.prev_delta);

        for (i, &tier) in TIERS.iter().enumerate() {
            let fits = match tier {
                0 => dod == 0,
                64 => true,
                n => {
                    let half = 1i64 << (n - 1);
                    -half <= dod && dod < half
                }
            };

            if fits {
                let mut num_bits = 0;
                for _ in 0..i {
                    num_bits = (num_bits << 1) | 1;
                }

                let size_bits = std::cmp::min(i + 1, MAX_BIT);
                let remaining_bits = size_bits - i;
                w.write_bits(num_bits << remaining_bits, size_bits as u8);
                w.write_bits(dod as u64, tier);

                break;
            }
        }

        self.prev_t = t;
        self.prev_delta = delta;
        self.count += 1;
    }
}

pub(crate) struct TimestampDecoder {
    prev_t: i64,
    prev_delta: i64,
    count: u64,
}

impl TimestampDecoder {
    pub fn new() -> Self {
        return Self {
            prev_t: 0,
            prev_delta: 0,
            count: 0,
        };
    }

    fn sign_extend(raw_input: u64, num_bits: u8) -> i64 {
        if num_bits == 0 {
            return 0;
        }
        debug_assert!((1..=64).contains(&num_bits));
        let shift = 64 - num_bits;
        ((raw_input << shift) as i64) >> shift
    }

    pub fn decode(&mut self, r: &mut BitReader) -> Option<i64> {
        let mut count_1 = 0;
        loop {
            let b = r.read_bit();

            if let Some(bt) = b {
                if !bt {
                    break;
                }

                count_1 += 1;
                if count_1 == 4 {
                    break;
                }
            } else {
                return Option::None;
            }
        }

        if count_1 >= TIERS.len() {
            return Option::None;
        }

        let count_bits = TIERS[count_1 as usize];
        if let Some(dod) = r.read_bits(count_bits) {
            let dod = TimestampDecoder::sign_extend(dod, count_bits);
            let timestamp = dod.wrapping_add(self.prev_delta).wrapping_add(self.prev_t);
            self.prev_delta = timestamp.wrapping_sub(self.prev_t);
            self.prev_t = timestamp;
            self.count += 1;
            return Some(timestamp);
        } else {
            return Option::None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_single_encoding() {
        let mut timestamp_encoder = TimestampEncoder::new();

        let mut bit_writer = BitWriter::new();
        timestamp_encoder.encode(&mut bit_writer, 0b1100);

        assert_eq!(timestamp_encoder.count, 1);
        assert_eq!(timestamp_encoder.prev_t, 0b1100);
        assert_eq!(timestamp_encoder.prev_delta, 0b1100);
        assert_eq!(bit_writer.buf, vec![0b1000_0000, 0b0000_1100]);
    }

    #[test]
    fn test_progressive_encoding() {
        let mut timestamp_encoder = TimestampEncoder::new();
        let mut bit_writer = BitWriter::new();

        timestamp_encoder.encode(&mut bit_writer, 0b1100);
        assert_eq!(timestamp_encoder.count, 1);
        assert_eq!(timestamp_encoder.prev_t, 0b1100);
        assert_eq!(timestamp_encoder.prev_delta, 0b1100);
        assert_eq!(bit_writer.buf, vec![0b1000_0000, 0b0000_1100]);

        timestamp_encoder.encode(&mut bit_writer, 0b1111);
        assert_eq!(timestamp_encoder.count, 2);
        assert_eq!(timestamp_encoder.prev_t, 0b1111);
        assert_eq!(timestamp_encoder.prev_delta, 0b0011);
        assert_eq!(
            bit_writer.buf,
            vec![0b1000_0000, 0b0000_1100, 0b1011_1111, 0b1111_0111]
        );

        timestamp_encoder.encode(&mut bit_writer, 0b10010);
        assert_eq!(timestamp_encoder.count, 3);
        assert_eq!(timestamp_encoder.prev_t, 0b10010);
        assert_eq!(timestamp_encoder.prev_delta, 0b0011);
        assert_eq!(
            bit_writer.buf,
            vec![
                0b1000_0000,
                0b0000_1100,
                0b1011_1111,
                0b1111_0111,
                0b0000_0000
            ]
        );

        timestamp_encoder.encode(&mut bit_writer, 0b10110);
        assert_eq!(timestamp_encoder.count, 4);
        assert_eq!(timestamp_encoder.prev_t, 0b10110);
        assert_eq!(timestamp_encoder.prev_delta, 0b100);
        assert_eq!(
            bit_writer.buf,
            vec![
                0b1000_0000,
                0b0000_1100,
                0b1011_1111,
                0b1111_0111,
                0b0100_0000,
                0b0000_0000,
                0b1000_0000
            ]
        );
    }

    #[test]
    fn test_progressive_decoding() {
        let mut timestamp_encoder = TimestampEncoder::new();
        let mut bit_writer = BitWriter::new();

        timestamp_encoder.encode(&mut bit_writer, 0b1100);
        assert_eq!(timestamp_encoder.count, 1);
        assert_eq!(timestamp_encoder.prev_t, 0b1100);
        assert_eq!(timestamp_encoder.prev_delta, 0b1100);
        assert_eq!(bit_writer.buf, vec![0b1000_0000, 0b0000_1100]);

        timestamp_encoder.encode(&mut bit_writer, 0b1111);
        assert_eq!(timestamp_encoder.count, 2);
        assert_eq!(timestamp_encoder.prev_t, 0b1111);
        assert_eq!(timestamp_encoder.prev_delta, 0b0011);
        assert_eq!(
            bit_writer.buf,
            vec![0b1000_0000, 0b0000_1100, 0b1011_1111, 0b1111_0111]
        );

        timestamp_encoder.encode(&mut bit_writer, 0b10010);
        assert_eq!(timestamp_encoder.count, 3);
        assert_eq!(timestamp_encoder.prev_t, 0b10010);
        assert_eq!(timestamp_encoder.prev_delta, 0b0011);
        assert_eq!(
            bit_writer.buf,
            vec![
                0b1000_0000,
                0b0000_1100,
                0b1011_1111,
                0b1111_0111,
                0b0000_0000
            ]
        );

        timestamp_encoder.encode(&mut bit_writer, 0b10110);
        assert_eq!(timestamp_encoder.count, 4);
        assert_eq!(timestamp_encoder.prev_t, 0b10110);
        assert_eq!(timestamp_encoder.prev_delta, 0b100);
        assert_eq!(
            bit_writer.buf,
            vec![
                0b1000_0000,
                0b0000_1100,
                0b1011_1111,
                0b1111_0111,
                0b0100_0000,
                0b0000_0000,
                0b1000_0000
            ]
        );

        let mut timestamp_decoder = TimestampDecoder::new();
        let mut bit_reader = BitReader::new(&bit_writer.buf, 0);

        let b = timestamp_decoder.decode(&mut bit_reader);
        assert_eq!(b, Some(0b1100));
        assert_eq!(timestamp_decoder.count, 1);
        assert_eq!(timestamp_decoder.prev_t, 0b1100);
        assert_eq!(timestamp_decoder.prev_delta, 0b1100);

        let b = timestamp_decoder.decode(&mut bit_reader);
        assert_eq!(b, Some(0b1111));
        assert_eq!(timestamp_decoder.count, 2);
        assert_eq!(timestamp_decoder.prev_t, 0b1111);
        assert_eq!(timestamp_decoder.prev_delta, 0b0011);

        let b = timestamp_decoder.decode(&mut bit_reader);
        assert_eq!(b, Some(0b10010));
        assert_eq!(timestamp_decoder.count, 3);
        assert_eq!(timestamp_decoder.prev_t, 0b10010);
        assert_eq!(timestamp_decoder.prev_delta, 0b0011);

        let b = timestamp_decoder.decode(&mut bit_reader);
        assert_eq!(b, Some(0b10110));
        assert_eq!(timestamp_decoder.count, 4);
        assert_eq!(timestamp_decoder.prev_t, 0b10110);
        assert_eq!(timestamp_decoder.prev_delta, 0b100);
    }

    #[test]
    fn test_progressive_decoding_limits() {
        const T: i64 =
            0b0100_1100_1100_1100_1100_1100_1100_1100_1100_1100_1100_1100_1100_1100_1100_1100;

        // (timestamp, expected delta, expected buf.len() in bytes after encoding)
        //  sample 1: dod = T              → tier 64 ('1111' + 64)  → 68 bits
        //  sample 2: dod = 15000 - T      → tier 64, negative      → 136 bits
        //  sample 3: dod = 0              → '0'                    → 137 bits
        //  sample 4: dod = +5 (late)      → tier 14                → 153 bits
        //  sample 5: dod = -10 (catch up) → tier 14, negative      → 169 bits
        //  sample 6: dod = +30005 (gap)   → tier 17                → 189 bits
        let samples: [(i64, i64, usize); 6] = [
            (T, T, 9),
            (T + 15000, 15000, 17),
            (T + 30000, 15000, 18),
            (T + 45005, 15005, 20),
            (T + 60000, 14995, 22),
            (T + 105000, 45000, 24),
        ];

        let mut timestamp_encoder = TimestampEncoder::new();
        let mut bit_writer = BitWriter::new();

        for (i, &(t, delta, buf_len)) in samples.iter().enumerate() {
            timestamp_encoder.encode(&mut bit_writer, t);
            assert_eq!(
                timestamp_encoder.count,
                i as u64 + 1,
                "count after sample {}",
                i + 1
            );
            assert_eq!(timestamp_encoder.prev_t, t, "prev_t after sample {}", i + 1);
            assert_eq!(
                timestamp_encoder.prev_delta,
                delta,
                "prev_delta after sample {}",
                i + 1
            );
            assert_eq!(
                bit_writer.buf.len(),
                buf_len,
                "buf length after sample {}",
                i + 1
            );
        }

        assert_eq!(
            bit_writer.buf,
            vec![
                0b1111_0100,
                0b1100_1100,
                0b1100_1100,
                0b1100_1100,
                0b1100_1100,
                0b1100_1100,
                0b1100_1100,
                0b1100_1100,
                0b1100_1111,
                0b1011_0011,
                0b0011_0011,
                0b0011_0011,
                0b0011_0011,
                0b0011_0011,
                0b0011_0011,
                0b0110_1101,
                0b1100_1100,
                0b0100_0000,
                0b0000_0010,
                0b1101_1111,
                0b1111_1011,
                0b0110_0011,
                0b1010_1001,
                0b1010_1000,
            ]
        );

        let mut timestamp_decoder = TimestampDecoder::new();
        let mut bit_reader = BitReader::new(&bit_writer.buf, 0);

        for (i, &(t, delta, _)) in samples.iter().enumerate() {
            assert_eq!(
                timestamp_decoder.decode(&mut bit_reader),
                Some(t),
                "decoded sample {}",
                i + 1
            );
            assert_eq!(
                timestamp_decoder.prev_delta,
                delta,
                "decoder prev_delta after sample {}",
                i + 1
            );
        }
        assert_eq!(bit_reader.pos, 189);
    }
}
