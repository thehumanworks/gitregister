//! Adding the handlers of `init` to an agent's file.

use super::layout::{Layout, WAS_EMPTY, elements, gap};
use super::remove::commands;
use super::{Edit, Event, Reason, apply, events, is_ours, read};
use crate::install::Change;
use crate::json::{Located, write_string};

/// A new file that has nothing yet.
pub(super) const NEW: &[u8] = b"{}\n";

/// `add` for a file that has the events under `key`, or at the top.
pub(super) fn add_at(
    file: Option<&[u8]>,
    key: Option<&str>,
    command: &str,
) -> Result<Change, Reason> {
    let file = file.unwrap_or(NEW);
    let top = read(file)?;
    let layout = Layout::top().inside(file, &top);
    let edits = match (key, events(&top, key)?) {
        (Some(key), None) => {
            let hooks = layout.hooks(key, command);
            vec![insert(file, &top, &layout, true, &[hooks])]
        }
        (Some(_), Some(hooks)) => {
            let layout = layout.inside(file, hooks);
            add_to(file, hooks, &layout, false, command)?
        }
        (None, _) => add_to(file, &top, &layout, true, command)?,
    };
    changed(file, &edits)
}

/// The file with the edits.
pub(super) fn changed(file: &[u8], edits: &[Edit]) -> Result<Change, Reason> {
    if edits.is_empty() {
        return Ok(Change::Unchanged);
    }
    let new = apply(file, edits);
    // A file that has become too long would be one that nothing can be removed from.
    read(&new)?;
    Ok(Change::Write(new))
}

/// The edits that give each event in the object `hooks`, whose members have this layout, a handler with `command`.
fn add_to(
    file: &[u8],
    hooks: &Located,
    layout: &Layout,
    is_top: bool,
    command: &str,
) -> Result<Vec<Edit>, Reason> {
    let mut edits = Vec::new();
    let mut missing = Vec::new();
    for event in Event::ALL {
        let Some(groups) = hooks.get(event.name()) else {
            missing.push(layout.event(event, command));
            continue;
        };
        if groups.as_array().is_none() {
            return Err(Reason::EventNotAnArray(event));
        }
        let mut ours = commands(groups)
            .filter(|(_, text)| is_ours(text))
            .peekable();
        if ours.peek().is_none() {
            let layout = layout.inside(file, groups);
            let group = layout.group(command);
            edits.push(insert(file, groups, &layout, false, &[group]));
        }
        for (place, _) in ours.filter(|(_, text)| *text != command) {
            edits.push(replace(place, command));
        }
    }
    if !missing.is_empty() {
        edits.push(insert(file, hooks, layout, is_top, &missing));
    }
    edits.sort_by_key(|edit| edit.start);
    Ok(edits)
}

/// The edit that puts this command where another one stands.
pub(super) fn replace(place: &Located, command: &str) -> Edit {
    let mut text = String::new();
    write_string(command, &mut text);
    let (start, end) = (place.start, place.end);
    Edit { start, end, text }
}

/// The edit that puts `new` after the last element of `container`, whose elements have this layout.
pub(super) fn insert(
    file: &[u8],
    container: &Located,
    layout: &Layout,
    is_top: bool,
    new: &[String],
) -> Edit {
    let line = layout.line();
    let after_bracket = container.start.saturating_add(1);
    let (at, text) = match (elements(container).last(), gap(file, container)) {
        (Some((_, end)), Some(gap)) => {
            // The blanks before the first element, without empty lines.
            let line = if line.is_empty() { gap } else { &line };
            let new = new.iter().map(|one| format!(",{line}{one}"));
            (*end, new.collect())
        }
        // The top value stays whatever is removed from it, so `{}` needs no sign.
        _ if is_top && file.get(after_bracket) == Some(&b'}') => {
            let close = Layout::top().line();
            let new = new.join(&format!(",{line}"));
            (after_bracket, format!("{line}{new}{close}"))
        }
        _ => {
            let new = new.join(&format!(",{line}"));
            (after_bracket, format!("{WAS_EMPTY}{new}"))
        }
    };
    Edit {
        start: at,
        end: at,
        text,
    }
}
