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

use register_adapters::{Kind, Moment};
use register_core::ids::Time;
use register_core::record::{SessionBody, Stats};

use super::page::{Directories, Page};
use crate::session::STARTED_BY;
use crate::shown::{Shown, UNKNOWN_CLASSES};
use crate::words::Words;

pub use commit::{Author, Commit, Commits, Known, Linked, commit_page, commits_page};
pub use session::{SessionPage, session_page};
pub use shown::Content;

/// The single stylesheet at `-/assets/viewer.css`, including the Blood fonts and their licence.
pub const STYLE: &str = concat!(
    "/*\n",
    include_str!("viewer/OFL.txt"),
    "*/\n",
    include_str!("viewer/blood.css"),
    include_str!("viewer/viewer.css"),
);

/// What a page says of the register beside what it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Register {
    /// How many events wait in the queue. The viewer only reads, so what they tell of is on no page.
    pub waiting: u64,
    /// Whether there are records of a class that this version does not know.
    pub has_unknown_classes: bool,
}

/// Writes everything up to the content of the page. `title` is untrusted text.
fn start(title: &str, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours(include_str!("viewer/start.html"))?;
    page.ours("<link rel=\"stylesheet\" href=\"")?;
    page.root()?;
    page.ours("-/assets/viewer.css\">\n<title>")?;
    page.text(title)?;
    page.ours("</title>\n</head>\n<body>\n<nav>")?;
    start_link("", &[], page)?;
    page.ours("<span></span>gitregister</a><span>Local · Read-only</span></nav>\n")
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
        page.ours("<p>")?;
        page.ours(UNKNOWN_CLASSES)?;
        page.ours("</p>\n")?;
    }
    page.ours("</footer>\n</body>\n</html>\n")
}

/// Writes a link to a page of the viewer, up to its text. `path` is below the first page,
/// and `parts` of the address follow it.
fn start_link(path: &'static str, parts: &[&str], page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("<a href=\"")?;
    page.root()?;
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

/// Writes which session started one, with a link to its page, when one did (REQ-CAPTURE-010).
fn parent(shown: &Shown<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    let Some(parent) = shown.parent() else {
        return Ok(());
    };
    start_fact(STARTED_BY, page)?;
    start_link("view/session/", &[parent.id().as_str()], page)?;
    page.line(parent.as_str())?;
    page.ours("</a>")?;
    end_fact(page)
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

/// Time between the first and last entry, including pauses.
fn elapsed(body: &SessionBody) -> Option<Words> {
    let seconds = body
        .ended()
        .seconds()
        .saturating_sub(body.started()?.seconds());
    Some(Words::duration(seconds.saturating_mul(1000)))
}

/// Counts and their labels in the same order as the log filters.
fn step_counts(stats: &Stats) -> [(Kind, u64, &'static str); 3] {
    [
        (Kind::Prompt, stats.prompts(), " prompt", " prompts"),
        (Kind::Tool, stats.tools(), " tool call", " tool calls"),
        (Kind::Response, stats.responses(), " response", " responses"),
    ]
    .map(|(kind, n, one, many)| (kind, n, if n == 1 { one } else { many }))
}
