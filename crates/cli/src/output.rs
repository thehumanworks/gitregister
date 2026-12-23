//! What a command gives back, and the one place that prints it.

use std::io::{self, ErrorKind, Write};

use register_core::json::Json;
use register_render::terminal::Safe;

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

/// The result of a command. Commands do not print: they give this back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The lines of the text form.
    pub lines: Vec<Safe>,
    /// The members of the JSON form, for a command that has one.
    pub json: Vec<(String, Json)>,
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
            problem: None,
            status: Status::Done,
        }
    }

    /// The answer of a command that has nothing but a failure to report.
    pub fn failed(problem: String) -> Answer {
        Answer {
            lines: Vec::new(),
            json: Vec::new(),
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
/// ends the program quietly.
pub fn print(mut answer: Answer, as_json: bool, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    if as_json {
        if let Some(problem) = &answer.problem {
            let problem = Json::String(problem.clone());
            answer.json.push(("error".to_string(), problem));
        }
        answer.lines = vec![Safe::json(&Json::Object(answer.json))];
    }
    match write_lines(&answer.lines, out) {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => return Status::Done as u8,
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
    if let Some(problem) = answer.problem {
        // When standard error is closed, the exit status still tells.
        let _ = write_lines(&[Safe::escape(&format!("gitregister: {problem}"))], err);
    }
    answer.status as u8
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
