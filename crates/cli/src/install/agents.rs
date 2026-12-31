//! The hooks in the files of the agents. They are files of the user and serve every repository.

use register_adapters::{Format, own_directory};
use register_core::install::agent::{Agent, Reason, add, pi_extension, programs, remove};
use register_core::install::{Change, Program, Removal};
use register_core::json::Json;
use register_host::{Host, HostError, Layout};
use register_render::terminal::Safe;

use super::git_hooks::setting::answer;
use super::step::{ByHand, Done, Step};
use super::{Edit, File, Manner, is_directory, look};
use crate::antigravity;
use crate::config::without_repository;
use crate::output::{integer, object};
use crate::real_paths::RealPaths;
use crate::view::text;
use crate::worktrees;

/// The most that is read of an agent's file. `core::install` accepts no more either.
const MOST_READ: u64 = 8 * 1024 * 1024;

/// A name that is in every command of ours, and that nobody else has a reason to use.
const MARK: &[u8] = b"gitregister_bin";

/// The mode of a file that is created. Settings can hold keys, and the agents write theirs so too.
const MODE: u32 = 0o600;

/// What Codex wants before it runs a hook.
pub const REVIEW: &str =
    "Codex runs these hooks only after you have reviewed them there: start codex and type /hooks.";

/// The file that an agent reads hooks from.
pub struct Place {
    pub agent: Agent,
    /// Whether the directory of the agent is there, which is what it means that an agent is found.
    pub is_found: bool,
    /// What to say when it is not.
    pub is_absent: String,
    pub path: String,
    pub file: File,
    /// Why the file is not changed whatever it holds, if [`place_to_change`] found a reason.
    pub why_not: Option<String>,
}

/// Looks at the file of an agent. The error says why it is not known where that is.
pub fn place(host: &mut impl Host, agent: Agent) -> Result<Place, String> {
    let (path, is_found, is_absent) = find(host, agent)?;
    Ok(Place {
        agent,
        is_found,
        is_absent,
        file: look(host, &path, MOST_READ),
        why_not: None,
        path,
    })
}

/// The path of the file, whether the agent is found, and what to say when it is not.
type Found = (String, bool, String);

/// Its three programs share a directory, which one of them that is gone can have left behind (and an older program of the
/// same vendor used). So each program is known by its own folder.
fn of_antigravity(host: &mut impl Host) -> Result<Found, String> {
    let home = antigravity::home(host)
        .ok_or("where its files are cannot be told; set HOME to an absolute path")?;
    let mut programs = antigravity::PROGRAMS.iter();
    let is_found = programs.any(|program| is_directory(host, &format!("{home}/{program}")));
    let names = antigravity::PROGRAMS.join(", ");
    let is_absent = format!("{home} has none of its folders ({names})");
    Ok((format!("{home}/config/hooks.json"), is_found, is_absent))
}

fn find(host: &mut impl Host, agent: Agent) -> Result<Found, String> {
    let (format, name, variable) = match agent {
        Agent::ClaudeCode => (
            Format::ClaudeCodeJsonl,
            "settings.json",
            "CLAUDE_CONFIG_DIR",
        ),
        Agent::Pi => (
            Format::PiJsonl,
            "extensions/gitregister.js",
            "PI_CODING_AGENT_DIR",
        ),
        Agent::Codex => (Format::CodexJsonl, "hooks.json", "CODEX_HOME"),
        Agent::Antigravity => return of_antigravity(host),
    };
    let directory = own_directory(format, |name| host.env(name)).ok_or_else(|| {
        format!("where its files are cannot be told; set {variable} to an absolute path, or unset it and set HOME to one")
    })?;
    let path = format!("{}/{name}", directory.trim_end_matches('/'));
    let is_found = is_directory(host, &directory);
    Ok((path, is_found, format!("{directory} is not there")))
}

/// The same for a command that changes the file, from the repository with this layout.
pub fn place_to_change(
    host: &mut impl Host,
    layout: &Layout,
    agent: Agent,
) -> Result<Place, String> {
    let place = place(host, agent)?;
    Ok(Place {
        why_not: why_not(host, layout, &place.path),
        ..place
    })
}

impl Place {
    /// Whether the file has something of gitregister, as far as that can be told.
    pub fn has_ours(&self) -> bool {
        let Some(bytes) = self.file.bytes() else {
            return false;
        };
        match remove(bytes, self.agent) {
            Ok(change) => change != Removal::Unchanged,
            // An edited extension may still mention us but cannot be counted as installed.
            Err(Reason::SomebodysExtension) => false,
            // It cannot be read as what it should be. Then a name that only our commands have tells.
            Err(_) => has_marker(bytes),
        }
    }

    /// The program that the hook of each event calls, for the events that have one.
    pub fn programs(&self) -> Result<[Option<Program>; 4], Reason> {
        match self.file.bytes() {
            Some(bytes) => programs(bytes, self.agent),
            None => Ok([const { None }; 4]),
        }
    }

    /// Puts the handlers into the file.
    pub fn install(&self, host: &mut impl Host, program: &Program, manner: &Manner<'_>) -> Step {
        let not_possible = |why: String| Step {
            by_hand: Some(self.by_hand(program)),
            ..self.step(Done::NotPossible(why))
        };
        let (old, mode) = match &self.file {
            File::Nothing => (None, MODE),
            File::Regular { bytes, mode } => (Some(bytes.as_slice()), *mode),
            File::Other { why, .. } => return not_possible(why.clone()),
        };
        let new = match add(old, self.agent, program) {
            Ok(Change::Unchanged) => return self.step(Done::InPlace),
            Ok(Change::Write(new)) => new,
            Err(reason) => return not_possible(reason.to_string()),
        };
        if let Some(why) = &self.why_not {
            return not_possible(why.clone());
        }
        if is_read_only(mode) {
            return not_possible("it is read-only".to_string());
        }
        let done = match old {
            None => Done::Created,
            Some(_) if self.has_ours() => Done::Updated,
            Some(_) => Done::Added,
        };
        let new = new.as_slice();
        let edit = Edit { old, new, mode };
        self.step(manner.write(host, &self.path, &edit, done))
    }

    /// Takes the handlers out of the file. None when there are none.
    pub fn uninstall(&self, host: &mut impl Host, manner: &Manner<'_>) -> Option<Step> {
        let bytes = self.file.bytes()?;
        let removal = remove(bytes, self.agent);
        // A marker alone is reason to warn about a damaged hook, never to delete it.
        if removal == Ok(Removal::Unchanged) || (removal.is_err() && !has_marker(bytes)) {
            return None;
        }
        let why = match &self.file {
            File::Nothing => return None,
            _ if self.why_not.is_some() => self.why_not.clone().unwrap_or_default(),
            File::Other { why, .. } => why.clone(),
            File::Regular { mode, .. } if is_read_only(*mode) => "it is read-only".to_string(),
            File::Regular { bytes, mode } => match removal {
                Ok(Removal::Unchanged) => return None,
                Ok(Removal::Delete) => {
                    let done = manner.delete(host, &self.path, (bytes, *mode), Done::Deleted);
                    return Some(self.step(done));
                }
                Ok(Removal::Write(new)) => {
                    let edit = Edit {
                        old: Some(bytes),
                        new: &new,
                        mode: *mode,
                    };
                    let done = manner.write(host, &self.path, &edit, Done::Removed);
                    return Some(self.step(done));
                }
                Err(reason) => reason.to_string(),
            },
        };
        let why = if self.agent == Agent::Pi {
            format!("{why}; review the extension and remove the calls to gitregister by hand")
        } else {
            format!("{why}; delete the handlers that call gitregister from it by hand")
        };
        Some(self.step(Done::NotPossible(why)))
    }

    pub fn step(&self, done: Done) -> Step {
        Step::new(self.agent.name(), &self.path, done)
    }

    /// What goes into the file: a group, a named hook or the whole extension.
    fn by_hand(&self, program: &Program) -> ByHand {
        if self.agent == Agent::Pi {
            return ByHand {
                how: "to install by hand, save this as a new Pi extension in your extensions directory".to_string(),
                text: pi_extension(program),
            };
        }
        let command = self.agent.command(program);
        let (kind, command) = (("type", text("command")), ("command", text(&command)));
        if let Some(seconds) = self.agent.timeout() {
            let handler = object([kind, command, ("timeout", integer(seconds))]);
            let events = self.agent.events().iter();
            let events = events.map(|event| {
                let handlers = Json::Array(vec![handler.clone()]);
                (event.name().to_string(), handlers)
            });
            let hook = Json::Object(events.collect());
            return ByHand {
                how: "make this by hand the value of \"gitregister\" in the object of the file"
                    .to_string(),
                text: Safe::json(&hook).as_str().to_string(),
            };
        }
        let handler = object([kind, command]);
        let group = object([("hooks", Json::Array(vec![handler]))]);
        let events = self.agent.events().iter().map(|event| event.name());
        let events = events.collect::<Vec<&str>>().join(", ");
        ByHand {
            how: format!("add this by hand to the list of each of {events} in \"hooks\""),
            text: Safe::json(&group).as_str().to_string(),
        }
    }
}

fn has_marker(bytes: &[u8]) -> bool {
    bytes.windows(MARK.len()).any(|part| part == MARK)
}

/// Whether the owner took the permission to write away.
fn is_read_only(mode: u32) -> bool {
    mode & 0o200 == 0
}

/// Why a file is not changed because of where it is: inside a worktree of the repository by its real name, where the change
/// would be one of the working tree (REQ-STORE-004), or perhaps there.
pub(crate) fn why_not(host: &mut impl Host, layout: &Layout, path: &str) -> Option<String> {
    let mut paths = RealPaths::default();
    let trees = match worktrees_of(host, layout, &mut paths) {
        Ok(trees) => trees,
        Err(error) => {
            return Some(format!(
                "whether it is inside a worktree of this repository cannot be told: {error}"
            ));
        }
    };
    let real = paths.of(host, path);
    let is_inside = trees.iter().any(|tree| {
        let below = real.strip_prefix(tree.trim_end_matches('/'));
        below.is_some_and(|below| below.starts_with('/'))
    });
    is_inside
        .then(|| "it is inside a worktree of this repository, where nothing is changed".to_string())
}

/// Where the worktrees of the repository are. Of the configuration only what says that is read: a mistake in the settings
/// of a capture is no reason to leave the hooks out.
fn worktrees_of(
    host: &mut impl Host,
    layout: &Layout,
    paths: &mut RealPaths,
) -> Result<Vec<String>, String> {
    let of_host = |error: HostError| error.to_string();
    let bare = ["config", "--get", "--type=bool", "core.bare"];
    let bare = answer(host, &bare).map_err(of_host)?;
    let worktree = answer(host, &["config", "--get", "-z", "core.worktree"]).map_err(of_host)?;
    let mut config = without_repository().map_err(|error| format!("{error:?}"))?;
    config.is_core_bare = bare.is_some_and(|bare| bare.trim_end() == "true");
    config.core_worktree = worktree.map(|path| path.trim_end_matches('\0').to_string());
    worktrees::all(host, layout, &config, paths).map_err(of_host)
}
