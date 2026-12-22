//! Decoding arbitrary bytes as a chunk must never panic.
//!
//! cargo +nightly fuzz run decode
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = rusty_time_series::fuzzing::decode_chunk_bytes(data, 120);
});
