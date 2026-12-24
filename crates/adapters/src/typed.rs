//! The first prompt that a person typed, as far as a capture keeps it.

use register_core::record::{Prompt, derive_prompt, derive_title};

/// What a prompt gives a manifest. A text can be megabytes long, so it is not kept.
#[derive(Clone)]
pub(crate) struct Typed {
    /// The title of a session that nobody named.
    pub title: String,
    pub prompt: Prompt,
}

impl Typed {
    /// None for a text of which nothing is left, and for what the program wrapped in a tag, which says nothing to a person.
    pub fn of(text: &str) -> Option<Typed> {
        let prompt = derive_prompt(text).filter(|prompt| !prompt.start().starts_with('<'))?;
        let title = derive_title(text)?;
        Some(Typed { title, prompt })
    }
}
