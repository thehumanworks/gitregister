//! Transcript readers for the supported agents (Claude Code, Codex and others) and the AgentSession v1
//! writer. They turn a transcript's bytes into the model of `register-core`.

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
