//! A tool call, as the line of a response states it.

use register_core::json::{self, Json};

use super::escapes::unescaped;
use crate::Limits;
use crate::line::{Lines, Members, value};

/// The type of a line that has calls.
pub(super) const RESPONSE: &str = "PLANNER_RESPONSE";
/// The tool that writes a file.
const EDIT: &str = "edit_file";
/// The tool that runs a shell command.
const RUN: &str = "run_command";

/// A call that was not looked at beyond its name.
#[derive(Clone)]
pub(super) struct Call {
    pub name: String,
    /// An object.
    pub args: Option<Json>,
}

impl Call {
    /// The call that an item of `tool_calls` is. None for one that is no object with a name.
    pub fn of(item: Json, limits: Limits) -> Option<Call> {
        let mut item = Members::of(item)?;
        let name = item.text("name")?;
        let args = item.take("args").and_then(|args| arguments(args, limits));
        Some(Call { name, args })
    }

    pub fn is_shell(&self) -> bool {
        self.name == RUN
    }

    /// The path that the call was to write, whatever became of it.
    pub fn edited(&self, limits: Limits) -> Option<String> {
        let args = self.args.as_ref().filter(|_| self.name == EDIT)?;
        let path = args.get("Path")?.as_str()?;
        Some(match (quoted(path, limits), path.strip_prefix('"')) {
            (Some(whole), _) => whole,
            // The end of the JSON was cut, or the name itself begins with this character.
            (None, Some(start)) => unescaped(start),
            (None, None) => path.to_string(),
        })
    }

    /// The same call, in which a shell command stands under the name that the facts and every viewer know.
    pub fn with_command(self, limits: Limits) -> Call {
        match self.is_shell() {
            true => Call {
                args: self.args.map(|args| with_command(args, limits)),
                ..self
            },
            false => self,
        }
    }
}

/// The calls of a line. An item that is none is passed over.
pub(super) fn calls(line: &mut Members, limits: Limits) -> Vec<Call> {
    let items = match line.take("tool_calls") {
        Some(Json::Array(items)) => items,
        _ => Vec::new(),
    };
    let calls = items.into_iter().filter_map(|item| Call::of(item, limits));
    calls.collect()
}

/// The path of every edit in the file, for the exclusion: whatever became of the call, and also on a line that does not
/// count, because its text would be recorded with the rest. Nothing else of such a line is read.
pub(crate) fn edits(bytes: &[u8], limits: Limits) -> impl Iterator<Item = String> {
    let lines = Lines::new(bytes).take_while(move |line| line.number <= limits.lines);
    lines
        .filter_map(move |line| Members::of(value(line.bytes, limits).ok()?))
        .filter(|line| line.has_text("type", Some(RESPONSE)))
        .flat_map(move |mut line| calls(&mut line, limits))
        .filter_map(move |call| call.edited(limits))
}

/// The arguments of a call: an object, also when it stands as JSON in a string.
fn arguments(args: Json, limits: Limits) -> Option<Json> {
    let args = match args {
        Json::String(text) => json::parse(text.as_bytes(), limits.line).ok()?,
        args => args,
    };
    args.as_object().is_some().then_some(args)
}

fn with_command(args: Json, limits: Limits) -> Json {
    let command = args.get("CommandLine").and_then(Json::as_str);
    let Some(command) = command.map(|text| quoted(text, limits).unwrap_or(text.to_string())) else {
        return args;
    };
    let Json::Object(members) = args else {
        return args;
    };
    let others = members
        .into_iter()
        .filter(|(name, _)| !["CommandLine", "command"].contains(&name.as_str()));
    let command = ("command".to_string(), Json::String(command));
    Json::Object([command].into_iter().chain(others).collect())
}

/// The string whose JSON is this text, as the file that is cut has each argument.
fn quoted(text: &str, limits: Limits) -> Option<String> {
    let is_quoted = text.starts_with('"');
    let inner = is_quoted.then(|| json::parse(text.as_bytes(), limits.line).ok());
    match inner? {
        Some(Json::String(inner)) => Some(inner),
        _ => None,
    }
}
