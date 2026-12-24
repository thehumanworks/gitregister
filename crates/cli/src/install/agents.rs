//! The hooks in the files of the agents. They are files of the user and serve every repository.

use register_adapters::{Format, own_directory};
use register_core::install::agent::{Agent, Event, Reason, add, programs, remove};
use register_core::install::{Change, Program};
use register_core::json::Json;
use register_host::Host;
use register_render::terminal::Safe;

use super::step::{ByHand, Done, Step};
use super::{Edit, File, Manner, is_directory, look};
use crate::output::object;
use crate::view::text;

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
    pub directory: String,
    /// Whether the directory is there, which is what it means that an agent is found.
    pub is_found: bool,
    pub path: String,
    pub file: File,
}

/// Looks at the file of an agent. The error says why it is not known where that is.
pub fn place(host: &mut impl Host, agent: Agent) -> Result<Place, String> {
    let (format, name, variable) = match agent {
        Agent::ClaudeCode => (
            Format::ClaudeCodeJsonl,
            "settings.json",
            "CLAUDE_CONFIG_DIR",
        ),
        Agent::Codex => (Format::CodexJsonl, "hooks.json", "CODEX_HOME"),
    };
    let directory = own_directory(format, |name| host.env(name)).ok_or_else(|| {
        format!("where its files are cannot be told; set {variable} to an absolute path, or unset it and set HOME to one")
    })?;
    let path = format!("{}/{name}", directory.trim_end_matches('/'));
    Ok(Place {
        agent,
        is_found: is_directory(host, &directory),
        file: look(host, &path, MOST_READ),
        directory,
        path,
    })
}

impl Place {
    /// Whether the file has something of gitregister, as far as that can be told.
    pub fn has_ours(&self) -> bool {
        let Some(bytes) = self.file.bytes() else {
            return false;
        };
        match remove(bytes, self.agent) {
            Ok(change) => change != Change::Unchanged,
            // It cannot be read as what it should be. Then a name that only our commands have tells.
            Err(_) => bytes.windows(MARK.len()).any(|part| part == MARK),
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
        if !self.has_ours() {
            return None;
        }
        let why = match &self.file {
            File::Nothing => return None,
            File::Other { why, .. } => why.clone(),
            File::Regular { mode, .. } if is_read_only(*mode) => "it is read-only".to_string(),
            File::Regular { bytes, mode } => match remove(bytes, self.agent) {
                Ok(Change::Unchanged) => return None,
                Ok(Change::Write(new)) => {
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
        let why = format!("{why}; delete the handlers that call gitregister from it by hand");
        Some(self.step(Done::NotPossible(why)))
    }

    pub fn step(&self, done: Done) -> Step {
        Step::new(self.agent.name(), &self.path, done)
    }

    /// The group that goes into the list of each event.
    fn by_hand(&self, program: &Program) -> ByHand {
        let handler = object([
            ("type", text("command")),
            ("command", text(&self.agent.command(program))),
        ]);
        let group = object([("hooks", Json::Array(vec![handler]))]);
        let events = Event::ALL.map(Event::name).join(", ");
        ByHand {
            how: format!("add this by hand to the list of each of {events} in \"hooks\""),
            text: Safe::json(&group).as_str().to_string(),
        }
    }
}

/// Whether the owner took the permission to write away.
fn is_read_only(mode: u32) -> bool {
    mode & 0o200 == 0
}
