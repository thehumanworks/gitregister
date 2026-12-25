//! How the text of a file is laid out, and new text in the same way.

use super::Event;
use crate::json::{Located, Shape, write_string};

/// What a container that `init` found empty has before the first thing that `init` puts into it. A container that
/// `init` makes itself never has it, so the removal can tell which of the two it empties: only the second goes too.
///
/// A program that writes the file again may lose this sign. Then an empty container of the user goes with the hooks,
/// which changes nothing for the agent.
pub(super) const WAS_EMPTY: &str = " ";

/// How the elements of a container are laid out. In the text of one line all three parts are empty.
#[derive(Debug, Clone)]
pub(super) struct Layout {
    /// What ends a line.
    line_end: &'static str,
    /// What an element's line begins with.
    indent: String,
    /// What a line inside an element has more.
    step: String,
}

impl Layout {
    /// The layout around the top value.
    pub fn top() -> Layout {
        Layout {
            line_end: "\n",
            indent: String::new(),
            step: "  ".to_string(),
        }
    }

    fn one_line() -> Layout {
        Layout {
            line_end: "",
            indent: String::new(),
            step: String::new(),
        }
    }

    /// The layout of the elements of `container`, which is itself an element, or in one, of a container with this
    /// layout.
    pub fn inside(&self, text: &[u8], container: &Located) -> Layout {
        let base = line_indent(text, container.start);
        let step = if self.step.is_empty() {
            "  ".to_string()
        } else {
            self.step.clone()
        };
        let Some(gap) = gap(text, container) else {
            if self.line_end.is_empty() {
                return Layout::one_line();
            }
            return Layout {
                line_end: self.line_end,
                indent: format!("{base}{step}"),
                step,
            };
        };
        let Some((before, indent)) = gap.rsplit_once('\n') else {
            return Layout::one_line();
        };
        let own_step = indent.strip_prefix(&base).filter(|step| !step.is_empty());
        Layout {
            line_end: if before.ends_with('\r') { "\r\n" } else { "\n" },
            indent: indent.to_string(),
            step: own_step.map_or(step, str::to_string),
        }
    }

    /// The layout one level further in.
    fn deeper(&self) -> Layout {
        Layout {
            indent: format!("{}{}", self.indent, self.step),
            ..self.clone()
        }
    }

    /// The start of a line for an element.
    pub fn line(&self) -> String {
        format!("{}{}", self.line_end, self.indent)
    }

    /// `elements` between two brackets, for a container that is an element with this layout. Each is written with the
    /// layout that it is given.
    fn container(&self, brackets: [char; 2], elements: &[&dyn Fn(&Layout) -> String]) -> String {
        let [open, close] = brackets;
        let inner = self.deeper();
        let line = inner.line();
        let elements: Vec<String> = elements
            .iter()
            .map(|element| format!("{line}{}", element(&inner)))
            .collect();
        format!("{open}{}{}{close}", elements.join(","), self.line())
    }

    /// A handler that runs `command` and has this many seconds, or those that the agent gives any.
    fn handler(&self, command: &str, timeout: Option<u64>) -> String {
        let mut quoted = String::new();
        write_string(command, &mut quoted);
        let kind = |_: &Layout| "\"type\": \"command\"".to_string();
        let command = |_: &Layout| format!("\"command\": {quoted}");
        let timeout = timeout.map(|seconds| move |_: &Layout| format!("\"timeout\": {seconds}"));
        let mut members: Vec<&dyn Fn(&Layout) -> String> = vec![&kind, &command];
        members.extend(timeout.iter().map(|one| one as &dyn Fn(&Layout) -> String));
        self.container(['{', '}'], &members)
    }

    /// The member `name` with these events, each with one handler.
    pub fn named(&self, name: &str, events: &[Event], command: &str, timeout: u64) -> String {
        let event = |event: Event| {
            move |layout: &Layout| {
                let handler = |layout: &Layout| layout.handler(command, Some(timeout));
                let handlers = layout.container(['[', ']'], &[&handler]);
                format!("\"{}\": {handlers}", event.name())
            }
        };
        let events: Vec<_> = events.iter().copied().map(event).collect();
        let events = events.iter().map(|one| one as &dyn Fn(&Layout) -> String);
        let events: Vec<_> = events.collect();
        format!("\"{name}\": {}", self.container(['{', '}'], &events))
    }

    /// A group with one handler that runs `command`.
    pub fn group(&self, command: &str) -> String {
        let handler = |layout: &Layout| layout.handler(command, None);
        let hooks =
            |layout: &Layout| format!("\"hooks\": {}", layout.container(['[', ']'], &[&handler]));
        self.container(['{', '}'], &[&hooks])
    }

    /// The member for `event` with one group.
    pub fn event(&self, event: Event, command: &str) -> String {
        let group = |layout: &Layout| layout.group(command);
        let groups = self.container(['[', ']'], &[&group]);
        format!("\"{}\": {groups}", event.name())
    }

    /// The member `key` with all events.
    pub fn hooks(&self, key: &str, command: &str) -> String {
        let events = Event::ALL.map(|event| move |layout: &Layout| layout.event(event, command));
        let events = events
            .each_ref()
            .map(|event| event as &dyn Fn(&Layout) -> String);
        format!("\"{key}\": {}", self.container(['{', '}'], &events))
    }
}

/// The places of the elements of a container: of the items, or of the members with their keys.
pub(super) fn elements(container: &Located) -> Vec<(usize, usize)> {
    match &container.shape {
        Shape::Scalar(_) => Vec::new(),
        Shape::Array(items) => items.iter().map(|item| (item.start, item.end)).collect(),
        Shape::Object(members) => {
            let members = members.iter();
            members.map(|one| (one.start, one.value.end)).collect()
        }
    }
}

/// What stands between the opening bracket of a container and its first element, if it has one.
pub(super) fn gap<'t>(text: &'t [u8], container: &Located) -> Option<&'t str> {
    let (first, _) = *elements(container).first()?;
    let gap = text.get(container.start.saturating_add(1)..first)?;
    str::from_utf8(gap).ok()
}

/// The blanks at the start of the line that has the byte at `at`.
fn line_indent(text: &[u8], at: usize) -> String {
    let before = text.get(..at).unwrap_or_default();
    let line = before.rsplit(|byte| *byte == b'\n').next();
    let blanks = line.unwrap_or_default().iter().copied();
    let blanks = blanks.take_while(|byte| matches!(byte, b' ' | b'\t'));
    blanks.map(char::from).collect()
}
