//! The requests and answers of the local viewer, as pure functions (ARCHITECTURE section 5.12).
//!
//! A server reads bytes, asks [`read_request`] until it has a request or a refusal, asks [`route`] what the request is
//! for, and begins its answer with [`response_head`]. A [`Refusal`] of either is an answer by itself. It needs to know
//! nothing else of HTTP.

mod answer;
mod query;
mod read;
mod route;

pub use answer::{ContentType, Methods, Status, refusing_answer, response_head};
pub use query::{List, View};
pub use read::{Limits, Parsed, Request, read_request};
pub use route::{
    COMMITS_A_PAGE, OPEN_THE_ADDRESS, PATHS, Path, Place, Refusal, Route, SessionName, route,
};
