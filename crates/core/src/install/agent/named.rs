//! The file of Antigravity, whose top level maps the name of a hook to its events. `init` has one name there, and all of
//! that member is its own: one that differs from what `init` writes is somebody's, and is not touched.

use super::add::{NEW, changed, insert, replace};
use super::layout::Layout;
use super::remove::without_member;
use super::{Agent, Event, Reason, read};
use crate::install::{Change, Program};
use crate::json::{Json, Located, Shape};

/// The name of the hook of `init`.
pub(super) const NAME: &str = "gitregister";

/// The events of its hook.
pub(super) const EVENTS: [Event; 2] = [Event::SessionStart, Event::Stop];

/// How many seconds Antigravity, which waits for a hook, gives this one.
pub(super) const TIMEOUT: u64 = 5;

/// The file with the hook, whose handlers run `command`.
pub(super) fn add(file: Option<&[u8]>, command: &str) -> Result<Change, Reason> {
    let file = file.unwrap_or(NEW);
    let top = read(file)?;
    let edits = match hook(&top)? {
        None => {
            let layout = Layout::top().inside(file, &top);
            let hook = layout.named(NAME, &EVENTS, command, TIMEOUT);
            vec![insert(file, &top, &layout, true, &[hook])]
        }
        Some(commands) => {
            let others = commands
                .into_iter()
                .filter(|(_, (_, text))| *text != command);
            let edits = others.map(|(_, (place, _))| replace(place, command));
            let mut edits: Vec<_> = edits.collect();
            edits.sort_by_key(|edit| edit.start);
            edits
        }
    };
    changed(file, &edits)
}

/// The file without the hook.
pub(super) fn remove(file: &[u8]) -> Result<Change, Reason> {
    let top = read(file)?;
    Ok(match hook(&top)? {
        None => Change::Unchanged,
        Some(_) => without_member(file, &top, NAME),
    })
}

/// The program that the hook calls for each event of `Event::ALL`.
pub(super) fn programs(top: &Located) -> Result<[Option<Program>; 4], Reason> {
    let commands = hook(top)?.unwrap_or_default();
    Ok(Event::ALL.map(|event| {
        let (_, (_, text)) = commands.iter().find(|(one, _)| *one == event)?;
        Program::read(text)
    }))
}

/// The place and the text of the command for an event.
type Command<'t> = (Event, (&'t Located, &'t str));

/// The commands of the hook with the name of ours, or none when there is no such hook.
fn hook(top: &Located) -> Result<Option<Vec<Command<'_>>>, Reason> {
    let Some(hook) = top.get(NAME) else {
        return Ok(None);
    };
    let commands = EVENTS.map(|event| Some((event, command(hook.get(event.name())?)?)));
    let commands: Option<Vec<Command<'_>>> = commands.into_iter().collect();
    let has_no_more = hook
        .as_object()
        .is_some_and(|all| all.len() == EVENTS.len());
    let ours = commands.filter(|_| has_no_more);
    ours.map(Some).ok_or(Reason::SomebodysHook)
}

/// The command of the one handler of an event, if a version of `init` wrote it.
fn command(handlers: &Located) -> Option<(&Located, &str)> {
    let [handler] = handlers.as_array()? else {
        return None;
    };
    let command = handler.get("command")?;
    let text = command.as_str()?;
    let is_as_written = handler.as_object()?.len() == 3
        && handler.get("type")?.as_str()? == "command"
        && matches!(&handler.get("timeout")?.shape, Shape::Scalar(Json::Number(it)) if *it == TIMEOUT.to_string())
        && Agent::Antigravity.command(&Program::read(text)?) == text;
    is_as_written.then_some((command, text))
}
