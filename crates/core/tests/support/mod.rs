//! Deterministic random input for the property tests of this crate.

use std::fmt::Debug;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// A seeded xorshift generator.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        // The state must not be zero; the multiplication spreads neighbouring seeds.
        Rng(seed.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A number below `bound`, which must not be zero.
    pub fn below(&mut self, bound: usize) -> usize {
        ((self.next() >> 16) % bound as u64) as usize
    }

    pub fn pick<'a, T>(&mut self, choices: &'a [T]) -> &'a T {
        &choices[self.below(choices.len())]
    }
}

/// Checks `holds` for `cases` inputs that `generate` makes from a generator and a size of up to `max_size`.
///
/// A failing input is made smaller by halving the size, and reported with the seed that produces it. A panic
/// inside `holds` counts as a failure.
pub fn check<T: Debug>(
    cases: u64,
    max_size: usize,
    generate: impl Fn(&mut Rng, usize) -> T,
    holds: impl Fn(&T) -> bool,
) {
    let fails = |input: &T| !catch_unwind(AssertUnwindSafe(|| holds(input))).is_ok_and(|held| held);
    for seed in 0..cases {
        let mut size = 1 + seed as usize % max_size;
        let mut input = generate(&mut Rng::new(seed), size);
        if !fails(&input) {
            continue;
        }
        let mut half = size / 2;
        while half > 0 {
            let candidate = generate(&mut Rng::new(seed), half);
            if fails(&candidate) {
                (size, input) = (half, candidate);
            }
            half /= 2;
        }
        panic!("the property fails for seed {seed}, size {size}: {input:?}");
    }
}
