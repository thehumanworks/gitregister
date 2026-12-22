//! The primitives that everything else rests on: hex, SHA-256, the canonical codec, ledger sets,
//! redaction spans, ref names and limits. They are pure and small, so that they can be formally verified later.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )
)]

pub mod canonical;
pub mod hex;
pub mod limits;
pub mod names;
pub mod redact;
pub mod sha256;
pub mod union;
