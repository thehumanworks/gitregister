//! The fixed limits on untrusted input, and the addition that checks a size against one.

/// The most bytes a canonical value may take.
pub const MAX_CANONICAL_BYTES: usize = 65_536;

/// The most levels a canonical value may have. A value that contains nothing has one.
pub const MAX_CANONICAL_DEPTH: usize = 8;

/// The largest integer in a canonical value, 2^53 - 1. JSON readers that use floats keep it exact.
pub const MAX_INT: u64 = 9_007_199_254_740_991;

/// The latest time that a record may state, in seconds since 1970-01-01 UTC.
pub const MAX_TIME: u64 = 99_999_999_999;

/// `a + b` when that does not overflow and is at most `limit`.
pub fn bounded_add(a: usize, b: usize, limit: usize) -> Option<usize> {
    a.checked_add(b).filter(|&sum| sum <= limit)
}
