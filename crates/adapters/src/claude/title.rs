//! The title of a session, something that a person would recognise, and its first prompt.

use register_core::record::{Prompt, derive_title};

use super::turn::Turn;
use crate::line::Members;
use crate::typed::Typed;

/// The titles that a file has. Each is a title already, so that a long text is not kept.
#[derive(Default)]
pub(super) struct Titles {
    /// The last one that a person gave.
    custom: Option<String>,
    /// The last one that the program made up.
    generated: Option<String>,
    /// The first prompt that a person typed.
    typed: Option<Typed>,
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

    /// Takes note of a user line. What a schedule sent, and what the program marked as not typed, is a prompt but says
    /// nothing to a person.
    pub fn add_prompt(&mut self, turn: &mut Turn) {
        if self.typed.is_none()
            && turn.line.text("scheduledTaskId").is_none()
            && !turn.line.is_true("textNotTyped")
            && let Some(text) = turn.prompt()
        {
            self.typed = Typed::of(&text);
        }
    }

    /// The title, and the first prompt also when that is not the title.
    pub fn choose(self) -> (Option<String>, Option<Prompt>) {
        let (title, prompt) = self.typed.map(|one| (one.title, one.prompt)).unzip();
        (self.custom.or(self.generated).or(title), prompt)
    }
}
