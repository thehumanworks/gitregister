//! Kani proof harnesses for the kernel (ARCHITECTURE §8.3). Nothing here is part of
//! the product: the harnesses call the kernel's public API and check its properties
//! for every input up to the stated bound.
//!
//! Rules for this crate:
//! - every harness is listed in `verification/harnesses.txt` with its property;
//! - a bound is a `#[kani::unwind(N)]` attribute or a `const NAME: usize = N;`, and it
//!   never goes down (`scripts/qa/perimeter.sh` compares with the last commit);
//! - the comment above a harness states its bound and why that bound means something;
//! - `#[kani::stub]` replaces only public functions of std, never the product's, each by a
//!   stand-in that a harness of its own proves equal wherever the stand-in is used.
#![forbid(unsafe_code)]

#[cfg(kani)]
mod k1_hex;
#[cfg(kani)]
mod k5_sha256;
#[cfg(kani)]
mod k7_limits;
