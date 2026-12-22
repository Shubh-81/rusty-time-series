//! Any sequence of samples the series accepts must decode back bit-for-bit.
//! Every 16 input bytes become one sample: 8 for the timestamp, 8 for the
//! raw bits of the value (so NaNs, infinities and subnormals all show up).
//!
//! cargo +nightly fuzz run round_trip
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let samples: Vec<(i64, f64)> = data
        .chunks_exact(16)
        .map(|c| {
            let t = i64::from_le_bytes(c[..8].try_into().unwrap());
            let v = f64::from_bits(u64::from_le_bytes(c[8..].try_into().unwrap()));
            (t, v)
        })
        .collect();
    assert!(rusty_time_series::fuzzing::round_trip(&samples));
});
