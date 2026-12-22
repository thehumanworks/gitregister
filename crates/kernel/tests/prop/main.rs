//! Kernel properties K3, K4 and K6 of ARCHITECTURE section 8.3 over random inputs.
//!
//! Each case has its own seed. A failure prints the seed and the smallest failing case.

mod names;
mod redact;
#[path = "../support/mod.rs"]
mod support;
mod union;

/// Cases per property.
const CASES: u64 = 10_000;
