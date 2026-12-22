//! The shell: processes, the filesystem, the environment and the clock, with `git` plumbing and forge
//! helpers. It is the only crate that runs `git`.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
