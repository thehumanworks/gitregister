//! What the property tests need: a small seeded generator, and a check that shrinks a failing case.

use std::fmt::Debug;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// A xorshift64* generator. The same seed always gives the same case.
pub struct Rng(u64);

impl Rng {
    /// A generator for one case. Neighbouring seeds give unrelated sequences.
    pub fn new(seed: u64) -> Self {
        // Xorshift needs a state other than zero.
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        for _ in 0..4 {
            rng.next();
        }
        rng
    }

    /// The next 64 random bits.
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// A number below `bound`, which is not zero.
    pub fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() >> 33).unwrap() % bound
    }

    /// One of `choices`.
    pub fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[self.below(choices.len())]
    }

    /// One random byte.
    pub fn byte(&mut self) -> u8 {
        self.next().to_be_bytes()[0]
    }
}

/// Fails with the seed and the smallest failing case when `holds` is false for `case` or panics.
///
/// `smaller` lists simpler variants of a case; the search follows them for as long as they still fail.
pub fn check<T: Debug>(
    seed: u64,
    case: T,
    smaller: impl Fn(&T) -> Vec<T>,
    holds: impl Fn(&T) -> bool,
) {
    let fails = |case: &T| !catch_unwind(AssertUnwindSafe(|| holds(case))).unwrap_or(false);
    if !fails(&case) {
        return;
    }
    let mut smallest = case;
    while let Some(next) = smaller(&smallest).into_iter().find(|case| fails(case)) {
        smallest = next;
    }
    panic!("the property fails with seed {seed}; smallest failing case: {smallest:?}");
}

/// `bytes` without one half, one quarter, and so on down to one byte.
pub fn smaller_bytes(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut variants = Vec::new();
    let mut size = bytes.len().div_ceil(2);
    while size > 0 {
        for start in (0..bytes.len()).step_by(size) {
            let end = bytes.len().min(start + size);
            variants.push([&bytes[..start], &bytes[end..]].concat());
        }
        size /= 2;
    }
    variants
}
