//! Entry points for the fuzz targets in `fuzz/` and the robustness tests in
//! `tests/robustness.rs`. Not part of the public API.
//!
//! The contract under test: decoding *any* byte string must never panic. It may
//! return fewer samples than asked for (truncated or corrupt data), but it must
//! not crash, overflow or loop forever.

use crate::io::BitReader;
use crate::series::Series;
use crate::timestamp_encoders::TimestampDecoder;
use crate::value_encoders::ValueDecoder;

/// Decodes up to `num_samples` interleaved `(timestamp, value)` pairs from raw
/// chunk bytes, the same way a chunk iterator does. Returns how many decoded.
pub fn decode_chunk_bytes(data: &[u8], num_samples: u16) -> usize {
    let mut r = BitReader::new(data, 0);
    let mut ts = TimestampDecoder::new();
    let mut vals = ValueDecoder::new();
    let mut decoded = 0;
    for _ in 0..num_samples {
        let Some(_t) = ts.decode(&mut r) else { break };
        let Some(_v) = vals.decode(&mut r) else { break };
        decoded += 1;
    }
    decoded
}

/// Appends the samples to a fresh series (skipping ones the series rejects as
/// out of order), queries everything back, and checks the accepted samples
/// round-trip bit-for-bit. Returns `false` on any mismatch.
pub fn round_trip(samples: &[(i64, f64)]) -> bool {
    let mut series = Series::new();
    let mut accepted = Vec::new();
    for &(t, v) in samples {
        if series.append(t, v).is_ok() {
            accepted.push((t, v.to_bits()));
        }
    }
    let got: Vec<(i64, u64)> = series
        .query(i64::MIN, i64::MAX)
        .into_iter()
        .map(|(t, v)| (t, v.to_bits()))
        .collect();
    got == accepted
}
