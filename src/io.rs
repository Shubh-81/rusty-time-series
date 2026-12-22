use std::cmp::min;

pub(crate) struct BitWriter {
    pub buf: Vec<u8>,
    pub bit_pos: u8,
}

impl BitWriter {
    pub fn new() -> Self {
        return BitWriter {
            buf: vec![],
            bit_pos: 0,
        };
    }

    // Appends a single bit to a given byte and returns the updated byte
    fn append_bit_to_byte(byte: u8, bit: bool, pos: u8) -> u8 {
        return byte | ((bit as u8) << (7 - pos));
    }

    // Appends a set of bit to a given byte and returns the updated byte
    fn append_bits_to_byte(byte: u8, value: u8, start_pos: u8, end_pos: u8) -> u8 {
        // ensuring given input doesn't modify any other bits
        let length = end_pos - start_pos + 1;
        let byte_mask: u8 = ((1u16 << length) - 1) as u8;
        let sanitized_value = value & byte_mask;

        return byte | (sanitized_value << (7 - end_pos));
    }

    // Initializes next bytes with 0 to store the next bits
    fn initialize_next_byte(&mut self) {
        if self.bit_pos % 8 == 0 {
            self.buf.push(0);
        }
    }

    pub fn write_bit(&mut self, bit: bool) {
        BitWriter::initialize_next_byte(self);

        let ele = self.buf.last_mut().unwrap();
        *ele = BitWriter::append_bit_to_byte(*ele, bit, self.bit_pos);
        self.bit_pos += 1;
        self.bit_pos %= 8;
    }

    // Writes the last nbits of the value into the buffer, MSB
    pub fn write_bits(&mut self, value: u64, n: u8) {
        if n > 64 {
            return;
        }

        let mut remaining_bits_to_write = n;
        while remaining_bits_to_write > 0 {
            BitWriter::initialize_next_byte(self);

            // Check remaining space in buffer
            let remaining_bits_in_byte = 8 - self.bit_pos;
            let number_of_bits_to_write = min(remaining_bits_in_byte, remaining_bits_to_write);
            remaining_bits_to_write = remaining_bits_to_write - number_of_bits_to_write;

            // Mask to keep only bits required in this iteration to be written
            let byte_mask: u64 =
                (((1 << number_of_bits_to_write) as u64) - (1 as u64)) << remaining_bits_to_write;
            let final_input = ((value & byte_mask) >> remaining_bits_to_write) as u8;
            let ele = self.buf.last_mut().unwrap();
            *ele = BitWriter::append_bits_to_byte(
                *ele,
                final_input,
                self.bit_pos,
                self.bit_pos + number_of_bits_to_write - 1,
            );

            self.bit_pos += number_of_bits_to_write;
            self.bit_pos %= 8;
        }
    }
}

pub(crate) struct BitReader<'a> {
    pub buf: &'a [u8],
    pub pos: usize,
}

impl<'a> BitReader<'a> {
    pub fn new(buf: &'a [u8], pos: usize) -> Self {
        return Self { buf, pos };
    }

    fn read_byte(byte: u8, start_pos: usize, length: usize) -> u8 {
        let mask = ((1u16 << length) - 1) as u8;
        let remaining = 8 - start_pos - length;
        return (byte & (mask << remaining)) >> remaining;
    }

    pub fn read_bit(&mut self) -> Option<bool> {
        let buf_index = self.pos / 8;
        let byte_index = self.pos % 8;

        if buf_index >= self.buf.len() {
            return Option::None;
        }

        self.pos += 1;
        let buf_ele = self.buf[buf_index];
        return Option::Some((buf_ele & (1 << (7 - byte_index))) > 0);
    }

    pub fn read_bits(&mut self, n: u8) -> Option<u64> {
        if n == 0 {
            return Some(0);
        }

        if n > 64 {
            return Option::None;
        }

        let end_bit = self.pos + (n as usize) - 1;

        let end_byte_index = end_bit / 8;
        if end_byte_index >= self.buf.len() {
            return Option::None;
        }

        let mut res: u64 = 0;
        let mut bits_to_read = n as usize;
        while bits_to_read > 0 {
            let current_byte_index = self.pos / 8;
            let current_byte = self.buf[current_byte_index as usize];
            let remaining_bits = 8 - (self.pos % 8);
            let current_bits_to_read = min(remaining_bits, bits_to_read);
            bits_to_read -= current_bits_to_read;

            res = res << current_bits_to_read
                | (BitReader::read_byte(current_byte, self.pos % 8, current_bits_to_read) as u64);
            self.pos += current_bits_to_read;
        }

        return Option::Some(res);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_append_bit() {
        let mut b = 0b0000_0000;
        b = BitWriter::append_bit_to_byte(b, true, 2);
        b = BitWriter::append_bit_to_byte(b, true, 7);
        b = BitWriter::append_bit_to_byte(b, false, 1);

        assert_eq!(b, 0b0010_0001);
    }

    #[test]
    fn test_append_bits() {
        let mut b = 0b0100_0000;
        b = BitWriter::append_bits_to_byte(b, 0b0000_1010, 3, 6);
        assert_eq!(b, 0b0101_0100);
    }

    #[test]
    fn test_append_bits_sanitizes_larger_inputs() {
        let mut b = 0b0100_0000;
        b = BitWriter::append_bits_to_byte(b, 0b1111_1010, 3, 6);
        assert_eq!(b, 0b0101_0100);
    }

    #[test]
    fn test_bit_writer() {
        let mut bit_writer = BitWriter::new();
        bit_writer.write_bit(true);
        assert_eq!(bit_writer.buf, [0b1000_0000]);
        bit_writer.write_bit(false);
        assert_eq!(bit_writer.buf, [0b1000_0000]);
        bit_writer.write_bit(true);
        assert_eq!(bit_writer.buf, [0b1010_0000]);

        for _ in 0..10 {
            bit_writer.write_bit(true);
        }

        assert_eq!(bit_writer.buf, [0b1011_1111, 0b1111_1000]);
    }

    #[test]
    fn test_bits_writer() {
        let mut bit_writer = BitWriter::new();

        bit_writer.write_bit(true);
        assert_eq!(bit_writer.buf, [0b1000_0000]);
        bit_writer.write_bit(false);
        assert_eq!(bit_writer.buf, [0b1000_0000]);

        bit_writer.write_bits(0b1011_1101_1011_1101, 12);
        assert_eq!(bit_writer.buf, [0b1011_0110, 0b1111_0100]);
    }

    #[test]
    fn read_bit() {
        let buf = vec![0b1011_0110, 0b1111_0100];
        let mut bit_reader = BitReader::new(&buf, 0);
        let b = bit_reader.read_bit();
        assert_eq!(b, Some(true));
        assert_eq!(bit_reader.pos, 1);
        let b = bit_reader.read_bit();
        assert_eq!(b, Some(false));
        assert_eq!(bit_reader.pos, 2);
        let b = bit_reader.read_bit();
        assert_eq!(b, Some(true));
        assert_eq!(bit_reader.pos, 3);
        for _ in 0..50 {
            bit_reader.read_bit();
        }
        let b = bit_reader.read_bit();
        assert_eq!(b, None);
        assert_eq!(bit_reader.pos, 16);
    }

    #[test]
    fn read_bits() {
        let buf = vec![0b1011_0110, 0b1111_0100];
        let mut bit_reader = BitReader::new(&buf, 0);
        let b = bit_reader.read_bits(5);
        assert_eq!(b, Some(0b10110));
        let b = bit_reader.read_bits(7);
        assert_eq!(b, Some(0b1101111));
        let b = bit_reader.read_bits(7);
        assert_eq!(b, None);
    }

    #[test]
    fn round_trip_test() {
        let mut bit_writer = BitWriter::new();

        bit_writer.write_bit(true);
        assert_eq!(bit_writer.buf, [0b1000_0000]);
        bit_writer.write_bit(false);
        assert_eq!(bit_writer.buf, [0b1000_0000]);
        bit_writer.write_bits(0b1011_1101_1011_1101, 12);

        let mut bit_reader = BitReader::new(&bit_writer.buf, 0);
        let b = bit_reader.read_bit();
        assert_eq!(b, Some(true));
        let b = bit_reader.read_bits(10);
        assert_eq!(b, Some(0b0110110111))
    }

    #[test]
    fn incorrect_cases_handled_gracefully_writer() {
        let mut bit_writer = BitWriter::new();

        bit_writer.write_bit(true);
        assert_eq!(bit_writer.buf, [0b1000_0000]);
        bit_writer.write_bit(false);
        assert_eq!(bit_writer.buf, [0b1000_0000]);

        bit_writer.write_bits(0b1011_1101_1011_1101, 68);
        assert_eq!(bit_writer.buf, [0b1000_0000]);
    }

    #[test]
    fn incorrect_cases_handled_gracefully_reader() {
        let buf = vec![0b1011_0110, 0b1111_0100];
        let mut bit_reader = BitReader::new(&buf, 0);
        let b = bit_reader.read_bits(0);
        assert_eq!(b, Some(0));
        let b = bit_reader.read_bits(201);
        assert_eq!(b, None);
    }

    #[test]
    fn limit_cases_handled_writer() {
        let mut bit_writer = BitWriter::new();
        bit_writer.write_bits(18446744073709551615, 64);

        let mut bit_reader = BitReader::new(&bit_writer.buf, 0);
        let b = bit_reader.read_bits(64);
        assert_eq!(b, Some(18446744073709551615));
    }
}
