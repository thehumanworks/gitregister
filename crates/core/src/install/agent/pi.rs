//! Pi loads a whole extension. Unlike the JSON hooks it has no container that can hold somebody else's settings.

use super::{Change, Event, LIMITS, Program, Reason};
use crate::json::{parse, write_string};

pub(super) const EVENTS: [Event; 3] = [Event::SessionStart, Event::Stop, Event::SessionEnd];

const TEMPLATE: &str = include_str!("pi.js");
const PROGRAM: &str = "__GITREGISTER_PROGRAM__";

/// The complete extension with the program name as a JavaScript string literal.
pub fn extension(program: &Program) -> String {
    let mut literal = String::new();
    write_string(program.path().unwrap_or("gitregister"), &mut literal);
    TEMPLATE.replace(PROGRAM, &literal)
}

/// Accept only an exact file that a version of init writes, down to the spelling of the string literal.
pub(super) fn program(file: &[u8]) -> Result<Program, Reason> {
    read(file)
        .filter(|program| extension(program).as_bytes() == file)
        .ok_or(Reason::SomebodysExtension)
}

fn read(file: &[u8]) -> Option<Program> {
    let (before, after) = TEMPLATE.split_once(PROGRAM)?;
    let literal = file
        .strip_prefix(before.as_bytes())?
        .strip_suffix(after.as_bytes())?;
    match parse(literal, LIMITS).ok()?.as_str()? {
        "gitregister" => Some(Program::on_path()),
        path => Program::at(path).ok(),
    }
}

/// Create the extension, or update the program in an unmodified copy.
pub(super) fn add(file: Option<&[u8]>, new: &Program) -> Result<Change, Reason> {
    if let Some(bytes) = file
        && program(bytes)? == *new
    {
        return Ok(Change::Unchanged);
    }
    Ok(Change::Write(extension(new).into_bytes()))
}
