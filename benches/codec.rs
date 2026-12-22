//! cargo bench
//!
//! Throughput of appends, full decodes and range queries on one day of
//! 15-second samples (5,760 samples = 48 chunks).

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use rusty_time_series::Series;
use rusty_time_series::analysis::{T0, ValueShape, ts_jitter};
use std::hint::black_box;

const DAY: usize = 5_760;
const STEP: i64 = 15_000;

fn day_of(shape: ValueShape) -> (Vec<i64>, Vec<f64>) {
    (ts_jitter(DAY, STEP, 50, 1), shape.generate(DAY, 1))
}

fn build(ts: &[i64], vals: &[f64]) -> Series {
    let mut s = Series::new();
    for (&t, &v) in ts.iter().zip(vals) {
        s.append(t, v).unwrap();
    }
    s
}

fn bench_append(c: &mut Criterion) {
    let mut g = c.benchmark_group("append_day");
    g.throughput(Throughput::Elements(DAY as u64));
    for shape in [
        ValueShape::Constant,
        ValueShape::Counter,
        ValueShape::GaugeTwoDecimals,
        ValueShape::Random,
    ] {
        let (ts, vals) = day_of(shape);
        g.bench_with_input(
            BenchmarkId::from_parameter(shape.name()),
            &(ts, vals),
            |b, (ts, vals)| b.iter(|| build(black_box(ts), black_box(vals))),
        );
    }
    g.finish();
}

fn bench_query(c: &mut Criterion) {
    let (ts, vals) = day_of(ValueShape::GaugeTwoDecimals);
    let series = build(&ts, &vals);
    let hour = 3_600_000;
    let last = *ts.last().unwrap();

    let mut g = c.benchmark_group("query");
    g.throughput(Throughput::Elements(DAY as u64));
    g.bench_function("full day (decode everything)", |b| {
        b.iter(|| series.query(black_box(i64::MIN), black_box(i64::MAX)))
    });
    g.throughput(Throughput::Elements(240));
    g.bench_function("one hour mid-day (skips most chunks)", |b| {
        let start = T0 + 12 * hour;
        b.iter(|| series.query(black_box(start), black_box(start + hour)))
    });
    g.throughput(Throughput::Elements(1));
    g.bench_function("last sample (worst case: decode whole head chunk)", |b| {
        b.iter(|| series.query(black_box(last), black_box(last)))
    });
    g.finish();
}

criterion_group!(benches, bench_append, bench_query);
criterion_main!(benches);
