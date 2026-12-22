# rusty-time-series

Gorilla-style time-series compression in Rust, built from scratch: delta-of-delta
timestamps, XOR-encoded floats, chunked storage and time-range queries. No
dependencies.

A monitoring sample is `(timestamp: i64, value: f64)`, 16 bytes raw. This
library stores typical metrics in **0.5–2.5 bytes per sample** (7–35× smaller),
using the scheme from Facebook's *Gorilla* paper (VLDB 2015) that Prometheus's
TSDB also builds on.

```rust
use rusty_time_series::Series;

let mut s = Series::new();
s.append(1_700_000_000_000, 0.75)?;
s.append(1_700_000_015_000, 0.75)?;
s.append(1_700_000_030_000, 0.80)?;

let samples = s.query(1_700_000_010_000, 1_700_000_030_000); // inclusive bounds
```

## Results

`cargo run --release` stores 1,200 samples (10 chunks) of each data shape,
checks that every sample decodes back bit for bit, and prints this table. All
data is generated from fixed seeds, so the numbers reproduce exactly.

| values | timestamps | ts bits/sample | value bits/sample | bytes/sample | ratio |
|---|---|---:|---:|---:|---:|
| constant 5.0 | perfect 15s | 2.1 | 1.5 | **0.46** | 34.9× |
| constant 5.0 | ±50ms jitter | 16.8 | 1.5 | 2.29 | 7.0× |
| gauge, steps of 0.5 | perfect 15s | 2.1 | 5.4 | 0.94 | 17.0× |
| gauge, steps of 0.5 | ±50ms jitter | 16.8 | 5.4 | 2.78 | 5.8× |
| counter from 1e9 | perfect 15s | 2.1 | 14.8 | 2.12 | 7.5× |
| counter (+0..100) | perfect 15s | 2.1 | 15.5 | 2.21 | 7.2× |
| gauge, 2 decimals | perfect 15s | 2.1 | 57.1 | 7.41 | 2.2× |
| random uniform | perfect 15s | 2.1 | 57.5 | 7.45 | 2.1× |
| rate (delta / 15) | perfect 15s | 2.1 | 64.6 | **8.34** | 1.9× |

(The full report also covers jittered and gappy timestamps for every shape.)

### What the numbers say

**1. Scrape jitter is the biggest cost for cheap series.** Perfectly regular
timestamps cost about 2 bits each. Even **±1ms** of jitter makes almost every
delta-of-delta non-zero, so timestamps jump to about 14 bits:

| jitter | timestamp bits/sample |
|---|---:|
| ±0ms | 2.1 |
| ±1ms | 14.1 |
| ±50ms | 16.8 |
| ±5s | 18.0 |
| ±50s | 22.0 |

For a constant series that makes storage 5× bigger.

**2. Decimal-looking values compress like random noise.** 37.42, or a rate like
4.0666…, can't be represented exactly in binary. Their mantissas use all 52
bits, so the XOR with the previous value has almost no trailing zeros. A
2-decimal gauge costs as much as random floats, and computed rates are the most
expensive series here.

**3. Integer-valued series are cheap.** Counters and half-step gauges have
mantissas ending in long runs of zeros, so only a few bits change per sample.

**4. "1.37 bytes/sample" describes a data mix, not a constant.** The Gorilla
paper's headline figure reflects production data dominated by constant and
integer-like series. A dashboard full of rates, ratios and latencies costs far
more per sample.

### Throughput

`cargo bench` (criterion), one day of 15-second samples (5,760 samples, 48 chunks):

| operation | time | throughput |
|---|---:|---:|
| append a day, constant values | 91 µs | 63 M samples/s |
| append a day, counter (+0..100) | 154 µs | 37 M samples/s |
| append a day, gauge with 2 decimals | 235 µs | 25 M samples/s |
| append a day, random floats | 240 µs | 24 M samples/s |
| query the full day (decode all 48 chunks) | 116 µs | 50 M samples/s |
| query one hour mid-day | 5.0 µs | 23× faster than the full day |
| query the last sample (decode one whole chunk) | 2.4 µs | |

The one-hour query decodes only the 2–3 chunks that overlap it and skips the rest, using each
chunk's `min_t`/`max_t`. Measured on an Apple M4 Pro (Dec 2026); expect different
absolute numbers on your machine.

## How it works

```
Series
 ├── sealed chunks      full (120 samples), immutable
 └── head chunk         being appended to
       └── one bit stream, timestamps and values interleaved:
           [t1][v1][t2][v2][t3][v3] …
```

### Timestamps: delta-of-delta

Scrapes arrive at near-fixed intervals, so the *change* in the gap between
samples is usually zero. Each timestamp stores `dod = (tₙ − tₙ₋₁) − (tₙ₋₁ − tₙ₋₂)`
with a prefix code:

| prefix | payload | range | typical cause |
|---|---|---|---|
| `0` | none | dod = 0 | regular scrape |
| `10` | 14 bits | ±8.2s | jitter |
| `110` | 17 bits | ±65s | a missed scrape |
| `1110` | 20 bits | ±8.7min | a short outage |
| `1111` | 64 bits | any i64 | everything else |

The prefixes are prefix-free, so no separators are needed. Payloads are signed
two's complement: an n-bit field holds −2ⁿ⁻¹ … 2ⁿ⁻¹−1, and the decoder
sign-extends it.

### Values: XOR

Each value is XORed with the previous one. Similar floats share their sign,
exponent and leading mantissa bits, so the XOR is mostly zeros with a short run
of "meaningful" bits in the middle:

| control | meaning | cost |
|---|---|---|
| `0` | same value as before | 1 bit |
| `10` + bits | the changed bits fit inside the previous window | 2 + window width |
| `11` + 5b leading + 6b length + bits | new window | 13 + meaningful bits |

Reusing the previous window skips the 11-bit header. That's what makes
oscillating gauges cheap. Leading zeros are capped at 31 (5 bits), and a length
of 64 is written as 0, since a zero XOR always takes the `0` path.

### Chunks and queries

- **120 samples per chunk.** Decoding is sequential: to read sample *k* you
  decode samples 1 to *k−1*, because codes are variable-length and each sample
  depends on the previous one. Small chunks bound that cost.
- **Each chunk stores its sample count.** The last byte is padded with zeros,
  and zero bits decode as valid data ("dod 0, value unchanged"). Without the
  count, every chunk would end with phantom samples.
- **Out-of-order samples are rejected.** Delta encoding can only append at the
  end, so inserting in the middle would mean re-encoding the chunk. The check
  also applies across chunk boundaries.
- **Range queries** skip chunks whose `[min_t, max_t]` doesn't overlap the
  range, and stop early once timestamps pass the end.

## What went wrong along the way

Bugs found while building this, and what they taught:

- **A mask that silently wrote zeros in release builds.** Writing a full byte
  computed `(1u8 << 8) - 1`. Debug builds panic on the overflow; release builds
  wrap the shift amount, so the mask became 0 and the writer stored zeros
  instead of data. Fixed by computing the mask in a wider type.
- **Unsigned thinking in signed buckets.** The first range check let any dod up
  to ±(2¹⁴−1) into the 14-bit tier, but 14 bits of two's complement only hold
  ±2¹³. A dod of 10,000 came back as −6,384.
- **"Read zero bits" treated as end of stream.** `read_bits(0)` returned
  `None`, which made the most common timestamp, dod = 0, undecodable.
- **A 64-bit payload eaten by its own prefix.** The decoder counted 1s until it
  saw a 0. With the `1111` prefix, a payload starting with 1 kept the count
  going. Capping the prefix at four 1s fixed it.
- **Ordering lost at chunk boundaries.** A freshly started chunk accepted any
  timestamp, including ones older than the chunk just sealed. The first fix
  then stored the wrong `min_t`; a test on the second chunk's metadata caught it.

## Testing

- **Unit tests** with exact expected bits and bytes for each encoder, including
  every tier boundary and XOR edge case.
- **Round-trip checks on generated data:** every row of the report is verified
  bit for bit, including NaN, ±∞, −0.0, subnormals and random bit patterns.
- **Series tests** (`tests/series.rs`): through the public API only. Chunk
  boundaries (119/120/121 samples), inclusive bounds across chunk edges, a
  query for every single timestamp, and 500 random ranges checked against a
  linear scan.
- **Robustness tests** (`tests/robustness.rs`): truncate a valid chunk at every
  length, flip every bit, decode thousands of random buffers. Decoding must
  never panic.
- **Fuzzing** (`fuzz/`, needs nightly):
  ```sh
  cargo install cargo-fuzz
  cargo +nightly fuzz run decode       # arbitrary bytes must not crash the decoder
  cargo +nightly fuzz run round_trip   # any accepted samples must decode back exactly
  ```

## Running

```sh
cargo test                 # all tests
cargo run --release        # compression report
cargo bench                # throughput benchmarks
cargo doc --open           # API docs
```

## CI and releases

- **CI** (`.github/workflows/ci.yml`) runs fmt, clippy, tests in debug and
  release, a bench build, a docs build and a 60s fuzz run on every push and PR.
  Run it again by hand from the Actions tab, or comment `+testpr` on a PR
  (collaborators only).
- **Releases** are automated with [release-plz](https://release-plz.dev). Each
  push to `main` updates a release PR with the next version and a
  `CHANGELOG.md` entry. Merging it tags the version, creates a GitHub Release
  and publishes to crates.io. The bump comes from
  [conventional commits](https://www.conventionalcommits.org): while the
  version is 0.x, `feat!:` or a breaking API change bumps the minor version
  and anything else bumps the patch.

## Limitations

- In memory only: no persistence, write-ahead log or memory mapping yet.
- One series at a time; no labels or index.
- No out-of-order ingestion.
- Not thread-safe for concurrent appends and queries.
- The second sample of each chunk costs 68 bits instead of 20: `prev_delta`
  isn't reset after the first sample.

## Who wrote what

This is a learning project, so the split between my own work and AI help was
deliberate. I used [Claude Code](https://claude.com/claude-code) (Anthropic)
as a reviewer for the core and as a pair programmer for the tooling around it.

**Written by me:**

- The compression engine: bit I/O (`src/io.rs`), delta-of-delta timestamps
  (`src/timestamp_encoders.rs`), XOR values (`src/value_encoders.rs`), chunks
  (`src/chunk.rs`) and the series with range queries (`src/series.rs`).
- The unit tests for those modules (the `#[cfg(test)]` block in each file).
- The design decisions: tier sizes, chunk size, how ordering is enforced
  across chunks.
- The fixes for every bug listed in *What went wrong along the way*, and for
  the decoder overflows the robustness tests found.

**Written with Claude:**

- **Review of the core.** Claude pointed out bugs and explained them, and
  suggested fixes in prose or short snippets. I wrote the actual changes.
- **Tooling, written by Claude and reviewed by me:**
  - the data generators and compression report (`src/analysis.rs`)
  - the benchmarks (`benches/`)
  - the robustness tests, the Series tests and the fuzz targets
    (`tests/`, `src/fuzzing.rs`, `fuzz/`)
  - CI (`ci.yml`)
  - the first draft of this README

## References

- T. Pelkonen et al., *Gorilla: A Fast, Scalable, In-Memory Time Series
  Database*, VLDB 2015. Section 4.1 describes the encoding.
- Fabian Reinartz, *Writing a Time Series Database from Scratch*: the design of
  Prometheus 2.0's storage.
- Ganesh Vernekar, *Prometheus TSDB* blog series (head block, chunks, WAL,
  compaction).
- Prometheus source: `tsdb/chunkenc/xor.go`.
