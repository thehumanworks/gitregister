//! What the commands that share the register have in common (ARCHITECTURE section 5.5): the settings and the state files of
//! a remote, and the two halves of a synchronisation.

pub mod command;
pub mod gate;
mod letters;
mod publish;
pub mod published;
mod pushed;
pub mod receive;
pub mod received;
mod report;
mod restore;
mod sent;
mod sessions;
pub mod settings;
mod signed;
pub mod state;
mod stop;
mod synced;
mod there;
mod trees;
pub mod view;
