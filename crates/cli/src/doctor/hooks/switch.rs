//! A hook of ours that is whole in the configuration of the repository, and that another file of the user switches off.

use register_core::install::git::Hook;
use register_host::Host;

use crate::shell;
use crate::sync::settings::last_with_place;

/// A key in another file than the configuration of the repository, which keeps Git from running a hook of ours.
pub struct Switch {
    pub key: String,
    pub file: String,
}

impl Switch {
    /// The last value of the key counts, wherever it is.
    pub fn look(host: &mut impl Host, hook: Hook) -> Option<Switch> {
        let key = format!("{}.enabled", hook.section());
        let last = last_with_place(host, &["--type=bool", "--show-origin", "-z", &key]);
        let (value, place) = last.ok()??;
        let file = place.strip_prefix("file:")?.to_string();
        (value == "false").then_some(Switch { key, file })
    }

    /// The command that takes it away. `init` changes only the configuration of the repository.
    pub fn away(&self) -> String {
        let file = shell::quoted(self.file.as_bytes());
        format!("git config --file {file} --unset-all {}", self.key)
    }
}
