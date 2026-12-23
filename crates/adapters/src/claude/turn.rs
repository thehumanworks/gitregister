//! One line of the conversation, as far as the reader looks at it.

use register_core::json::Json;

use crate::line::Members;

/// Who a line of the conversation is from.
pub(super) enum Speaker {
    User,
    Assistant,
}

/// A line of the conversation.
pub(super) struct Turn {
    pub speaker: Speaker,
    /// The members of the line itself.
    pub line: Members,
    /// The members of its message, without the content.
    pub message: Members,
    pub items: Vec<Item>,
}

impl Turn {
    /// The line with these members, if it is one of the conversation. In the file of a main session those of a sub-agent
    /// are not.
    pub fn of(mut line: Members, is_main: bool) -> Option<Turn> {
        let speaker = match line.text("type")?.as_str() {
            "user" => Speaker::User,
            "assistant" => Speaker::Assistant,
            _ => return None,
        };
        if is_main && line.is_true("isSidechain") {
            return None;
        }
        let mut message = line.object("message").unwrap_or_default();
        let items = items(message.take("content"));
        Some(Turn {
            speaker,
            line,
            message,
            items,
        })
    }

    /// The text of a prompt, if this user line is one: the program writes some of them itself.
    pub fn prompt(&mut self) -> Option<String> {
        if self.line.is_true("isMeta") || self.line.is_true("isCompactSummary") {
            return None;
        }
        text(&self.items)
    }
}

/// A part of what a message says. Thinking, images and items of unknown types are none.
pub(super) enum Item {
    Text(String),
    Call(Members),
    Result(Members),
}

/// The items of a content. A string is short for one text.
pub(super) fn items(content: Option<Json>) -> Vec<Item> {
    let item = |value| {
        let mut members = Members::of(value)?;
        match members.text("type")?.as_str() {
            "text" => Some(Item::Text(members.text("text")?)),
            "tool_use" => Some(Item::Call(members)),
            "tool_result" => Some(Item::Result(members)),
            _ => None,
        }
    };
    match content {
        Some(Json::String(text)) => vec![Item::Text(text)],
        Some(Json::Array(values)) => values.into_iter().filter_map(item).collect(),
        _ => Vec::new(),
    }
}

/// The texts among the items, joined with a line feed. `None` when there is none.
pub(super) fn text(items: &[Item]) -> Option<String> {
    let texts = items.iter().filter_map(|item| match item {
        Item::Text(text) => Some(text.as_str()),
        _ => None,
    });
    let texts: Vec<&str> = texts.collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

/// The first tool call among the items.
pub(super) fn first_call(items: Vec<Item>) -> Option<Members> {
    items.into_iter().find_map(|item| match item {
        Item::Call(call) => Some(call),
        _ => None,
    })
}
