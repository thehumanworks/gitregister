//! What a command gives back, and the one place that prints it.

use std::fmt::{self, Write as _};
use std::io::{self, ErrorKind, Write};

use register_adapters::{Entry, write_filtered_view};
use register_core::json::Json;
use register_render::terminal::{self, JsonText, Safe};
use register_render::{Kinds, Session, html, markdown};

/// The exit statuses (ARCHITECTURE section 7.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The command did what was asked, or the answer is yes.
    Done = 0,
    /// The command ran and the answer is no.
    No = 1,
    /// The command could not do it.
    Failed = 2,
}

/// The forms in which a session is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Text { has_colour: bool },
    Markdown,
    Html,
    Json,
}

/// A page that can be too long to be held whole: a function that writes it.
pub type Page = Box<dyn FnOnce(&mut Sheet<'_>) -> fmt::Result>;

/// The result of a command. Commands do not print: they give this back.
pub struct Answer {
    /// The lines of the text form.
    pub lines: Vec<Safe>,
    /// The members of the JSON form, for a command that has one.
    pub json: Vec<(String, Json)>,
    /// What is written instead of the lines and the JSON, for a command that has a page in the form that was asked for.
    pub page: Option<Page>,
    /// What the reader has to know before the first line of the answer, because it is not what was asked for. It goes to standard
    /// error, before anything is printed.
    pub warning: Option<String>,
    /// What the reader should know beside an answer that is right. It goes to standard error.
    pub notes: Vec<String>,
    /// What Git or a remote said, a line each. It goes to standard error after everything else, and to no other place.
    pub git: Vec<String>,
    /// What the command could not do, although the rest of the answer is right. It ends with what to do next.
    pub problem: Option<String>,
    pub status: Status,
}

impl Answer {
    /// The answer of a command that did what was asked.
    pub fn done(lines: Vec<Safe>) -> Answer {
        Answer {
            lines,
            json: Vec::new(),
            page: None,
            warning: None,
            notes: Vec::new(),
            git: Vec::new(),
            problem: None,
            status: Status::Done,
        }
    }

    /// The answer of a command that has nothing but a failure to report.
    pub fn failed(problem: String) -> Answer {
        Answer {
            lines: Vec::new(),
            json: Vec::new(),
            page: None,
            warning: None,
            notes: Vec::new(),
            git: Vec::new(),
            problem: Some(problem),
            status: Status::Failed,
        }
    }
}

/// A JSON object with these members in this order.
pub fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    let members = members.map(|(name, value)| (name.to_string(), value));
    Json::Object(members.into())
}

/// A JSON number.
pub fn integer(number: u64) -> Json {
    Json::Number(number.to_string())
}

/// Prints an answer as text or as one JSON document, and gives the exit status of the program. A reader that has gone
/// ends the program quietly, and turns no failure into a success.
pub fn print(mut answer: Answer, as_json: bool, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let mut error = None;
    if as_json {
        if let Some(problem) = &answer.problem {
            let problem = Json::String(problem.clone());
            error = Some(Safe::json(&problem));
            answer.json.push(("error".to_string(), problem));
        }
        answer.lines = vec![Safe::json(&Json::Object(answer.json))];
    }
    let message = |message: &String| Safe::escape(&format!("gitregister: {message}"));
    // When standard error is closed, the exit status still tells.
    let _ = write_lines(&Vec::from_iter(answer.warning.iter().map(message)), err);
    let written = match answer.page {
        Some(page) => write_page(page, error, out),
        None => write_lines(&answer.lines, out),
    };
    match written {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => {
            if answer.status == Status::Done {
                return Status::Done as u8;
            }
        }
        Err(error) => {
            let problem = format!(
                "cannot write the output: {}. Check the place that it goes to, and run the command again.",
                error.kind()
            );
            answer.problem.get_or_insert(problem);
            answer.status = Status::Failed;
        }
        Ok(()) => {}
    }
    let messages = answer.notes.iter().chain(&answer.problem);
    let of_git = |line: &String| Safe::escape(&format!("  Git: {line}"));
    let lines = messages.map(message).chain(answer.git.iter().map(of_git));
    let _ = write_lines(&lines.collect::<Vec<_>>(), err);
    answer.status as u8
}

/// The place where a page is written. It takes a session in one of its forms and nothing else, so everything on it was
/// written by `render`.
pub struct Sheet<'o> {
    pieces: Pieces<'o>,
    /// What the command could not do beside the page. The JSON form says it itself.
    error: Option<Safe>,
}

impl Sheet<'_> {
    /// Writes a session. `entries` are those of the whole stored transcript, whatever `kinds` says: those of other kinds
    /// are left out here, and the numbers of the session stay those of all. `started` is how many sessions this one started,
    /// if that is known; the JSON form does not say it. `is_older` says that this is not the current state of the session, which
    /// the JSON form has to say itself.
    pub fn session(
        &mut self,
        form: Form,
        session: &Session<'_>,
        is_older: bool,
        entries: impl Iterator<Item = Entry> + Clone,
        kinds: Kinds,
        started: Option<u64>,
    ) -> fmt::Result {
        let out = &mut self.pieces;
        let entries = Some(entries);
        match form {
            Form::Text { has_colour } => {
                terminal::write_session(session, started, entries, kinds, has_colour, out)
            }
            Form::Markdown => {
                let options = markdown::Options {
                    kinds,
                    max_text: None,
                };
                markdown::write_session(session, started, entries, options, out)
            }
            Form::Html => html::write_session(session, started, entries, kinds, out),
            Form::Json => {
                let is_shown = |entry: &Entry| kinds.contains(entry.kind);
                let (manifest, links) = (session.manifest, session.links);
                let mut json = JsonText::new(out);
                let mut first = String::from("{");
                if let Some(error) = &self.error {
                    write!(first, "\"error\":{},", error.as_str())?;
                }
                if is_older {
                    // A snapshot ID is hexadecimal digits.
                    let snapshot = manifest.snapshot_id().as_str();
                    write!(first, "\"current\":false,\"snapshot\":\"{snapshot}\",")?;
                }
                let mut json = Members::after(&first, &mut json)?;
                write_filtered_view(manifest, links, entries, is_shown, &mut json)?;
                fmt::Write::write_char(out, '\n')
            }
        }
    }
}

/// Writes a JSON object without its first brace, so that its members follow others.
struct Members<'o, W> {
    out: &'o mut W,
    has_begun: bool,
}

impl<'o, W: fmt::Write> Members<'o, W> {
    /// `first` is the start of an object: its brace, and each member before with a comma.
    fn after(first: &str, out: &'o mut W) -> Result<Members<'o, W>, fmt::Error> {
        out.write_str(first)?;
        Ok(Members {
            out,
            has_begun: false,
        })
    }
}

impl<W: fmt::Write> fmt::Write for Members<'_, W> {
    fn write_str(&mut self, json: &str) -> fmt::Result {
        if self.has_begun || json.is_empty() {
            return self.out.write_str(json);
        }
        self.has_begun = true;
        self.out
            .write_str(json.strip_prefix('{').ok_or(fmt::Error)?)
    }
}

/// How much of a page is collected before it is given to the system.
const PIECE_BYTES: usize = 64 * 1024;

/// Collects what is written, and passes it on in large pieces. It keeps the error, for which `fmt` has no room.
struct Pieces<'o> {
    out: &'o mut dyn Write,
    waiting: String,
    error: Option<io::Error>,
}

impl Pieces<'_> {
    fn pass_on(&mut self) -> fmt::Result {
        let passed = self.out.write_all(self.waiting.as_bytes());
        self.waiting.clear();
        passed.map_err(|error| {
            self.error = Some(error);
            fmt::Error
        })
    }
}

impl fmt::Write for Pieces<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.waiting.push_str(text);
        if self.waiting.len() < PIECE_BYTES {
            return Ok(());
        }
        self.pass_on()
    }
}

fn write_page(page: Page, error: Option<Safe>, out: &mut dyn Write) -> io::Result<()> {
    let pieces = Pieces {
        out,
        waiting: String::new(),
        error: None,
    };
    let mut sheet = Sheet { pieces, error };
    let written = page(&mut sheet).and_then(|()| sheet.pieces.pass_on());
    match (written, sheet.pieces.error) {
        (_, Some(error)) => Err(error),
        (Err(fmt::Error), None) => Err(ErrorKind::Other.into()),
        (Ok(()), None) => sheet.pieces.out.flush(),
    }
}

/// Writes all lines at once, so that a reader never sees a part of one.
fn write_lines(lines: &[Safe], to: &mut dyn Write) -> io::Result<()> {
    let mut text = String::new();
    for line in lines {
        text.push_str(line.as_str());
        text.push('\n');
    }
    if text.is_empty() {
        return Ok(());
    }
    to.write_all(text.as_bytes())?;
    to.flush()
}
