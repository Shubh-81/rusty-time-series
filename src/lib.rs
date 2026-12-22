//! Gorilla-style compression for time-series samples.
//!
//! A sample is `(timestamp: i64, value: f64)` — 16 bytes raw. Timestamps are
//! stored as delta-of-delta with a prefix code; values are XORed with the
//! previous value and only the meaningful bits are kept (Pelkonen et al.,
//! *Gorilla*, VLDB 2015). Samples live in fixed-size chunks; a [`Series`] is a
//! list of sealed chunks plus one head chunk that is being appended to.
//!
//! ```
//! use rusty_time_series::Series;
//!
//! let mut s = Series::new();
//! s.append(1_000, 1.5).unwrap();
//! s.append(16_000, 1.5).unwrap();
//! s.append(31_000, 2.0).unwrap();
//!
//! assert_eq!(s.query(10_000, 40_000), vec![(16_000, 1.5), (31_000, 2.0)]);
//! ```

mod chunk;
mod io;
mod series;
mod timestamp_encoders;
mod value_encoders;

pub mod analysis;
#[doc(hidden)]
pub mod fuzzing;

pub use chunk::AppendError;
pub use series::Series;
