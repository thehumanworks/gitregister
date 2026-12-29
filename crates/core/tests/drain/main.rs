//! The decisions of the drain (ARCHITECTURE sections 5.1 to 5.3).

mod bound;
mod chains;
mod commits;
mod due;
mod ends;
mod events;
mod facts;
mod failures;
mod format;
mod held_up;
mod named;
mod news;
mod overlooked;
mod properties;
mod queue;
mod reflog;
mod rewrites;
mod round;
mod scans;
mod scenarios;
mod scope;
mod sessions;
mod since;
#[path = "../support/mod.rs"]
mod support;
mod tried;
mod turns;
mod unreached;
mod vectors;
mod world;
