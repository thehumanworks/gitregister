//! The pure logic of gitregister: the model, JSON reader, SHA-256, secret detection and redaction, ledger tree,
//! linking rules, lineage, policies and planning. It turns values into plans and never touches the outside world.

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

pub mod agent_trace;
pub mod blame;
pub mod capture;
pub mod check;
pub mod detect;
pub mod drain;
pub mod event;
pub mod forge;
pub mod hashed;
pub mod http;
pub mod ids;
pub mod install;
pub mod json;
pub mod ledger;
pub mod link;
pub mod marker;
pub mod mcp;
pub mod message;
pub mod patch;
pub mod plan;
pub mod query;
pub mod record;
pub mod redaction;
pub mod resolve;
pub mod scan;
pub mod session_tree;
pub mod stats;
pub mod sync;
pub mod tally;
pub mod trailer;
pub mod verify;
pub mod written;
