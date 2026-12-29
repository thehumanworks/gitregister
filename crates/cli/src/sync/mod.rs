//! What the commands that share the register have in common (ARCHITECTURE section 5.5): the settings and the state files of
//! a remote, and the two halves of a synchronisation.

pub(crate) mod auto;
pub mod command;
pub mod copies;
pub mod cut_short;
pub mod diagnosis;
pub mod gate;
mod late;
pub mod leaving;
pub mod left;
mod letters;
mod markers;
pub(crate) mod merges;
mod publish;
pub mod published;
pub mod purging;
mod pushed;
pub mod receive;
pub mod received;
pub mod removal;
mod report;
mod restore;
pub mod scrubbing;
mod sent;
mod sessions;
pub mod settings;
mod signed;
pub mod state;
mod stop;
pub mod synced;
mod taken;
mod there;
mod tracking;
mod trees;
mod unfinished;
mod valid;
pub mod view;
