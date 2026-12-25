//! Removing the handlers of `init` from an agent's file, and what is empty because of that.

use super::layout::{WAS_EMPTY, elements, gap};
use super::{Edit, Reason, apply, events, is_ours, read};
use crate::install::Change;
use crate::json::Located;

/// `remove` for a file that has the events under `key`, or at the top.
pub(super) fn remove_at(file: &[u8], key: Option<&str>) -> Result<Change, Reason> {
    let top = read(file)?;
    let Some(hooks) = events(&top, key)? else {
        return Ok(Change::Unchanged);
    };
    let members = hooks.as_object().unwrap_or_default().iter();
    let events = members.map(|event| without_ours(file, &event.value));
    let mut fate = thin(file, hooks, events.collect());
    if let Some(key) = key {
        let mut of_hooks = Some(fate);
        let members = top.as_object().unwrap_or_default().iter();
        let fates = members.map(|member| {
            let own = of_hooks.take_if(|_| member.key == key);
            own.unwrap_or(Fate::Stays(Vec::new()))
        });
        fate = thin(file, &top, fates.collect());
    }
    Ok(left(file, &top, fate))
}

/// The file without the members `name` of the object `top` that it holds.
pub(super) fn without_member(file: &[u8], top: &Located, name: &str) -> Change {
    let members = top.as_object().unwrap_or_default().iter();
    let fates = members.map(|member| match member.key == name {
        true => Fate::Goes,
        false => Fate::Stays(Vec::new()),
    });
    left(file, top, thin(file, top, fates.collect()))
}

/// What is left of the file when its top value has this fate.
fn left(file: &[u8], top: &Located, fate: Fate) -> Change {
    let edits = match fate {
        Fate::Stays(edits) => edits,
        // The top value itself stays.
        Fate::Goes => vec![cut(top.start.saturating_add(1), top.end.saturating_sub(1))],
    };
    if edits.is_empty() {
        Change::Unchanged
    } else {
        Change::Write(apply(file, &edits))
    }
}

/// The places and the texts of the commands of the handlers in the groups of an event.
pub(super) fn commands(groups: &Located) -> impl Iterator<Item = (&Located, &str)> {
    let groups = groups.as_array().unwrap_or_default().iter();
    let handlers = groups.flat_map(|group| handlers(group).unwrap_or_default());
    handlers.filter_map(command)
}

/// The handlers of a group.
fn handlers(group: &Located) -> Option<&[Located]> {
    group.get("hooks")?.as_array()
}

/// The place and the text of the command of a handler.
fn command(handler: &Located) -> Option<(&Located, &str)> {
    let command = handler.get("command")?;
    Some((command, command.as_str()?))
}

/// What happens to an element of a container.
enum Fate {
    /// It stays, with these edits inside.
    Stays(Vec<Edit>),
    Goes,
}

/// The fate of the value of an event.
fn without_ours(file: &[u8], groups: &Located) -> Fate {
    let fates = groups.as_array().unwrap_or_default().iter().map(|group| {
        let Some(handlers) = handlers(group) else {
            return Fate::Stays(Vec::new());
        };
        let fates = handlers.iter().map(|handler| {
            if command(handler).is_some_and(|(_, text)| is_ours(text)) {
                Fate::Goes
            } else {
                Fate::Stays(Vec::new())
            }
        });
        let list = group.get("hooks").unwrap_or(group);
        without(list, fates.collect())
    });
    let fates = fates.collect();
    thin(file, groups, fates)
}

/// The fate of a container that may have been empty when `init` found it: then it is empty again.
fn thin(file: &[u8], container: &Located, fates: Vec<Fate>) -> Fate {
    match (without(container, fates), elements(container).last()) {
        (Fate::Goes, Some((_, end))) if gap(file, container) == Some(WAS_EMPTY) => {
            Fate::Stays(vec![cut(container.start.saturating_add(1), *end)])
        }
        (fate, _) => fate,
    }
}

/// The fate of a container whose elements have these fates: it goes if it had elements and all of them go.
fn without(container: &Located, fates: Vec<Fate>) -> Fate {
    let places = elements(container);
    let mut edits = Vec::new();
    // The start of the elements that go and have none before them that stays, and the end of the last element.
    let mut first_start = None;
    let mut last_end = None;
    for ((start, end), fate) in places.into_iter().zip(fates) {
        match (fate, last_end) {
            // An element goes with the comma before it.
            (Fate::Goes, Some(last_end)) if first_start.is_none() => {
                edits.push(cut(last_end, end));
            }
            (Fate::Goes, _) => {
                first_start = first_start.or(Some(start));
            }
            // Those at the front go with the comma after them.
            (Fate::Stays(inside), _) => {
                edits.extend(first_start.take().map(|first| cut(first, start)));
                edits.extend(inside);
            }
        }
        last_end = Some(end);
    }
    if first_start.is_some() {
        Fate::Goes
    } else {
        Fate::Stays(edits)
    }
}

fn cut(start: usize, end: usize) -> Edit {
    let text = String::new();
    Edit { start, end, text }
}
