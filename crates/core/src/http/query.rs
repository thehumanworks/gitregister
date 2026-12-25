//! What the query of a page asks for, and the query that asks for it.

use std::fmt;
use std::num::NonZeroUsize;

use super::Refusal;
use super::read::once;
use crate::ids::CommitId;

/// The words for the kinds of entries, in the order in which they are written.
const KINDS: [&str; 3] = ["prompt", "tool", "response"];

/// The longest text to find, in characters.
const MAX_FIND_CHARS: usize = 200;

// What the values of a view have to be.
const KIND: &str = "'kind' is prompt, tool or response, each in its own 'kind='";
const FIND: &str = "'find' stands once and is a text of at most 200 characters";
const ESCAPED: &str = "'find' has a character that the page shows as an escape such as \\u{202e}, so type the escape as it is shown";
const AT: &str = "'at' stands once and is the number of a match, from 1";
const PAGE: &str = "'page' stands once and is the number of a page, from 1";

/// What to show of a session. Nothing in it means every kind, no search, and the first page.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct View {
    kinds: Vec<&'static str>,
    find: Option<String>,
    at: Option<NonZeroUsize>,
    page: Option<NonZeroUsize>,
}

impl View {
    /// The view that a query asks for.
    pub fn parse(query: &str) -> Result<View, Refusal> {
        let mut asked = [false; KINDS.len()];
        let mut view = View::default();
        for (key, value) in pairs(query) {
            let taken = match key.as_slice() {
                b"kind" => kind(value, &mut asked).ok_or(KIND),
                b"find" => found(value).and_then(|text| once(&mut view.find, text).ok_or(FIND)),
                b"at" => number(value)
                    .and_then(|at| once(&mut view.at, at))
                    .ok_or(AT),
                b"page" => number(value)
                    .and_then(|page| once(&mut view.page, page))
                    .ok_or(PAGE),
                _ => continue,
            };
            taken.map_err(Refusal::Value)?;
        }
        if asked.contains(&false) {
            let asked = KINDS.into_iter().zip(asked);
            view.kinds = asked
                .filter_map(|(kind, is_asked)| is_asked.then_some(kind))
                .collect();
        }
        Ok(view)
    }

    /// Those of `KINDS` that are shown, or none when all are.
    pub fn kinds(&self) -> &[&'static str] {
        &self.kinds
    }

    /// The text to find.
    pub fn find(&self) -> Option<&str> {
        self.find.as_deref()
    }

    /// The number of the active match.
    pub fn at(&self) -> Option<NonZeroUsize> {
        self.at
    }

    /// The number of the page.
    pub fn page(&self) -> Option<NonZeroUsize> {
        self.page
    }

    /// The same filter and search, at another match.
    pub fn at_match(&self, number: NonZeroUsize) -> View {
        View {
            at: Some(number),
            page: None,
            ..self.clone()
        }
    }

    /// The same filter and search, on another page.
    pub fn on_page(&self, number: NonZeroUsize) -> View {
        View {
            at: None,
            page: Some(number),
            ..self.clone()
        }
    }

    /// The query that asks for this view.
    pub fn to_query(&self) -> String {
        let kinds = self.kinds.iter().map(|kind| format!("kind={kind}"));
        let find = self.find.as_ref();
        let rest = [
            find.map(|text| format!("find={}", percent_encoded(text.as_bytes()))),
            self.at.map(|at| format!("at={at}")),
            self.page.map(|page| format!("page={page}")),
        ];
        let parts: Vec<String> = kinds.chain(rest.into_iter().flatten()).collect();
        parts.join("&")
    }
}

/// The length of the text to find, which can be a text of a transcript.
impl fmt::Debug for View {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("View")
            .field("kinds", &self.kinds)
            .field("find", &self.find.as_ref().map(String::len))
            .field("at", &self.at)
            .field("page", &self.page)
            .finish()
    }
}

/// Which commits to list. Nothing in it means those of `HEAD` that have sessions, from the newest.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct List {
    rev: Option<Vec<u8>>,
    after: Option<CommitId>,
    all: bool,
}

impl List {
    /// The list that a query asks for.
    pub fn parse(query: &str) -> Result<List, Refusal> {
        let mut list = List::default();
        let mut all = None;
        for (key, value) in pairs(query) {
            let taken = match key.as_slice() {
                // No argument of a program can have a NUL.
                b"rev" => value
                    .filter(|rev| !rev.contains(&0))
                    .and_then(|rev| once(&mut list.rev, rev)),
                b"after" => commit(value).and_then(|after| once(&mut list.after, after)),
                b"all" => value
                    .filter(|value| value == b"1")
                    .and_then(|_| once(&mut all, true)),
                _ => continue,
            };
            taken.ok_or(match key.as_slice() {
                b"rev" => Refusal::Value("'rev' stands once and names a revision"),
                b"after" => Refusal::Value("'after' stands once and is a whole commit ID"),
                _ => Refusal::Value("'all' stands once and is 1"),
            })?;
        }
        list.all = all.is_some();
        Ok(list)
    }

    /// The name of the revision to start from, as it was given. Nobody has looked at it yet.
    pub fn rev(&self) -> Option<&[u8]> {
        self.rev.as_deref()
    }

    /// The commit after which the page begins.
    pub fn after(&self) -> Option<&CommitId> {
        self.after.as_ref()
    }

    /// Whether commits without sessions are listed too.
    pub fn all(&self) -> bool {
        self.all
    }

    /// The same list, from the commit after this one.
    pub fn after_commit(&self, commit: &CommitId) -> List {
        List {
            after: Some(commit.clone()),
            ..self.clone()
        }
    }

    /// The same list from its beginning.
    pub fn from_start(&self) -> List {
        List {
            after: None,
            ..self.clone()
        }
    }

    /// The list from its beginning, with or without the commits that have no session.
    pub fn with_all(&self, all: bool) -> List {
        List {
            all,
            ..self.from_start()
        }
    }

    /// The query that asks for this list.
    pub fn to_query(&self) -> String {
        let rev = self.rev.as_ref();
        let after = self.after.as_ref();
        let parts = [
            rev.map(|rev| format!("rev={}", percent_encoded(rev))),
            after.map(|after| format!("after={}", after.as_str())),
            self.all.then(|| "all=1".to_string()),
        ];
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        parts.join("&")
    }
}

/// The length of the name, which can be that of a private branch.
impl fmt::Debug for List {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("List")
            .field("rev", &self.rev.as_ref().map(Vec::len))
            .field("after", &self.after)
            .field("all", &self.all)
            .finish()
    }
}

/// The keys of a query with their values, both decoded. A value is none when it cannot be decoded. A key without a value
/// is left out, because that is what a form sends for a field that nobody filled in.
fn pairs(query: &str) -> impl Iterator<Item = (Vec<u8>, Option<Vec<u8>>)> {
    query.split('&').filter_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        if value.is_empty() {
            return None;
        }
        Some((decoded(key)?, decoded(value)))
    })
}

/// Notes that a kind was asked for, if there is such a kind.
fn kind(word: Option<Vec<u8>>, asked: &mut [bool; KINDS.len()]) -> Option<()> {
    let word = word?;
    let mut kinds = KINDS.iter().zip(asked);
    let (_, is_asked) = kinds.find(|(kind, _)| kind.as_bytes() == word)?;
    *is_asked = true;
    Some(())
}

/// The text to find, or what it has to be.
fn found(value: Option<Vec<u8>>) -> Result<String, &'static str> {
    let text = value.and_then(|value| String::from_utf8(value).ok());
    let text = text.filter(|text| text.chars().count() <= MAX_FIND_CHARS);
    let text = text.ok_or(FIND)?;
    if text.contains(is_shown_as_escape) {
        return Err(ESCAPED);
    }
    Ok(text)
}

/// True for the characters that a page shows as `\u{…}`, and that a search in what it shows cannot find. The pages are made
/// in the crate `render`, whose tests compare the two for every character.
fn is_shown_as_escape(c: char) -> bool {
    matches!(
        c,
        '\0'..='\u{8}'
            | '\u{b}'
            | '\u{c}'
            | '\u{e}'..='\u{1f}'
            | '\u{7f}'..='\u{9f}'
            | '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}'
    )
}

/// The number that ASCII digits write, if it is not zero and fits.
fn number(value: Option<Vec<u8>>) -> Option<NonZeroUsize> {
    // `parse` alone would also take a sign.
    let value = value.filter(|value| value.iter().all(u8::is_ascii_digit))?;
    str::from_utf8(&value).ok()?.parse().ok()
}

fn commit(value: Option<Vec<u8>>) -> Option<CommitId> {
    CommitId::new(str::from_utf8(&value?).ok()?)
}

/// `text` with each `%` and two hex digits as the byte that they stand for, or none when one is not whole. A
/// form writes a space as `+`, and no path of the viewer has either.
pub(super) fn decoded(text: &str) -> Option<Vec<u8>> {
    let mut bytes = text.bytes();
    let mut decoded = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        decoded.push(match byte {
            b'%' => {
                let (high, low) = (hex_digit(bytes.next()?)?, hex_digit(bytes.next()?)?);
                high.saturating_mul(16).saturating_add(low)
            }
            b'+' => b' ',
            _ => byte,
        });
    }
    Some(decoded)
}

fn hex_digit(byte: u8) -> Option<u8> {
    u8::try_from(char::from(byte).to_digit(16)?).ok()
}

/// `bytes` as a part of a URL that `decoded` gives back. It has letters, digits and `-._~%`
/// only.
fn percent_encoded(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len());
    for byte in bytes {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(byte) {
            encoded.push(char::from(*byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}
