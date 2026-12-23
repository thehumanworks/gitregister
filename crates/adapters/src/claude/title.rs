//! The title of a session: something that a person would recognise.

use register_core::record::derive_title;

use super::turn::Turn;
use crate::line::Members;

/// The titles that a file has. Each is a title already, so that a long text is not kept.
#[derive(Default)]
pub(super) struct Titles {
    /// The last one that a person gave.
    custom: Option<String>,
    /// The last one that the program made up.
    generated: Option<String>,
    /// The first prompt that a person typed.
    prompt: Option<String>,
}

impl Titles {
    /// Takes note of a line that states a title. A blank one takes back those before it.
    pub fn add_line(&mut self, line: &mut Members) {
        for (kind, key, title) in [
            ("custom-title", "customTitle", &mut self.custom),
            ("ai-title", "aiTitle", &mut self.generated),
        ] {
            if line.has_text("type", Some(kind))
                && let Some(text) = line.text(key)
            {
                *title = derive_title(&text);
            }
        }
    }

    /// Takes note of a user line. What a schedule sent, and what the program wrapped in a tag or marked as not typed, is a
    /// prompt but says nothing to a person.
    pub fn add_prompt(&mut self, turn: &mut Turn) {
        if self.prompt.is_none()
            && turn.line.text("scheduledTaskId").is_none()
            && !turn.line.is_true("textNotTyped")
            && let Some(text) = turn.prompt()
            && !text.trim_start().starts_with('<')
        {
            self.prompt = derive_title(&text);
        }
    }

    pub fn choose(self) -> Option<String> {
        self.custom.or(self.generated).or(self.prompt)
    }
}
