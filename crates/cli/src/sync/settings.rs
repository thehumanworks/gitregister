//! What the configuration says about sharing: `register.<remote>.share`, `.fetch` and `.commits`. Of `.auto` only that it is
//! there is read.

use std::collections::BTreeMap;

use register_core::event::RemoteName;
use register_core::sync::{Level, UnknownLevel};
use register_host::{Host, HostError, Repo};

use crate::advice;
use crate::config::is_true;

/// The one read. Of a remote itself only the names of its keys are used, because a URL can hold a password.
const READ: [&str; 4] = [
    "config",
    "--get-regexp",
    "-z",
    r"^(register\..*\.(share|fetch|commits|auto)|remote\..*)$",
];

/// The settings of the remotes that have any.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Settings(BTreeMap<String, OfRemote>);

/// What the configuration says about one remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfRemote {
    /// Whether Git has a remote of this name.
    pub is_remote: bool,
    /// Whether it has a setting of gitregister.
    pub is_ours: bool,
    /// What is shared, which is nothing when the configuration does not say.
    pub level: Result<Level, UnknownLevel>,
    pub fetch: bool,
    /// The remote whose commits count as published, when one is set. The error is that the value is no name of a remote.
    pub commits: Result<Option<RemoteName>, NoRemoteName>,
}

/// The value of `register.<remote>.commits` is no name of a remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoRemoteName;

impl Default for OfRemote {
    fn default() -> OfRemote {
        OfRemote {
            is_remote: false,
            is_ours: false,
            level: Ok(Level::None),
            fetch: false,
            commits: Ok(None),
        }
    }
}

impl Settings {
    /// Reads them from the configuration of the repository.
    pub fn read(host: &mut impl Host) -> Result<Settings, HostError> {
        let output = host.git(Repo::Code, &READ, b"")?;
        match output.status {
            // 1 is for no such key at all.
            0 | 1 => Ok(Settings::from_entries(&output.stdout)),
            status => Err(HostError::GitFailed {
                operation: "config",
                status,
            }),
        }
    }

    /// Reads what `git config -z` prints. Of a key with several values the last one counts, as Git has it.
    fn from_entries(printed: &[u8]) -> Settings {
        let mut all: BTreeMap<String, OfRemote> = BTreeMap::new();
        for entry in printed.split(|byte| *byte == 0) {
            let mut parts = entry.splitn(2, |byte| *byte == b'\n');
            let key = parts.next().unwrap_or_default();
            let value = parts.next();
            let Ok(key) = std::str::from_utf8(key) else {
                continue;
            };
            let Some((section, rest)) = key.split_once('.') else {
                continue;
            };
            // The name of a remote can have dots in it.
            let Some((remote, name)) = rest.rsplit_once('.') else {
                continue;
            };
            let remote = all.entry(remote.to_string()).or_default();
            if section == "remote" {
                remote.is_remote = true;
                continue;
            }
            remote.is_ours = true;
            let text = value.and_then(|value| std::str::from_utf8(value).ok());
            match name {
                "share" => remote.level = text.ok_or(UnknownLevel).and_then(Level::parse),
                "fetch" => remote.fetch = value.is_none_or(is_true),
                "commits" => {
                    let name = text.and_then(RemoteName::new);
                    remote.commits = name.map(Some).ok_or(NoRemoteName);
                }
                _ => {}
            }
        }
        Settings(all)
    }

    /// What is set for a remote.
    pub fn of(&self, remote: &RemoteName) -> OfRemote {
        self.0.get(remote.as_str()).cloned().unwrap_or_default()
    }

    /// The remotes to fetch from, in the order of their names.
    pub fn fetched(&self) -> Vec<RemoteName> {
        let fetched = self.0.iter().filter(|(_, remote)| remote.fetch);
        fetched
            .filter_map(|(name, _)| RemoteName::new(name))
            .collect()
    }
}

/// The names of the three settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Share,
    Fetch,
    Commits,
}

impl Key {
    /// The whole key for a remote.
    pub fn of(self, remote: &RemoteName) -> String {
        let name = match self {
            Key::Share => "share",
            Key::Fetch => "fetch",
            Key::Commits => "commits",
        };
        format!("register.{}.{name}", remote.as_str())
    }
}

/// Whether the file of the repository itself says that nothing is shared with a remote, and nothing else.
pub fn is_none_here(host: &mut impl Host, remote: &RemoteName) -> Result<bool, HostError> {
    let key = Key::Share.of(remote);
    let read = ["config", "--get-all", "--local", "-z", &key];
    let output = host.git(Repo::Code, &read, b"")?;
    let printed = String::from_utf8_lossy(&output.stdout);
    let mut values = printed.split_terminator('\0').peekable();
    Ok(values.peek().is_some() && values.all(|value| Level::parse(value) == Ok(Level::None)))
}

/// What the configuration gives for the level of a remote when that shares something, and the file that Git has it from.
pub fn shared_by(
    host: &mut impl Host,
    remote: &RemoteName,
) -> Result<Option<(Level, String)>, HostError> {
    let key = Key::Share.of(remote);
    let read = ["config", "--get-all", "--show-origin", "-z", &key];
    let output = host.git(Repo::Code, &read, b"")?;
    // 1 is for no such key.
    if !matches!(output.status, 0 | 1) {
        return Err(HostError::GitFailed {
            operation: "config",
            status: output.status,
        });
    }
    let printed = String::from_utf8_lossy(&output.stdout);
    // A place and a value for each, and the last one counts.
    let mut parts = printed.split_terminator('\0').rev();
    let (Some(value), Some(place)) = (parts.next(), parts.next()) else {
        return Ok(None);
    };
    let level = Level::parse(value).ok();
    let level = level.filter(|level| *level != Level::None);
    let file = place.strip_prefix("file:").unwrap_or(place);
    Ok(level.map(|level| (level, file.to_string())))
}

/// Sets a key in the configuration of this repository. The error says what to do.
pub fn set(
    host: &mut impl Host,
    remote: &RemoteName,
    key: Key,
    value: &str,
    program: &str,
) -> Result<(), String> {
    let key = key.of(remote);
    let output = host
        .git(Repo::Code, &["config", "--local", &key, value], b"")
        .map_err(|error| advice::of_host(&error, program))?;
    if output.status == 0 {
        return Ok(());
    }
    Err(format!(
        "'git config' ended with status {} and did not set {key}. Look with 'git config --show-origin --get-all {key}' whether it has several values, and whether the configuration of this repository can be written, then run the command again.",
        output.status
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> RemoteName {
        RemoteName::new(text).unwrap()
    }

    // REQ-SYNC-002, REQ-SYNC-007
    #[test]
    fn the_settings_of_each_remote_are_kept_apart() {
        let printed = [
            "remote.origin.url\nhttps://ada:hunter2@example.com/x",
            "register.origin.share\nall",
            "register.origin.share\nledger",
            "register.origin.fetch\nyes",
            "register.a.b.fetch",
            "register.a.b.commits\norigin",
            "register.off.fetch\nfalse",
            "register.bad.share\nmost",
            "register.bad.commits\na b",
            "register.a/b.fetch\ntrue",
            "register.share\nall",
            "",
        ]
        .join("\0");
        let settings = Settings::from_entries(printed.as_bytes());
        assert!(!format!("{settings:?}").contains("hunter2"));
        let origin = settings.of(&name("origin"));
        assert!(origin.is_remote && origin.is_ours && origin.fetch);
        assert_eq!(origin.level, Ok(Level::Ledger));
        assert_eq!(origin.commits, Ok(None));
        let dotted = settings.of(&name("a.b"));
        assert!(!dotted.is_remote && dotted.fetch);
        assert_eq!(dotted.commits, Ok(Some(name("origin"))));
        let bad = settings.of(&name("bad"));
        assert_eq!(bad.level, Err(UnknownLevel));
        assert_eq!(bad.commits, Err(NoRemoteName));
        assert_eq!(settings.of(&name("none")), OfRemote::default());
        // `a/b` is no name that gitregister can keep a state for.
        assert_eq!(settings.fetched(), [name("a.b"), name("origin")]);
    }
}
