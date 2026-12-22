//! Deterministic robustness tests: the stable-Rust counterpart of the fuzz
//! targets in `fuzz/`. Decoding must never panic on corrupt input, and the
//! encoder must handle the full i64 / f64 range.

use rusty_time_series::analysis::{Rng, ValueShape, ts_jitter};
use rusty_time_series::fuzzing::{decode_chunk_bytes, round_trip};

/// A real, valid encoded chunk to corrupt: 120 jittered samples of a messy gauge.
fn valid_chunk() -> Vec<u8> {
    let ts = ts_jitter(120, 15_000, 50, 1);
    let vals = ValueShape::GaugeTwoDecimals.generate(120, 1);
    rusty_time_series::analysis::encode_chunk_bytes(&ts, &vals)
}

#[test]
fn valid_chunk_decodes_fully() {
    assert_eq!(decode_chunk_bytes(&valid_chunk(), 120), 120);
}

#[test]
fn truncated_chunks_never_panic() {
    let bytes = valid_chunk();
    for len in 0..bytes.len() {
        let n = decode_chunk_bytes(&bytes[..len], 120);
        assert!(
            n < 120,
            "decoded all 120 samples from only {len} of {} bytes",
            bytes.len()
        );
    }
}

#[test]
fn single_bit_flips_never_panic() {
    let bytes = valid_chunk();
    for byte in 0..bytes.len() {
        for bit in 0..8 {
            let mut corrupt = bytes.clone();
            corrupt[byte] ^= 1 << bit;
            decode_chunk_bytes(&corrupt, 120);
        }
    }
}

#[test]
fn random_bytes_never_panic() {
    let mut rng = Rng::new(0xC0FFEE);
    for _ in 0..20_000 {
        let len = rng.range(0, 64) as usize;
        let data: Vec<u8> = (0..len).map(|_| rng.next_u64() as u8).collect();
        decode_chunk_bytes(&data, 120);
    }
}

#[test]
fn special_float_values_round_trip() {
    let specials = [
        0.0,
        -0.0,
        1.0,
        -1.0,
        1.0000000000000002,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MIN,
        f64::MAX,
        f64::MIN_POSITIVE,
        5e-324,
        f64::EPSILON,
    ];
    let samples: Vec<(i64, f64)> = specials
        .iter()
        .enumerate()
        .map(|(i, &v)| (1_000 + i as i64, v))
        .collect();
    assert!(round_trip(&samples));
}

#[test]
fn every_xor_edge_case_round_trips() {
    // leading zeros > 31 (capped), meaningful = 64 (written as 0), sign flips,
    // and a window reuse right after a 64-bit window.
    let vals = [
        1.0,
        1.0000000000000002,
        -1.0,
        1.0000000000000002,
        3.0,
        -3.0,
        3.0,
    ];
    let samples: Vec<(i64, f64)> = vals
        .iter()
        .enumerate()
        .map(|(i, &v)| (i as i64, v))
        .collect();
    assert!(round_trip(&samples));
}

#[test]
fn random_floats_across_many_chunks_round_trip() {
    let mut rng = Rng::new(99);
    let samples: Vec<(i64, f64)> = (0..1_000)
        .map(|i| (i * 15_000, f64::from_bits(rng.next_u64())))
        .collect();
    assert!(round_trip(&samples));
}

#[test]
fn extreme_timestamps_round_trip() {
    let samples = [
        (i64::MIN, 1.0),
        (i64::MIN + 1, 2.0),
        (0, 3.0),
        (i64::MAX - 1, 4.0),
        (i64::MAX, 5.0),
    ];
    assert!(round_trip(&samples));
}

#[test]
fn negative_to_max_timestamp_round_trips() {
    assert!(round_trip(&[(-1, 1.0), (i64::MAX, 2.0)]));
}
