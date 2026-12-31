//! Remote problems have a line only where somebody has something to do.
//! No signing, key lookup, transport or listing of URLs.

use register_core::sync::consent::Standing;
use register_core::sync::sign::{Key, Required};
use register_host::{Host, HostError, Layout};

use super::super::checks::{Check, fail, unreadable, warn};
use super::super::hooks::Hooks;
use crate::config::entries;
use crate::sync::diagnosis::{self, Remote};
use crate::sync::purging::{self, Notes};
use crate::sync::settings::Settings;

#[derive(Default)]
pub(super) struct Remotes {
    auto: bool,
    no_key: bool,
    rows: Vec<Remote>,
    purging: Notes,
    trouble: Option<HostError>,
}

impl Remotes {
    pub fn look(host: &mut impl Host, layout: &Layout) -> Remotes {
        let mut result = Remotes::default();
        result.trouble = result.read(host, layout).err();
        result
    }

    fn read(&mut self, host: &mut impl Host, layout: &Layout) -> Result<(), HostError> {
        let settings = Settings::read(host)?;
        self.auto = settings.any_auto();
        if settings.signing.required == Required::Yes && settings.signing.key == Key::default() {
            // With SSH, Git can ask for a default. Never run that command here.
            let keys = r"^gpg\.(format|ssh\.defaultkeycommand)$";
            let printed = entries(host, keys).unwrap_or_default();
            let get = |name: &[u8]| {
                printed
                    .split(|byte| *byte == 0)
                    .rev()
                    .find_map(|one| one.strip_prefix(name))
            };
            let ssh = get(b"gpg.format\n") == Some(b"ssh".as_slice());
            self.no_key = !ssh || get(b"gpg.ssh.defaultkeycommand\n").is_none_or(<[u8]>::is_empty);
        }
        self.purging = purging::all(host, layout)?;
        self.rows = diagnosis::read(host, layout, &settings, &self.purging)?;
        Ok(())
    }

    pub fn checks(&self, hooks: &Hooks, program: &str) -> Vec<Check> {
        let mut checks = Vec::new();
        let mut add = |name, outcome| checks.push(Check { name, outcome });
        if let Some(error) = &self.trouble {
            add("remotes", unreadable(error));
        }
        if self.auto && !hooks.has_pre_push() {
            add(
                "automatic sync",
                warn(
                    "automatic sync is enabled but no gitregister pre-push hook is in effect",
                    format!(
                        "run '{program} init', or '{program} init --hooks files --shared-hooks' to use the directory set by core.hooksPath"
                    ),
                ),
            );
        }
        if self.no_key {
            add(
                "signing key",
                warn(
                    "signing is required and Git has no configured key to use",
                    "set one with 'git config user.signingkey <key>'",
                ),
            );
        }
        for path in &self.purging.unreadable {
            add(
                "purging",
                fail(
                    format!("a deletion in {path:?} cannot be read"),
                    format!(
                        "update gitregister, or run '{program} purge <session>' again if the file is damaged"
                    ),
                ),
            );
        }
        for row in &self.rows {
            let name = row.name.as_str();
            if let Some(why) = &row.unfit {
                add(
                    "remote",
                    fail(
                        format!("cannot push to {name}. {why}"),
                        format!(
                            "check 'git config --get-regexp ^remote\\.{name}\\.' and correct the remote settings before running '{program} share {name}'"
                        ),
                    ),
                );
            }
            if let Standing::Changed(changed) = row.standing {
                let found = match row.no_consent {
                    true => {
                        format!("sharing is configured for {name} without consent in this clone")
                    }
                    false => format!(
                        "{name} changed since you agreed to share ({})",
                        changed.names().join(", ").replace("urls", "URLs")
                    ),
                };
                add(
                    "sharing",
                    warn(
                        found,
                        format!("check the destination and level with '{program} share {name}'"),
                    ),
                );
            }
            for file in &row.unreadable {
                let action = match *file {
                    "trusted" => {
                        format!("after checking its history, run '{program} sync --accept {name}'")
                    }
                    "error" => format!("run '{program} sync {name}' to try again"),
                    _ => format!(
                        "check state/remotes/{name} for a link or a name that differs only in case"
                    ),
                };
                add(
                    "remote state",
                    fail(
                        format!("cannot read {file} for {name}"),
                        format!("check the permissions and update gitregister, or {action}"),
                    ),
                );
            }
        }
        checks
    }
}
