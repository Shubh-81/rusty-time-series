//! Data generators and the compression report (`cargo run --release`).
//!
//! Everything here is deterministic: the generators use a fixed-seed
//! xorshift PRNG, so every run produces the same data and the same numbers.

use crate::io::BitWriter;
use crate::series::Series;
use crate::timestamp_encoders::TimestampEncoder;
use crate::value_encoders::ValueEncoder;

/// Samples per chunk; must match the chunk's limit so the per-stream
/// measurements restart their encoders at the same points the chunks do.
const CHUNK_SAMPLES: usize = 120;

/// Start of all generated timestamps: a realistic millisecond epoch time.
pub const T0: i64 = 1_700_000_000_000;

/// Small deterministic PRNG (xorshift64). Not for cryptography.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// Uniform integer in `lo..=hi`.
    pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next_u64() % (hi - lo + 1) as u64) as i64
    }

    /// Uniform float in `[0, 1)`.
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

// ---------------------------------------------------------------- timestamps

/// Ideal scraper: exactly `step_ms` apart.
pub fn ts_perfect(n: usize, step_ms: i64) -> Vec<i64> {
    (0..n as i64).map(|k| T0 + step_ms * k).collect()
}

/// Real scraper: each timestamp off the grid by up to `±jitter_ms`.
pub fn ts_jitter(n: usize, step_ms: i64, jitter_ms: i64, seed: u64) -> Vec<i64> {
    let mut rng = Rng::new(seed);
    (0..n as i64)
        .map(|k| T0 + step_ms * k + rng.range(-jitter_ms, jitter_ms))
        .collect()
}

/// Missed scrapes: each scrape is skipped with probability `skip_pct`%.
pub fn ts_gaps(n: usize, step_ms: i64, skip_pct: i64, seed: u64) -> Vec<i64> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::with_capacity(n);
    let mut t = T0;
    while out.len() < n {
        if rng.range(0, 99) >= skip_pct {
            out.push(t);
        }
        t += step_ms;
    }
    out
}

// -------------------------------------------------------------------- values

/// Value generators, each modelling a common kind of metric.
#[derive(Clone, Copy, Debug)]
pub enum ValueShape {
    /// `up`, feature flags, config values.
    Constant,
    /// `http_requests_total`: integer floats growing by 0..=100 per scrape.
    Counter,
    /// The same counter, starting at 1e9 (a long-running process).
    LargeCounter,
    /// Queue depth, replica counts: random walk in steps of 0.5.
    GaugeHalfSteps,
    /// CPU %, latency ms: uniform in 30..40, rounded to 2 decimals.
    GaugeTwoDecimals,
    /// A recording rule like `rate(x[15s])`: counter delta / 15.
    Rate,
    /// Worst case: uniform random floats in [0, 1).
    Random,
}

impl ValueShape {
    pub const ALL: [ValueShape; 7] = [
        ValueShape::Constant,
        ValueShape::GaugeHalfSteps,
        ValueShape::LargeCounter,
        ValueShape::Counter,
        ValueShape::GaugeTwoDecimals,
        ValueShape::Random,
        ValueShape::Rate,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ValueShape::Constant => "constant 5.0",
            ValueShape::Counter => "counter (+0..100)",
            ValueShape::LargeCounter => "counter from 1e9",
            ValueShape::GaugeHalfSteps => "gauge, steps of 0.5",
            ValueShape::GaugeTwoDecimals => "gauge, 2 decimals",
            ValueShape::Rate => "rate (delta / 15)",
            ValueShape::Random => "random uniform",
        }
    }

    pub fn generate(self, n: usize, seed: u64) -> Vec<f64> {
        let mut rng = Rng::new(seed);
        match self {
            ValueShape::Constant => vec![5.0; n],
            ValueShape::Counter | ValueShape::LargeCounter => {
                let start = if matches!(self, ValueShape::LargeCounter) {
                    1e9
                } else {
                    0.0
                };
                let mut c = start;
                (0..n)
                    .map(|_| {
                        c += rng.range(0, 100) as f64;
                        c
                    })
                    .collect()
            }
            ValueShape::GaugeHalfSteps => {
                let mut g = 50.0;
                (0..n)
                    .map(|_| {
                        g += rng.range(-1, 1) as f64 * 0.5;
                        g
                    })
                    .collect()
            }
            ValueShape::GaugeTwoDecimals => (0..n)
                .map(|_| ((30.0 + rng.unit() * 10.0) * 100.0).round() / 100.0)
                .collect(),
            ValueShape::Rate => (0..n).map(|_| rng.range(0, 100) as f64 / 15.0).collect(),
            ValueShape::Random => (0..n).map(|_| rng.unit()).collect(),
        }
    }
}

// --------------------------------------------------------------- measurement

/// Bits written so far, from the writer's byte count and bit position.
fn bit_len(w: &BitWriter) -> usize {
    match (w.buf.len(), w.bit_pos) {
        (0, _) => 0,
        (n, 0) => n * 8,
        (n, p) => (n - 1) * 8 + p as usize,
    }
}

/// Timestamp bits alone, with the encoder restarted every chunk.
pub fn timestamp_bits(ts: &[i64]) -> usize {
    ts.chunks(CHUNK_SAMPLES)
        .map(|chunk| {
            let mut w = BitWriter::new();
            let mut e = TimestampEncoder::new();
            chunk.iter().for_each(|&t| e.encode(&mut w, t));
            bit_len(&w)
        })
        .sum()
}

/// Value bits alone, with the encoder restarted every chunk.
pub fn value_bits(vals: &[f64]) -> usize {
    vals.chunks(CHUNK_SAMPLES)
        .map(|chunk| {
            let mut w = BitWriter::new();
            let mut e = ValueEncoder::new();
            chunk.iter().for_each(|&v| e.encode(&mut w, v));
            bit_len(&w)
        })
        .sum()
}

/// Encodes up to one chunk of samples, interleaved exactly as a chunk stores
/// them, and returns the raw bytes. Used to produce valid input for the
/// robustness tests and fuzz seeds.
pub fn encode_chunk_bytes(ts: &[i64], vals: &[f64]) -> Vec<u8> {
    let mut w = BitWriter::new();
    let mut te = TimestampEncoder::new();
    let mut ve = ValueEncoder::new();
    for (&t, &v) in ts.iter().zip(vals).take(CHUNK_SAMPLES) {
        te.encode(&mut w, t);
        ve.encode(&mut w, v);
    }
    w.buf
}

/// One row of the report.
#[derive(Debug)]
pub struct Measurement {
    pub samples: usize,
    pub ts_bits: usize,
    pub value_bits: usize,
    pub total_bytes: usize,
}

impl Measurement {
    pub fn ts_bits_per_sample(&self) -> f64 {
        self.ts_bits as f64 / self.samples as f64
    }
    pub fn value_bits_per_sample(&self) -> f64 {
        self.value_bits as f64 / self.samples as f64
    }
    pub fn bytes_per_sample(&self) -> f64 {
        self.total_bytes as f64 / self.samples as f64
    }
    /// Compression ratio against 16 raw bytes per sample.
    pub fn ratio(&self) -> f64 {
        16.0 / self.bytes_per_sample()
    }
}

/// Stores the samples in a [`Series`], checks every sample decodes back
/// bit-for-bit, and measures the encoded size.
///
/// # Panics
/// If any sample fails to round-trip: the report doubles as a correctness check.
pub fn measure(ts: &[i64], vals: &[f64]) -> Measurement {
    assert_eq!(ts.len(), vals.len());
    let mut series = Series::new();
    for (&t, &v) in ts.iter().zip(vals) {
        series
            .append(t, v)
            .expect("generated timestamps are increasing");
    }

    let decoded = series.query(i64::MIN, i64::MAX);
    assert_eq!(decoded.len(), ts.len(), "sample count mismatch");
    for (i, ((t, v), (&et, &ev))) in decoded.iter().zip(ts.iter().zip(vals)).enumerate() {
        assert!(
            *t == et && v.to_bits() == ev.to_bits(),
            "sample {i} did not round-trip: got ({t}, {v}), expected ({et}, {ev})"
        );
    }

    Measurement {
        samples: ts.len(),
        ts_bits: timestamp_bits(ts),
        value_bits: value_bits(vals),
        total_bytes: series.size_bytes(),
    }
}

// -------------------------------------------------------------------- report

/// Prints the compression report: every value shape against perfect,
/// jittered and gappy timestamps, plus a jitter sweep.
pub fn print_report() {
    const N: usize = 1200; // 10 full chunks
    const STEP: i64 = 15_000;

    let timestamps: [(&str, Vec<i64>); 3] = [
        ("perfect 15s", ts_perfect(N, STEP)),
        ("±50ms jitter", ts_jitter(N, STEP, 50, 7)),
        ("5% missed", ts_gaps(N, STEP, 5, 11)),
    ];

    println!(
        "Compression report: {N} samples per row ({} chunks of {CHUNK_SAMPLES})",
        N / CHUNK_SAMPLES
    );
    println!("Raw size is 16 bytes/sample (8-byte timestamp + 8-byte value).\n");
    println!(
        "| {:<20} | {:<13} | {:>9} | {:>10} | {:>12} | {:>6} |",
        "values", "timestamps", "ts bits/s", "val bits/s", "bytes/sample", "ratio"
    );
    println!(
        "|{:-<22}|{:-<15}|{:->11}|{:->12}|{:->14}|{:->8}|",
        "", "", "", "", "", ""
    );
    for shape in ValueShape::ALL {
        let vals = shape.generate(N, 42);
        for (ts_name, ts) in &timestamps {
            let m = measure(ts, &vals);
            println!(
                "| {:<20} | {:<13} | {:>9.1} | {:>10.1} | {:>12.2} | {:>5.1}x |",
                shape.name(),
                ts_name,
                m.ts_bits_per_sample(),
                m.value_bits_per_sample(),
                m.bytes_per_sample(),
                m.ratio()
            );
        }
    }

    println!("\nJitter sweep (constant values, timestamp cost only):\n");
    println!("| {:>10} | {:>9} |", "jitter", "ts bits/s");
    println!("|{:->12}|{:->11}|", "", "");
    for jitter in [0, 1, 5, 50, 500, 5_000, 50_000] {
        let ts = ts_jitter(N, STEP, jitter, 3);
        println!(
            "| {:>8}ms | {:>9.1} |",
            format!("±{jitter}"),
            timestamp_bits(&ts) as f64 / N as f64
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_generated_dataset_round_trips() {
        let timestamps = [
            ts_perfect(300, 15_000),
            ts_jitter(300, 15_000, 50, 1),
            ts_gaps(300, 15_000, 10, 2),
        ];
        for shape in ValueShape::ALL {
            let vals = shape.generate(300, 9);
            for ts in &timestamps {
                measure(ts, &vals); // panics on any mismatch
            }
        }
    }

    #[test]
    fn stream_sizes_add_up_to_chunk_sizes() {
        // Interleaving doesn't change size: each chunk is ts bits + value bits,
        // rounded up to a whole byte.
        let ts = ts_jitter(240, 15_000, 50, 5);
        let vals = ValueShape::GaugeTwoDecimals.generate(240, 5);
        let m = measure(&ts, &vals);
        let per_chunk: usize = ts
            .chunks(CHUNK_SAMPLES)
            .zip(vals.chunks(CHUNK_SAMPLES))
            .map(|(t, v)| (timestamp_bits(t) + value_bits(v)).div_ceil(8))
            .sum();
        assert_eq!(m.total_bytes, per_chunk);
    }

    #[test]
    fn generators_are_deterministic() {
        assert_eq!(ts_jitter(50, 15_000, 50, 1), ts_jitter(50, 15_000, 50, 1));
        let a: Vec<u64> = ValueShape::Random
            .generate(50, 1)
            .iter()
            .map(|v| v.to_bits())
            .collect();
        let b: Vec<u64> = ValueShape::Random
            .generate(50, 1)
            .iter()
            .map(|v| v.to_bits())
            .collect();
        assert_eq!(a, b);
    }
}
