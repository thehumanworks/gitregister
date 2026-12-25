//! The pages of the local viewer (ARCHITECTURE section 5.12).
//!
//! They hold no script and load nothing but [`STYLE`]. The filter, the search and the pages of a log are made here, from
//! the query of the request.

mod bound;
mod commit;
mod search;
mod session;
mod shown;

use std::fmt::{self, Write};

use register_adapters::Moment;
use register_core::ids::Time;

use super::page::Page;
use crate::words::Words;

pub use commit::{Commit, Commits, Known, Linked, commit_page, commits_page};
pub use session::{SessionPage, session_page};
pub use shown::Content;

/// The style sheet of the pages, which they ask for at `/-/assets/viewer.css`.
pub const STYLE: &str = include_str!("viewer/viewer.css");

/// What a page says of the register beside what it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Register {
    /// How many events wait in the queue. The viewer only reads, so what they tell of is on no page.
    pub waiting: u64,
    /// Whether there are records of a class that this version does not know.
    pub has_unknown_classes: bool,
}

/// How many digits of an ID stand for it.
const DIGITS: usize = 12;

/// Stands beside a commit or a session about which a newer version recorded something.
const NEWER_RECORDS: &str = "also recorded by a newer gitregister: update to see everything";

/// Writes everything up to the content of the page. `title` is untrusted text.
fn start(title: &str, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours(include_str!("viewer/start.html"))?;
    page.ours("<title>")?;
    page.text(title)?;
    page.ours("</title>\n</head>\n<body>\n<nav><a href=\"/\">Commits with sessions</a></nav>\n")
}

/// Writes what the page says of the register, and its end.
fn end(register: Register, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("<footer>\n")?;
    if register.waiting > 0 {
        page.ours("<p>")?;
        page.words(&Words::count(register.waiting))?;
        page.ours(if register.waiting == 1 {
            " event waits, and what it tells"
        } else {
            " events wait, and what they tell"
        })?;
        page.ours(" of is not on this page, because the viewer only reads. Run 'git register status' to see what waits.</p>\n")?;
    }
    if register.has_unknown_classes {
        page.ours("<p>The register has records of a kind that only a newer gitregister knows, so this may be incomplete: update to see everything.</p>\n")?;
    }
    page.ours("</footer>\n</body>\n</html>\n")
}

/// Writes a link to a page of the viewer, up to its text. `parts` of the address follow `path`.
fn start_link(path: &'static str, parts: &[&str], page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("<a href=\"")?;
    page.ours(path)?;
    for part in parts {
        attribute(part, page)?;
    }
    page.ours("\">")
}

/// Writes untrusted text inside the quotes of an attribute.
fn attribute(text: &str, page: &mut Page<'_, impl Write>) -> fmt::Result {
    for (index, part) in text.split('"').enumerate() {
        if index > 0 {
            page.ours("&quot;")?;
        }
        page.text(part)?;
    }
    Ok(())
}

/// Writes the name of a fact and starts what it says.
fn start_fact(name: &'static str, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("<div><dt>")?;
    page.ours(name)?;
    page.ours("</dt><dd>")
}

fn end_fact(page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("</dd></div>\n")
}

/// Writes the time of a record.
fn time(time: Time, page: &mut Page<'_, impl Write>) -> fmt::Result {
    match Moment::from_seconds(time.seconds()) {
        Some(moment) => self::moment(moment, page),
        None => Ok(()),
    }
}

fn moment(moment: Moment, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("<time datetime=\"")?;
    page.words(&Words::rfc3339(moment))?;
    page.ours("\">")?;
    page.words(&Words::time(moment))?;
    page.ours("</time>")
}

fn count(number: usize) -> Words {
    Words::count(u64::try_from(number).unwrap_or(u64::MAX))
}

/// The first digits of an ID.
fn short(id: &str) -> &str {
    id.get(..DIGITS).unwrap_or(id)
}
