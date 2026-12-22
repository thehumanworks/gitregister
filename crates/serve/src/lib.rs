//! The HTTP/1.1 server over `std::net` and the viewer's assets. Parsing and routing live in
//! `register-core` and `register-render`.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
