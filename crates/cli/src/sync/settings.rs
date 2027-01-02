//! What the configuration says about sharing: `register.<remote>.share`, `.fetch`, `.commits` and
//! `.auto`. What it says about signing comes with it, and whether it names a command for ssh, so that a sync starts no Git more
//! for that.

use std::collections::BTreeMap;

use register_core::event::RemoteName;
use register_core::sync::sign::{self, SETTINGS, Signing};
use register_core::sync::{Level, UnknownLevel};
use register_host::{Host, HostError, Repo};

use crate::advice;
use crate::config::is_true;
use crate::machine::Machine;
use crate::place::still_there;

/// The keys about remotes in the one read. Of a remote itself only the names of its keys are used, because a URL can hold a
/// password.
const REMOTES: &str = r"^(register\..*\.(share|fetch|commits|auto)|remote\..*)$";

/// The key of a command that Git starts in the place of ssh, as Git prints it.
const SSH_COMMAND: &str = "core.sshcommand";

/// The settings of the remotes that have any, and those about signing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Settings {
    remotes: BTreeMap<String, OfRemote>,
    pub signing: Signing,
    /// Whether the user names a command for ssh. What it is stays with Git.
    pub has_ssh_command: bool,
}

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
    /// Whether a push to it, or to the remote whose commits it follows, is followed by a sync.
    pub is_auto: bool,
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
            is_auto: false,
            commits: Ok(None),
        }
    }
}

impl Settings {
    /// Reads them from the configuration of the repository.
    pub fn read(host: &mut impl Host) -> Result<Settings, HostError> {
        let keys = format!(r"{REMOTES}|{SETTINGS}|^core\.sshcommand$");
        let read = ["config", "--get-regexp", "-z", &keys];
        let output = host.git(Repo::Code, &read, b"")?;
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
        let mut has_ssh_command = false;
        for entry in printed.split(|byte| *byte == 0) {
            let mut parts = entry.splitn(2, |byte| *byte == b'\n');
            let key = parts.next().unwrap_or_default();
            let value = parts.next();
            let Ok(key) = std::str::from_utf8(key) else {
                continue;
            };
            if key == SSH_COMMAND {
                has_ssh_command = true;
                continue;
            }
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
                "auto" => remote.is_auto = value.is_none_or(is_true),
                "commits" => {
                    let name = text.and_then(RemoteName::new);
                    remote.commits = name.map(Some).ok_or(NoRemoteName);
                }
                _ => {}
            }
        }
        Settings {
            remotes: all,
            signing: sign::Settings::read(printed).signing(),
            has_ssh_command,
        }
    }

    /// What is set for a remote.
    pub fn of(&self, remote: &RemoteName) -> OfRemote {
        let set = self.remotes.get(remote.as_str());
        set.cloned().unwrap_or_default()
    }

    /// The remotes whose commits a push to this one publishes, in the order of their names: those that follow it, and itself
    /// unless it follows another one (DECISIONS D83).
    pub fn followers(&self, pushed: &RemoteName) -> Vec<RemoteName> {
        let follows = |name: &str, set: &OfRemote| match &set.commits {
            Ok(Some(commits)) => commits == pushed && (set.is_remote || name == pushed.as_str()),
            Ok(None) | Err(NoRemoteName) => name == pushed.as_str(),
        };
        let mut all: BTreeMap<&str, &OfRemote> = self
            .remotes
            .iter()
            .map(|(name, set)| (name.as_str(), set))
            .collect();
        let unset = OfRemote::default();
        all.entry(pushed.as_str()).or_insert(&unset);
        let followers = all.into_iter().filter(|(name, set)| follows(name, set));
        followers
            .filter_map(|(name, _)| RemoteName::new(name))
            .collect()
    }

    /// The remotes to fetch from, in the order of their names.
    pub fn fetched(&self) -> Vec<RemoteName> {
        let fetched = self.remotes.iter().filter(|(_, remote)| remote.fetch);
        fetched
            .filter_map(|(name, _)| RemoteName::new(name))
            .collect()
    }
}

impl Settings {
    /// The remotes that `sync` goes to without a name: those to fetch from, and those that something may be shared with. A
    /// level that cannot be read is one that somebody set.
    pub fn synced(&self) -> Vec<RemoteName> {
        let is_shared = |remote: &OfRemote| remote.level != Ok(Level::None);
        let synced = self
            .remotes
            .iter()
            .filter(|(_, remote)| remote.fetch || is_shared(remote));
        synced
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

/// A level that shares something and that the configuration still gives.
pub struct Left {
    pub level: Level,
    /// The file that Git has it from.
    pub file: String,
    /// Whether this worktree reads another value, from its own `config.worktree`.
    pub is_hidden_here: bool,
}

/// The level that the configuration gives for a remote when that shares something. When it gives none in this worktree, it is
/// read once more as every other worktree reads it: from the file of the repository and what that includes.
pub fn shared_by(host: &mut impl Host, remote: &RemoteName) -> Result<Option<Left>, HostError> {
    let key = Key::Share.of(remote);
    if let Some((level, file)) = shared_in(host, &["--show-origin", "-z", &key])? {
        return Ok(Some(Left {
            level,
            file,
            is_hidden_here: false,
        }));
    }
    let of_repository = ["--show-origin", "--local", "--includes", "-z", &key];
    let left = shared_in(host, &of_repository)?;
    Ok(left.map(|(level, file)| Left {
        level,
        file,
        is_hidden_here: true,
    }))
}

/// The level and its file as Git gives them with these options, when the level shares something.
fn shared_in(host: &mut impl Host, options: &[&str]) -> Result<Option<(Level, String)>, HostError> {
    let Some((value, place)) = last_with_place(host, options)? else {
        return Ok(None);
    };
    let level = Level::parse(&value).ok();
    let level = level.filter(|level| *level != Level::None);
    let file = place.strip_prefix("file:").unwrap_or(&place);
    Ok(level.map(|level| (level, file.to_string())))
}

/// The value that counts and the place that has it, as `git config --get-all` gives them with these options, among them
/// `--show-origin` and `-z`. A file has `file:` before its name.
pub fn last_with_place(
    host: &mut impl Host,
    options: &[&str],
) -> Result<Option<(String, String)>, HostError> {
    let read = [&["config", "--get-all"], options].concat();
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
    let last = parts.next().zip(parts.next());
    Ok(last.map(|(value, place)| (value.to_string(), place.to_string())))
}

/// Sets a key in the configuration of this repository, unless it has the value there: the file is the user's, and other
/// programs look at its time. The error says what to do.
pub fn set(
    machine: &mut impl Machine,
    remote: &RemoteName,
    key: Key,
    value: &str,
    program: &str,
) -> Result<(), String> {
    set_if(machine, remote, key, value, program, |_| Ok(()))
}

/// The same for a key that enables something. For a register that went nothing is enabled (ARCHITECTURE section 5.9), and it
/// is looked for as late as that is possible.
pub fn enable(
    machine: &mut impl Machine,
    remote: &RemoteName,
    key: Key,
    value: &str,
    program: &str,
) -> Result<(), String> {
    let still_there = |machine: &mut _| still_there(machine, program);
    set_if(machine, remote, key, value, program, still_there)
}

fn set_if<M: Machine>(
    host: &mut M,
    remote: &RemoteName,
    key: Key,
    value: &str,
    program: &str,
    may_set: impl FnOnce(&mut M) -> Result<(), String>,
) -> Result<(), String> {
    let key = key.of(remote);
    let read = ["config", "--get-all", "--local", "-z", &key];
    let there = host.git(Repo::Code, &read, b"");
    let there = there.map_err(|error| advice::of_host(&error, program))?;
    // One value, with the end that Git writes after each.
    if there.status == 0 && there.stdout.strip_suffix(b"\0") == Some(value.as_bytes()) {
        return Ok(());
    }
    may_set(host)?;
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
    use register_core::sync::sign::Required;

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
            "register.off.auto\nno",
            "register.a.b.auto",
            "register.origin.auto\non",
            "register.bad.share\nmost",
            "register.bad.commits\na b",
            "register.a/b.fetch\ntrue",
            "register.share\nall",
            // These are no settings of a remote.
            "register.sign\ntrue",
            "user.name\nA U Thor",
            "",
        ]
        .join("\0");
        let settings = Settings::from_entries(printed.as_bytes());
        let shown = format!("{settings:?}");
        assert!(!shown.contains("hunter2") && !shown.contains("Thor"));
        assert_eq!(settings.signing.required, Required::Yes);
        let remotes: Vec<&String> = settings.remotes.keys().collect();
        assert_eq!(remotes, ["a.b", "a/b", "bad", "off", "origin"]);
        let origin = settings.of(&name("origin"));
        assert!(origin.is_remote && origin.is_ours && origin.fetch);
        assert_eq!(origin.level, Ok(Level::Ledger));
        assert_eq!(origin.commits, Ok(None));
        let dotted = settings.of(&name("a.b"));
        assert!(!dotted.is_remote && dotted.fetch);
        assert_eq!(dotted.commits, Ok(Some(name("origin"))));
        let is_auto = |remote| settings.of(&name(remote)).is_auto;
        assert_eq!(
            ["origin", "a.b", "off", "bad", "none"].map(is_auto),
            [true, true, false, false, false]
        );
        let bad = settings.of(&name("bad"));
        assert_eq!(bad.level, Err(UnknownLevel));
        assert_eq!(bad.commits, Err(NoRemoteName));
        assert_eq!(settings.of(&name("none")), OfRemote::default());
        // `a/b` is no name that gitregister can keep a state for.
        assert_eq!(settings.fetched(), [name("a.b"), name("origin")]);
        assert!(!settings.has_ssh_command);
        let settings = Settings::from_entries(b"core.sshcommand\nssh -i hunter2\0");
        assert!(settings.has_ssh_command && !format!("{settings:?}").contains("hunter2"));
    }

    // REQ-SYNC-008, model: Sharing.EveryPushIsFollowedEverywhere
    #[test]
    fn a_push_is_followed_for_every_remote_that_takes_its_commits() {
        let entries = [
            "remote.origin.url\nx",
            "remote.records.url\ny",
            "register.records.commits\norigin",
            "remote.more.url\ny",
            "register.more.commits\norigin",
            // Git has no remote of this name any more.
            "register.gone.commits\norigin",
            "remote.odd.url\nz",
            "register.odd.commits\na b",
            "",
        ];
        let settings = Settings::from_entries(entries.join("\0").as_bytes());
        let followers = |remote: &str| {
            let all = settings.followers(&name(remote)).into_iter();
            let all: Vec<String> = all.map(|one| one.as_str().to_string()).collect();
            all.join(" ")
        };
        assert_eq!(followers("origin"), "more origin records");
        assert_eq!(followers("records"), "");
        assert_eq!(followers("odd"), "odd");
        // One that Git has and gitregister has no setting for.
        assert_eq!(followers("new"), "new");
    }
}
