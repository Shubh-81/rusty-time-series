use crate::io::{BitReader, BitWriter};

pub(crate) struct ValueEncoder {
    prev_val: u64,
    count: u64,
    leading_zero: u8,
    meaningful_bits_count: u8,
}

impl ValueEncoder {
    pub fn new() -> Self {
        return Self {
            prev_val: 0,
            count: 0,
            leading_zero: 0,
            meaningful_bits_count: 0,
        };
    }

    pub fn encode(&mut self, w: &mut BitWriter, t: f64) {
        let t_bits = t.to_bits();

        if self.count == 0 {
            w.write_bits(t_bits, 64);
            self.count += 1;
            self.prev_val = t_bits;
            return;
        }

        let xor = self.prev_val ^ t_bits;

        // CASE A: Same as previous, only one bit
        if xor == 0 {
            w.write_bit(false);
            self.prev_val = t_bits;
            self.count += 1;
            return;
        }

        let leading_zeroes = std::cmp::min(xor.leading_zeros(), 31) as u8;
        let trailing_zeroes = xor.trailing_zeros() as u8;
        let meaningful_bits_count = 64 - leading_zeroes - trailing_zeroes;

        let last_bits = leading_zeroes + meaningful_bits_count;
        let prev_last_bits = self.leading_zero + self.meaningful_bits_count;

        // CASE B: Fits inside the previous window
        if leading_zeroes >= self.leading_zero && last_bits <= prev_last_bits {
            w.write_bits(0b10, 2);
            w.write_bits(xor >> (64 - prev_last_bits), self.meaningful_bits_count);
            self.prev_val = t_bits;
            self.count += 1;
            return;
        }

        // CASE C: New window
        w.write_bits(0b11, 2); // window identifier
        w.write_bits(leading_zeroes as u64, 5); // Leading zero in 5 bits
        w.write_bits(meaningful_bits_count as u64, 6); // Meaningful bits count in 6 bits
        w.write_bits(xor >> trailing_zeroes, meaningful_bits_count); // Meaningful bits

        self.prev_val = t_bits;
        self.count += 1;
        self.leading_zero = leading_zeroes;
        self.meaningful_bits_count = meaningful_bits_count;
    }
}

pub(crate) struct ValueDecoder {
    prev: Option<u64>,
    window: Option<(u8, u8)>,
}

impl ValueDecoder {
    pub fn new() -> Self {
        Self {
            prev: None,
            window: None,
        }
    }

    pub fn decode(&mut self, r: &mut BitReader) -> Option<f64> {
        let Some(prev) = self.prev else {
            let bits = r.read_bits(64)?;
            self.prev = Some(bits);
            return Some(f64::from_bits(bits));
        };

        let xor = if !r.read_bit()? {
            0
        } else if !r.read_bit()? {
            let (lead, len) = self.window?;
            r.read_bits(len)? << (64 - lead - len)
        } else {
            let lead = r.read_bits(5)? as u8;
            let len = match r.read_bits(6)? as u8 {
                0 => 64,
                n => n,
            };
            let bits = r.read_bits(len)?;
            self.window = Some((lead, len));
            if (lead + len) > 64 {
                return None;
            }
            bits << (64 - lead - len)
        };

        let bits = prev ^ xor;
        self.prev = Some(bits);
        Some(f64::from_bits(bits))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_encode_decode() {
        let mut bit_writer = BitWriter::new();
        let mut value_encoder = ValueEncoder::new();

        value_encoder.encode(&mut bit_writer, 12.0);
        assert_eq!(value_encoder.count, 1);
        assert_eq!(value_encoder.prev_val, (12.0f64).to_bits());
        assert_eq!(
            bit_writer.buf,
            vec![
                0b0100_0000,
                0b0010_1000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
            ]
        );

        value_encoder.encode(&mut bit_writer, 12.0);
        assert_eq!(value_encoder.count, 2);
        assert_eq!(value_encoder.prev_val, (12.0f64).to_bits());
        assert_eq!(
            bit_writer.buf,
            vec![
                0b0100_0000,
                0b0010_1000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000
            ]
        );

        value_encoder.encode(&mut bit_writer, 24.0);
        assert_eq!(value_encoder.count, 3);
        assert_eq!(value_encoder.prev_val, (24.0f64).to_bits());
        assert_eq!(value_encoder.leading_zero, 11);
        assert_eq!(value_encoder.meaningful_bits_count, 1);
        assert_eq!(
            bit_writer.buf,
            vec![
                0b0100_0000,
                0b0010_1000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0110_1011,
                0b0000_0110
            ]
        );

        value_encoder.encode(&mut bit_writer, 15.0);
        assert_eq!(value_encoder.count, 4);
        assert_eq!(value_encoder.prev_val, (15.0f64).to_bits());
        assert_eq!(value_encoder.leading_zero, 11);
        assert_eq!(value_encoder.meaningful_bits_count, 4);
        assert_eq!(
            bit_writer.buf,
            vec![
                0b0100_0000,
                0b0010_1000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0110_1011,
                0b0000_0111,
                0b1010_1100,
                0b0100_1011
            ]
        );

        value_encoder.encode(&mut bit_writer, 12.0);
        assert_eq!(value_encoder.count, 5);
        assert_eq!(value_encoder.prev_val, (12.0f64).to_bits());
        assert_eq!(value_encoder.leading_zero, 11);
        assert_eq!(value_encoder.meaningful_bits_count, 4);
        assert_eq!(
            bit_writer.buf,
            vec![
                0b0100_0000,
                0b0010_1000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0110_1011,
                0b0000_0111,
                0b1010_1100,
                0b0100_1011,
                0b1000_1100
            ]
        );

        value_encoder.encode(&mut bit_writer, 12.5);
        assert_eq!(value_encoder.count, 6);
        assert_eq!(value_encoder.prev_val, (12.5f64).to_bits());
        assert_eq!(value_encoder.leading_zero, 15);
        assert_eq!(value_encoder.meaningful_bits_count, 1);
        assert_eq!(
            bit_writer.buf,
            vec![
                0b0100_0000,
                0b0010_1000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0000_0000,
                0b0110_1011,
                0b0000_0111,
                0b1010_1100,
                0b0100_1011,
                0b1000_1111,
                0b0111_1000,
                0b0011_0000
            ]
        );

        let mut bit_reader = BitReader::new(&bit_writer.buf, 0);
        let mut value_decoder = ValueDecoder::new();

        assert_eq!(value_decoder.decode(&mut bit_reader), Some(12.0));
        assert_eq!(value_decoder.decode(&mut bit_reader), Some(12.0));
        assert_eq!(value_decoder.decode(&mut bit_reader), Some(24.0));
        assert_eq!(value_decoder.decode(&mut bit_reader), Some(15.0));
        assert_eq!(value_decoder.decode(&mut bit_reader), Some(12.0));
        assert_eq!(value_decoder.decode(&mut bit_reader), Some(12.5));
    }
}
