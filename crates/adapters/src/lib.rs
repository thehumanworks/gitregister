//! Transcript readers for the supported agents and the AgentSession v1 writer.
//!
//! A reader turns the bytes of a transcript into entries, one at a time: what a person sees of the session.
//! `facts` sums them up for capture and for the link decision, and `write_view` writes them as the record that
//! viewers read. Nothing here redacts: what comes out is only as clean as the bytes that went in.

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

mod antigravity;
mod bound;
mod candidate;
mod claude;
mod codex;
mod entry;
mod error;
mod facts;
mod file_url;
mod format;
mod generic;
mod home;
mod known;
mod line;
mod moment;
mod pi;
mod places;
mod sub_sessions;
mod typed;
mod view;

pub use antigravity::{client_of_path, full_beside, session_of_path};
pub use bound::{NoBound, bound};
pub use candidate::{Candidate, Name};
pub use claude::claude_transcripts;
pub use codex::{CodexPart, CodexPartsError, codex_join, codex_order, codex_transcripts};
pub use entry::{Entry, Kind, Status, Tool};
pub use error::AdapterError;
pub use facts::{Bounded, Call, Edit, Facts, Times, facts, facts_known};
pub use format::{
    Entries, Format, Header, Limits, detect, entries, entries_known, is_compressed, session_known,
    tried_files,
};
pub use home::{own_directories, own_directory, pi_path, pi_session_directory, transcript_folders};
pub use known::Known;
pub use moment::Moment;
pub use pi::{pi_fork, pi_resolve};
pub use places::places;
pub use sub_sessions::{sub_session, sub_sessions};
pub use view::{Links, active_millis, write_filtered_view, write_summary, write_view};
