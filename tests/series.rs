//! Series behaviour through the public API: chunk boundaries (120 samples per
//! chunk), inclusive query bounds across chunks, and append rejection.
//! Fixed-seed data only.

use rusty_time_series::analysis::{Rng, ValueShape, ts_jitter};
use rusty_time_series::{AppendError, Series};

const CHUNK: usize = 120;

fn bits(v: &[(i64, f64)]) -> Vec<(i64, u64)> {
    v.iter().map(|&(t, x)| (t, x.to_bits())).collect()
}

fn series_of(samples: &[(i64, f64)]) -> Series {
    let mut s = Series::new();
    for &(t, v) in samples {
        s.append(t, v).unwrap();
    }
    s
}

fn samples(n: usize, seed: u64) -> Vec<(i64, f64)> {
    let ts = ts_jitter(n, 15_000, 50, seed);
    let vals = ValueShape::GaugeTwoDecimals.generate(n, seed);
    ts.into_iter().zip(vals).collect()
}

#[test]
fn empty_series_returns_nothing() {
    let s = Series::new();
    assert!(s.query(i64::MIN, i64::MAX).is_empty());
    // An empty head chunk defaults to min_t = max_t = 0; it must still yield nothing.
    assert!(s.query(0, 0).is_empty());
}

#[test]
fn full_round_trip_at_every_chunk_boundary() {
    for n in [
        1,
        2,
        3,
        CHUNK - 1,
        CHUNK,
        CHUNK + 1,
        2 * CHUNK,
        2 * CHUNK + 1,
        1_000,
    ] {
        let data = samples(n, 7);
        let got = series_of(&data).query(i64::MIN, i64::MAX);
        assert_eq!(bits(&got), bits(&data), "n = {n}");
    }
}

#[test]
fn every_single_point_query_finds_its_sample() {
    // 3+ chunks; probing each timestamp hits the first/last sample of every chunk.
    let data = samples(3 * CHUNK + 5, 3);
    let s = series_of(&data);
    for &(t, v) in &data {
        assert_eq!(bits(&s.query(t, t)), bits(&[(t, v)]), "t = {t}");
    }
}

#[test]
fn query_bounds_are_inclusive_across_chunk_edges() {
    let data = samples(3 * CHUNK, 5);
    let s = series_of(&data);
    // Index pairs touching and straddling the chunk edges at 119|120 and 239|240.
    for (lo, hi) in [
        (0, 0),
        (118, 121),
        (119, 120),
        (120, 120),
        (119, 119),
        (239, 240),
        (100, 250),
        (0, 359),
    ] {
        let got = s.query(data[lo].0, data[hi].0);
        assert_eq!(bits(&got), bits(&data[lo..=hi]), "[{lo}, {hi}]");
    }
}

#[test]
fn queries_between_or_outside_samples() {
    let data: Vec<(i64, f64)> = (0..2 * CHUNK as i64).map(|i| (i * 10, i as f64)).collect();
    let s = series_of(&data);
    assert!(s.query(i64::MIN, -1).is_empty());
    assert!(s.query(2_391, i64::MAX).is_empty()); // last t = 2390
    assert!(s.query(1, 9).is_empty()); // strictly between two samples
    assert!(s.query(50, 40).is_empty()); // start > end
    assert_eq!(bits(&s.query(1_191, 1_209)), bits(&data[120..=120])); // first of chunk 2 only
}

#[test]
fn random_ranges_match_a_linear_scan() {
    let data = samples(5 * CHUNK + 17, 11);
    let s = series_of(&data);
    let lo = data[0].0 - 20_000;
    let hi = data.last().unwrap().0 + 20_000;
    let mut rng = Rng::new(42);
    for _ in 0..500 {
        let (a, b) = (rng.range(lo, hi), rng.range(lo, hi));
        let (start, end) = (a.min(b), a.max(b));
        let expected: Vec<_> = data
            .iter()
            .copied()
            .filter(|&(t, _)| start <= t && t <= end)
            .collect();
        assert_eq!(
            bits(&s.query(start, end)),
            bits(&expected),
            "[{start}, {end}]"
        );
    }
}

#[test]
fn out_of_order_and_duplicates_are_rejected_without_side_effects() {
    let mut s = Series::new();
    s.append(100, 1.0).unwrap();
    assert_eq!(s.append(100, 2.0), Err(AppendError::OutOfOrder));
    assert_eq!(s.append(99, 2.0), Err(AppendError::OutOfOrder));
    s.append(101, 3.0).unwrap();
    assert_eq!(
        bits(&s.query(i64::MIN, i64::MAX)),
        bits(&[(100, 1.0), (101, 3.0)])
    );
}

#[test]
fn ordering_is_enforced_across_a_chunk_boundary() {
    let data: Vec<(i64, f64)> = (0..CHUNK as i64).map(|i| (i, 0.5)).collect();
    let mut s = series_of(&data);
    let last = data.last().unwrap().0;
    // Head is full: the next append opens a new chunk, which must still know `last`.
    assert_eq!(s.append(last, 9.0), Err(AppendError::OutOfOrder));
    assert_eq!(s.append(last - 1, 9.0), Err(AppendError::OutOfOrder));
    s.append(last + 1, 9.0).unwrap();
    assert_eq!(s.append(last + 1, 9.0), Err(AppendError::OutOfOrder));

    let mut expected = data.clone();
    expected.push((last + 1, 9.0));
    assert_eq!(bits(&s.query(i64::MIN, i64::MAX)), bits(&expected));
}

#[test]
fn negative_timestamps_round_trip() {
    let data: Vec<(i64, f64)> = (0..300)
        .map(|i| (-5_000_000 + i * 15_000, i as f64 * 0.25))
        .collect();
    assert_eq!(
        bits(&series_of(&data).query(i64::MIN, i64::MAX)),
        bits(&data)
    );
}

#[test]
fn size_is_deterministic_and_grows_with_data() {
    let data = samples(1_000, 9);
    let a = series_of(&data).size_bytes();
    assert_eq!(a, series_of(&data).size_bytes());
    assert!(series_of(&data[..500]).size_bytes() < a);
    assert!(a < data.len() * 16, "no compression: {a} bytes");
}
