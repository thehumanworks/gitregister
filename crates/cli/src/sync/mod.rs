//! What the commands that share the register have in common (ARCHITECTURE section 5.5): the settings and the state files of
//! a remote, and the half of a synchronisation that receives.

pub mod receive;
pub mod settings;
pub mod state;
pub mod view;
