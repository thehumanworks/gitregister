//! HTTP for the local viewer and MCP, as pure functions (ARCHITECTURE sections 5.12 and 5.13).
//!
//! Both servers read with [`read_request`] and answer with [`response_head`]. Their admission policies
//! are separate: [`route`] for the viewer, [`Request::admit_mcp`] for MCP.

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
