//! The link decision (ARCHITECTURE section 5.2). Each table of a rule is run as a hook and as a scan (`case::Case`).

mod case;
mod env;
mod files;
mod place;
mod properties;
mod result;
#[path = "../support/mod.rs"]
mod support;
mod tool_commit;
mod words;
