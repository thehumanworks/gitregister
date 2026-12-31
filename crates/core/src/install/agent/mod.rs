//! The hooks of the agents: what calls the program from each, and the edits of the files that the agents read hooks
//! from. An edit is one of text: every byte that is not added or removed stays.

mod add;
mod layout;
mod named;
mod pi;
mod remove;

use std::collections::BTreeSet;
use std::fmt;

use super::{Change, Program, Removal};
use crate::json::{JsonError, Limits, Located, Shape, locate};

pub use pi::extension as pi_extension;

/// Where the events are in the file of an agent.
enum Place {
    /// Under this key at the top, or at the top itself. An event has groups, each with a list `hooks` of handlers.
    Groups(Option<&'static str>),
    /// Under the name of a hook at the top. An event has the handlers.
    Named,
    /// Pi discovers a JavaScript file in its extensions directory.
    Extension,
}

/// The key at the top of Claude Code's `settings.json` that holds the hooks.
const CLAUDE_CODE_KEY: Option<&str> = Some("hooks");

/// The same for Codex's `hooks.json`. `None` would mean that the events are at the top. The research
/// (`docs/research/agent-hooks.md`) can be read either way; packet M3-8 confirms it with the program.
const CODEX_KEY: Option<&str> = Some("hooks");

/// The statement that gives Antigravity the object that it expects of a hook. An empty one asks for nothing. It stands after
/// the program and not in it, so that the answer is there without a program too. `echo` is without `command`, which in
/// `zsh` would start a program.
const ANSWER: &str = "echo '{}' 2>/dev/null || :";

/// The most that is read of an agent's file: far more than anybody writes by hand.
const LIMITS: Limits = Limits::TRANSCRIPT_LINE;

/// An agent program whose hooks `init` installs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    ClaudeCode,
    Codex,
    Antigravity,
    Pi,
}

impl Agent {
    /// Every agent program whose hooks `init` installs.
    pub const ALL: [Agent; 4] = [
        Agent::ClaudeCode,
        Agent::Codex,
        Agent::Antigravity,
        Agent::Pi,
    ];

    /// The provider name, which `--agent` and `gitregister hook agent` take.
    pub fn name(self) -> &'static str {
        match self {
            Agent::ClaudeCode => "claude-code",
            Agent::Codex => "codex",
            Agent::Antigravity => "antigravity",
            Agent::Pi => "pi",
        }
    }

    /// The events that `init` adds a handler to, in the order of `Event::ALL`.
    pub fn events(self) -> &'static [Event] {
        match self {
            Agent::ClaudeCode | Agent::Codex => &Event::ALL,
            Agent::Antigravity => &named::EVENTS,
            Agent::Pi => &pi::EVENTS,
        }
    }

    /// The seconds that `init` gives a handler in the file, or none where it leaves that to the agent.
    pub fn timeout(self) -> Option<u64> {
        match self {
            Agent::ClaudeCode | Agent::Codex | Agent::Pi => None,
            Agent::Antigravity => Some(named::TIMEOUT),
        }
    }

    /// The command of the handlers: it gives `program` the standard input that the agent gives the handler.
    pub fn command(self, program: &Program) -> String {
        let arguments = format!("hook agent {}", self.name());
        let mut statements = program.run(&arguments, "");
        if self == Agent::Antigravity {
            statements.push(ANSWER.to_string());
        }
        statements.join("; ")
    }

    fn place(self) -> Place {
        match self {
            Agent::ClaudeCode => Place::Groups(CLAUDE_CODE_KEY),
            Agent::Codex => Place::Groups(CODEX_KEY),
            Agent::Antigravity => Place::Named,
            Agent::Pi => Place::Extension,
        }
    }
}

/// Whether `command` is one that a version of `init` writes for an agent, whatever the path in it is.
///
/// So far there is one form. When it changes, this has to know the old one too: `uninstall` finds the handlers by it.
pub fn is_ours(command: &str) -> bool {
    let program = Program::read(command);
    program.is_some_and(|program| {
        let mut agents = Agent::ALL.iter();
        // An extension never installs a shell command in another agent's JSON.
        agents.any(|agent| {
            !matches!(agent.place(), Place::Extension) && agent.command(&program) == command
        })
    })
}

/// The file of `agent` with a handler for each of its events that calls `program`: a new one if there is none, or the bytes
/// of `file` with what it lacks. A handler of ours that looks for the program elsewhere gets the new command.
pub fn add(file: Option<&[u8]>, agent: Agent, program: &Program) -> Result<Change, Reason> {
    match agent.place() {
        Place::Groups(key) => add::add_at(file, key, &agent.command(program)),
        Place::Named => named::add(file, &agent.command(program)),
        Place::Extension => pi::add(file, program),
    }
}

/// The file of `agent` without the handlers that a version of `init` wrote. A group, an event and the object with the
/// events go too when nothing else is in them. For a file that `add` changed and nobody else, that is what `add` was
/// given. A new JSON file becomes an empty object. A new extension is removed as a whole.
pub fn remove(file: &[u8], agent: Agent) -> Result<Removal, Reason> {
    match agent.place() {
        Place::Groups(key) => remove::remove_at(file, key).map(Removal::from),
        Place::Named => named::remove(file).map(Removal::from),
        Place::Extension => pi::program(file).map(|_| Removal::Delete),
    }
}

/// The program that the handler of `init` calls for each event of `Event::ALL`, or none where there is no such handler.
pub fn programs(file: &[u8], agent: Agent) -> Result<[Option<Program>; 4], Reason> {
    let key = match agent.place() {
        Place::Groups(key) => key,
        Place::Named => return named::programs(&read(file)?),
        Place::Extension => {
            let program = pi::program(file)?;
            return Ok(
                Event::ALL.map(|event| agent.events().contains(&event).then(|| program.clone()))
            );
        }
    };
    let top = read(file)?;
    let hooks = events(&top, key)?;
    Ok(Event::ALL.map(|event| {
        let mut commands = remove::commands(hooks?.get(event.name())?);
        let (_, ours) = commands.find(|(_, text)| is_ours(text))?;
        Program::read(ours)
    }))
}

/// An event of an agent that `init` adds a handler to. The agents that have it give it the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    SessionStart,
    Stop,
    SubagentStop,
    SessionEnd,
}

impl Event {
    /// Every event that `init` adds a handler to in the file of some agent.
    pub const ALL: [Event; 4] = [
        Event::SessionStart,
        Event::Stop,
        Event::SubagentStop,
        Event::SessionEnd,
    ];

    /// The name that the agents give the event.
    pub fn name(self) -> &'static str {
        match self {
            Event::SessionStart => "SessionStart",
            Event::Stop => "Stop",
            Event::SubagentStop => "SubagentStop",
            Event::SessionEnd => "SessionEnd",
        }
    }
}

/// Why an agent's file cannot be changed. It holds nothing of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// The file is not JSON, or it is too long.
    NotJson(JsonError),
    /// The top value is not an object.
    NotAnObject,
    /// An object has a key twice, the second time at this byte offset. Which one counts is up to the reader.
    KeyTwice(usize),
    /// The value of the key `hooks` is not an object.
    HooksNotAnObject,
    /// The value of the event is not an array.
    EventNotAnArray(Event),
    /// The file has a hook of the name that `init` gives its own, and no version of `init` wrote it like that.
    SomebodysHook,
    /// The extension file differs from what `init` writes.
    SomebodysExtension,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reason::NotJson(error) => write!(f, "{error}"),
            Reason::NotAnObject => f.write_str("the file does not hold a JSON object"),
            Reason::SomebodysExtension => {
                f.write_str("the Pi extension differs from what init writes")
            }
            Reason::KeyTwice(at) => write!(
                f,
                "a JSON object has the same key twice (byte offset {at}); remove one"
            ),
            Reason::SomebodysHook => write!(
                f,
                "the file has a hook named `{}` that init did not write",
                named::NAME
            ),
            Reason::HooksNotAnObject => f.write_str("the value of `hooks` is not a JSON object"),
            Reason::EventNotAnArray(event) => {
                write!(f, "the value of `{}` is not a JSON array", event.name())
            }
        }
    }
}

impl std::error::Error for Reason {}

/// The object that `file` holds, if no object in it has a key twice.
fn read(file: &[u8]) -> Result<Located, Reason> {
    let top = locate(file, LIMITS).map_err(Reason::NotJson)?;
    if top.as_object().is_none() {
        return Err(Reason::NotAnObject);
    }
    // Every turn takes one value of the file.
    let mut left = vec![&top];
    while let Some(value) = left.pop() {
        match &value.shape {
            Shape::Scalar(_) => {}
            Shape::Array(items) => left.extend(items),
            Shape::Object(members) => {
                let mut keys = BTreeSet::new();
                if let Some(second) = members.iter().find(|member| !keys.insert(&member.key)) {
                    return Err(Reason::KeyTwice(second.start));
                }
                left.extend(members.iter().map(|member| &member.value));
            }
        }
    }
    Ok(top)
}

/// The object with the events: the value of `key` in `top`, if it is there, or `top` itself without a key.
fn events<'t>(top: &'t Located, key: Option<&str>) -> Result<Option<&'t Located>, Reason> {
    let hooks = key.map_or(Some(top), |key| top.get(key));
    match hooks {
        Some(hooks) if hooks.as_object().is_none() => Err(Reason::HooksNotAnObject),
        hooks => Ok(hooks),
    }
}

/// A part of a text, and what stands there instead.
struct Edit {
    start: usize,
    end: usize,
    text: String,
}

/// `text` with the edits, which are in order and do not overlap.
fn apply(text: &[u8], edits: &[Edit]) -> Vec<u8> {
    let mut new = Vec::new();
    let mut at = 0;
    for edit in edits {
        new.extend_from_slice(text.get(at..edit.start).unwrap_or_default());
        new.extend_from_slice(edit.text.as_bytes());
        at = edit.end;
    }
    new.extend_from_slice(text.get(at..).unwrap_or_default());
    new
}

#[cfg(test)]
mod tests;
