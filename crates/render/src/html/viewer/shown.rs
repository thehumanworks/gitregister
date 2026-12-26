//! What a page says of the transcript of a session. The decision and its words are those of [`crate::shown`].

use std::fmt::{self, Write};

use register_core::query::Standing;
use register_core::record::Manifest;

use super::{Page, time};
use crate::shown::{self, Shown, State};

/// What this clone holds of the snapshot of a session that a page shows.
pub type Content<'a> = shown::Content<&'a Manifest>;

/// How the pages name the program.
const PROGRAM: &str = "git register";

/// Writes whether there is a transcript, and if not, why.
pub(super) fn write_state(shown: &Shown<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    if let Standing::Purged { at } = shown.facts.standing {
        page.ours(State::Purged.as_str())?;
        page.ours(" at ")?;
        return time(at, page);
    }
    page.text(&shown.state().in_words(PROGRAM))
}
