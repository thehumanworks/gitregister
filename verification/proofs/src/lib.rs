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
//!   stand-in that a harness compares with the original, up to the bound that this harness
//!   states. A stand-in fails the harness that uses it for inputs that it is not made for.
//!   Three kinds are not compared, and each says why where it stands: the two of `k6_names` and the
//!   three of `k6_temp_refs` that give any answer, or one that the harness chose, whatever the text
//!   or the number is; `text_made_before`, which hands back the text that the bytes were taken
//!   from; and the two that leave out the `Drop` of a value.
#![forbid(unsafe_code)]
// What the stand-ins need of std. Only Kani builds with these, and with its own toolchain.
#![cfg_attr(
    kani,
    feature(
        allocator_ext,
        ascii_char,
        ascii_char_variants,
        pattern,
        slice_internals,
        vec_push_within_capacity
    )
)]
// allow: std's search for a byte, which a harness of K6 compares with its stand-in, is internal
#![cfg_attr(kani, allow(internal_features))]
// allow: a stand-in that only `kani::stub` lines name is one that the compiler takes for unused
#![cfg_attr(kani, allow(dead_code, unused_imports))]

#[cfg(kani)]
mod k1_hex;
#[cfg(kani)]
mod k2_canonical;
#[cfg(kani)]
mod k3_union;
#[cfg(kani)]
mod k4_replace;
#[cfg(kani)]
mod k5_sha256;
#[cfg(kani)]
mod k6_names;
#[cfg(kani)]
mod k6_temp_refs;
#[cfg(kani)]
mod k7_limits;
#[cfg(kani)]
mod stand_ins;
