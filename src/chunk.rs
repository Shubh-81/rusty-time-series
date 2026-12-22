use crate::{
    io::{BitReader, BitWriter},
    timestamp_encoders::{TimestampDecoder, TimestampEncoder},
    value_encoders::{ValueDecoder, ValueEncoder},
};

const MAX_SAMPLES: u16 = 120;

pub(crate) struct Chunk {
    w: BitWriter,
    ts: TimestampEncoder,
    vals: ValueEncoder,
    num_samples: u16,
    pub min_t: i64,
    pub max_t: i64,
    last_t: Option<i64>,
}

/// Why a sample was rejected.
#[derive(Debug, PartialEq)]
pub enum AppendError {
    /// The timestamp is not strictly greater than the previous sample's.
    /// Delta encoding can only append, so older or duplicate timestamps are rejected.
    OutOfOrder,
    /// The chunk already holds its maximum number of samples.
    Full,
}

impl Chunk {
    pub fn new(t: Option<i64>) -> Self {
        Self {
            w: BitWriter::new(),
            ts: TimestampEncoder::new(),
            vals: ValueEncoder::new(),
            num_samples: 0,
            min_t: t.unwrap_or(0),
            max_t: t.unwrap_or(0),
            last_t: t,
        }
    }

    pub fn append(&mut self, t: i64, v: f64) -> Result<(), AppendError> {
        if self.num_samples >= MAX_SAMPLES {
            return Err(AppendError::Full);
        }

        if let Some(val) = self.last_t {
            if t <= val {
                return Err(AppendError::OutOfOrder);
            }
        }

        if self.num_samples == 0 {
            self.min_t = t;
            self.max_t = t;
        } else if t <= self.max_t {
            return Err(AppendError::OutOfOrder);
        }

        self.ts.encode(&mut self.w, t);
        self.vals.encode(&mut self.w, v);

        self.num_samples += 1;
        self.max_t = t;

        return Ok(());
    }

    /// Encoded size of this chunk in bytes.
    pub fn size_bytes(&self) -> usize {
        self.w.buf.len()
    }

    pub fn is_full(&self) -> bool {
        return self.num_samples >= MAX_SAMPLES;
    }

    pub fn iter(&self) -> ChunkIter<'_> {
        let bit_reader = BitReader::new(&self.w.buf, 0);
        ChunkIter {
            r: bit_reader,
            ts: TimestampDecoder::new(),
            vals: ValueDecoder::new(),
            remaining: self.num_samples,
        }
    }
}

pub(crate) struct ChunkIter<'a> {
    r: BitReader<'a>,
    ts: TimestampDecoder,
    vals: ValueDecoder,
    remaining: u16,
}

impl Iterator for ChunkIter<'_> {
    type Item = (i64, f64);

    fn next(&mut self) -> Option<(i64, f64)> {
        if self.remaining == 0 {
            return None;
        }

        let t = self.ts.decode(&mut self.r)?;
        let v = self.vals.decode(&mut self.r)?;
        self.remaining -= 1;
        return Some((t, v));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chunk_encode_decode() {
        let mut chunk = Chunk::new(None);

        assert_eq!(chunk.append(10, 1.5), Ok(()));
        assert_eq!(chunk.append(20, 2.5), Ok(()));
        assert_eq!(chunk.append(15, 2.5), Err(AppendError::OutOfOrder));
        assert_eq!(chunk.max_t, 20);
        assert_eq!(chunk.min_t, 10);
        assert_eq!(chunk.num_samples, 2);

        let mut it = chunk.iter();
        assert_eq!(it.next(), Some((10, 1.5)));
        assert_eq!(it.next(), Some((20, 2.5)));
        assert_eq!(it.next(), None);
    }
}
