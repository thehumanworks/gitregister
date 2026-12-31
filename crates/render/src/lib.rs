//! Text, Markdown, HTML and JSON output, and the Agent Trace export, as pure functions of values.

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

pub mod comment;
pub mod html;
pub mod man;
pub mod markdown;
mod session;
pub mod shown;
pub mod terminal;
mod visible;
mod words;

pub use session::{Kinds, Session};
