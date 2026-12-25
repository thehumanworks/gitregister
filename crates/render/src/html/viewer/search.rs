//! The search in a log: where the matches are, and which page to show.

use std::fmt::{self, Write};
use std::num::NonZeroUsize;

use register_adapters::Entry;
use register_core::http::View;

use super::super::Texts;
use super::Page;
use super::bound::Bounded;
use crate::visible::{Piece, blank_word, pieces};
use crate::words::Words;

/// The most entries on a page.
const ENTRIES_A_PAGE: usize = 200;

/// The most text of entries on a page, in bytes. It is more than one entry can have.
const PAGE_BYTES: usize = 2 * 1024 * 1024;

/// The most matches of a search. What is found after them is not counted and marked on no page.
pub(super) const MOST_MATCHES: usize = 10_000;

/// Writes the texts of entries with the matches marked.
///
/// A text is searched as the page shows it, so a character that stands there as `\u{…}` is found by these characters. The
/// words that stand for a text that shows nothing are ours, and no matches.
pub(super) struct Marks {
    /// What to find, in small letters, if anything is.
    needle: Option<String>,
    /// The number of the last match, from 1.
    number: usize,
    /// The last number that a match can have.
    last: usize,
    active: Option<usize>,
}

impl Marks {
    /// Marks what `find` says, from the match after `before`.
    pub fn new(find: Option<&str>, before: usize, active: Option<usize>) -> Marks {
        Marks {
            needle: find.map(|text| shown(text).to_ascii_lowercase()),
            number: before,
            last: MOST_MATCHES,
            active,
        }
    }

    fn marked(&mut self, text: &str, page: &mut Page<'_, impl Write>) -> fmt::Result {
        let text = shown(text);
        // Small and capital ASCII letters have the same length, so a place in one text is that place in the other.
        let small = text.to_ascii_lowercase();
        let mut written = 0;
        let needle = self.needle.as_deref().unwrap_or_default();
        for (start, _) in small.match_indices(needle) {
            if self.number >= self.last {
                break;
            }
            self.number = self.number.saturating_add(1);
            let end = start.saturating_add(needle.len());
            page.text(text.get(written..start).unwrap_or_default())?;
            page.ours(if self.active == Some(self.number) {
                "<mark class=\"active\" id=\"match\">"
            } else {
                "<mark>"
            })?;
            page.text(text.get(start..end).unwrap_or_default())?;
            page.ours("</mark>")?;
            written = end;
        }
        page.text(text.get(written..).unwrap_or_default())
    }
}

impl Texts for Marks {
    fn line(&mut self, text: &str, page: &mut Page<'_, impl Write>) -> fmt::Result {
        if self.needle.is_none() || blank_word(text).is_some() {
            return page.line(text);
        }
        page.ours("<code dir=\"auto\">")?;
        self.marked(text, page)?;
        page.ours("</code>")
    }

    fn block(&mut self, text: &str, page: &mut Page<'_, impl Write>) -> fmt::Result {
        if self.needle.is_none() || text.is_empty() {
            return page.block(text);
        }
        page.ours("<pre dir=\"auto\">\n")?;
        self.marked(text, page)?;
        page.ours("</pre>\n")
    }

    fn is_open(&self, text: &str) -> bool {
        let is_found = |needle: &str| shown(text).to_ascii_lowercase().contains(needle);
        self.number < self.last && self.needle.as_deref().is_some_and(is_found)
    }
}

/// `text` with the characters that the page shows for it.
fn shown(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for piece in pieces(text) {
        match piece {
            Piece::Text(text) => shown.push_str(text),
            Piece::LineFeed => shown.push('\n'),
            Piece::Tab => shown.push('\t'),
            Piece::Hidden(c) => shown.extend(c.escape_unicode()),
        }
    }
    shown
}

/// How many entries and matches a log has.
#[derive(Debug, Default)]
pub(super) struct Survey {
    pub entries: usize,
    /// How many entries are shown in part. What is left out of them is not searched.
    pub cut_entries: usize,
    /// Whether there are more matches than are counted.
    pub is_cut: bool,
    pages: Vec<Extent>,
}

/// What is on a page.
#[derive(Debug, Clone, Copy, Default)]
struct Extent {
    /// The number of entries on the pages before it.
    before: usize,
    entries: usize,
    bytes: usize,
    /// How many matches it has, of those that are counted.
    matches: usize,
}

impl Extent {
    fn has_room_for(&self, entry: &Bounded) -> bool {
        self.entries < ENTRIES_A_PAGE && self.bytes.saturating_add(entry.bytes) <= PAGE_BYTES
    }
}

/// The page to show, and where the search stands on it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Place {
    /// From 1.
    pub page: NonZeroUsize,
    pub pages: usize,
    /// The number of entries on the pages before it.
    pub entries_before: usize,
    pub entries: usize,
    /// The number of matches on the pages before it.
    pub before: usize,
    /// The number of the active match. None when the page was chosen and has no match.
    pub active: Option<usize>,
    pub matches: usize,
}

impl Survey {
    /// Counts the entries, and the matches in them. They are found by writing the entries to nowhere, so that they are the
    /// ones that are marked when the entries are written to the page.
    pub fn of(
        entries: impl Iterator<Item = Entry>,
        find: Option<&str>,
    ) -> Result<Survey, fmt::Error> {
        let mut survey = Survey::default();
        let number = Words::fixed("");
        let mut marks = Marks::new(find, 0, None);
        // One more than is counted tells whether there are more.
        marks.last = MOST_MATCHES.saturating_add(1);
        for entry in entries {
            let entry = Bounded::new(entry);
            let mut extent = match survey.pages.pop() {
                Some(last) if last.has_room_for(&entry) => last,
                full => {
                    survey.pages.extend(full);
                    Extent {
                        before: survey.entries,
                        ..Extent::default()
                    }
                }
            };
            survey.entries = survey.entries.saturating_add(1);
            survey.cut_entries = survey
                .cut_entries
                .saturating_add(usize::from(entry.is_cut()));
            extent.entries = extent.entries.saturating_add(1);
            extent.bytes = extent.bytes.saturating_add(entry.bytes);
            survey.pages.push(extent);
            if find.is_none() {
                continue;
            }
            // What follows can add nothing to the count.
            if marks.number > MOST_MATCHES {
                continue;
            }
            let before = marks.number;
            entry.write(&number, &mut marks, &mut Page::new(&mut Nowhere))?;
            let found = marks.number.min(MOST_MATCHES).saturating_sub(before);
            if let Some(extent) = survey.pages.last_mut() {
                extent.matches = found.saturating_add(extent.matches);
            }
        }
        survey.is_cut = marks.number > MOST_MATCHES;
        Ok(survey)
    }

    /// Where the view leads. A number that is too large is the last one, because a log can have become another since its
    /// page was made.
    ///
    /// The active match decides the page. It is the one that was asked for, or else the first; when only a page was asked for,
    /// it is the first on that page, so that a reader can go through the pages while a search is on.
    pub fn place(&self, view: &View) -> Place {
        let pages = self.pages.len().max(1);
        let matches: usize = self.pages.iter().map(|page| page.matches).sum();
        let page = match (view.at(), view.page()) {
            (Some(at), _) if matches > 0 => self.page_of(at.get().min(matches)),
            (None, None) if matches > 0 => self.page_of(1),
            (_, Some(page)) => page.get().min(pages),
            (_, None) => 1,
        };
        let index = page.saturating_sub(1);
        let on_pages_before = self.pages.iter().take(index);
        let before: usize = on_pages_before.map(|page| page.matches).sum();
        let first = before.saturating_add(1);
        let extent = self.pages.get(index).copied().unwrap_or_default();
        let active = match view.at() {
            Some(at) => at.get().min(matches),
            None => first,
        };
        Place {
            page: NonZeroUsize::new(page).unwrap_or(NonZeroUsize::MIN),
            pages,
            entries_before: extent.before,
            entries: extent.entries,
            before,
            active: (extent.matches > 0).then_some(active),
            matches,
        }
    }

    /// The page, from 1, that has the match with this number.
    fn page_of(&self, number: usize) -> usize {
        let mut seen: usize = 0;
        let is_before = |page: &&Extent| {
            seen = seen.saturating_add(page.matches);
            seen < number
        };
        let before = self.pages.iter().take_while(is_before).count();
        before.saturating_add(1)
    }
}

impl Place {
    /// The number of the match before the active one, or before the page.
    pub fn match_before(&self) -> Option<NonZeroUsize> {
        let number = self
            .active
            .map_or(self.before, |active| active.saturating_sub(1));
        NonZeroUsize::new(number)
    }

    /// The number of the match after the active one, or after the page.
    pub fn match_after(&self) -> Option<NonZeroUsize> {
        let number = self.active.unwrap_or(self.before).saturating_add(1);
        NonZeroUsize::new(number).filter(|number| number.get() <= self.matches)
    }

    pub fn page_before(&self) -> Option<NonZeroUsize> {
        NonZeroUsize::new(self.page.get().saturating_sub(1))
    }

    pub fn page_after(&self) -> Option<NonZeroUsize> {
        let page = self.page.saturating_add(1);
        (page.get() <= self.pages).then_some(page)
    }
}

/// Takes what is written and forgets it.
struct Nowhere;

impl Write for Nowhere {
    fn write_str(&mut self, _: &str) -> fmt::Result {
        Ok(())
    }
}
