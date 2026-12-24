//! `show`: the sessions of commits, with the evidence for each link (REQ-QUERY-001).

mod page;

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::Ledger;
use register_core::query::{CommitAnswer, SessionFacts, commit_sessions};
use register_core::record::{Prompt, derive_title};
use register_host::{Host, Layout, StoreError};

use crate::advice;
use crate::code::{Code, Commit};
use crate::content::{Content, contents, has_moved};
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{enter_store, open};

/// The most commits of one range.
const MAX_COMMITS: usize = 1_000;

/// How often the store is read again when somebody wrote meanwhile.
const MAX_RESTARTS: usize = 3;

/// The most of a prompt that is shown.
const PROMPT_LINES: usize = 3;
const PROMPT_BYTES: usize = 240;

/// The arguments.
pub struct Asked<'a> {
    /// The commits and ranges.
    pub names: Vec<&'a str>,
    /// Whether withdrawn links are shown too.
    pub with_withdrawn: bool,
    pub has_colour: bool,
}

/// What the store holds of a session, and how it began.
struct Read {
    content: Content,
    prompt: Option<Start>,
    /// Whether the title is the first prompt once more.
    is_title_of_prompt: bool,
}

/// The start of a prompt.
struct Start {
    text: String,
    /// How many bytes of the prompt are not in the text.
    left_out: u64,
}

/// What the ledger says of a commit.
struct Said {
    answer: CommitAnswer,
    /// How many sessions somebody withdrew from it, whether they are in the answer or not.
    withdrawn: usize,
}

/// Everything that `show` says.
struct Found {
    commits: Vec<(Commit, Said)>,
    sessions: BTreeMap<SessionKey, Read>,
    has_unknown_classes: bool,
    /// Whether a range was asked for in a clone that may lack a part of it.
    is_cut: bool,
    /// Whether withdrawn links were asked for.
    with_withdrawn: bool,
}

/// The answer of `gitregister show`.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    match find(machine, asked, program) {
        Ok(found) => Answer {
            json: page::json(&found),
            ..Answer::done(page::lines(&found, asked.has_colour, program))
        },
        Err(problem) => Answer::failed(problem),
    }
}

fn find(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Result<Found, String> {
    let layout = enter_store(machine, program)?;
    let mut code = Code::new(machine, &layout, program)?;
    let commits = code.all(&asked.names, MAX_COMMITS)?;
    let has_range = asked.names.iter().any(|name| name.contains(".."));
    let is_cut = has_range && code.is_shallow()?;
    let ids: Vec<CommitId> = commits.iter().map(|commit| commit.id.clone()).collect();
    let read = read(machine, &layout, &ids, asked.with_withdrawn);
    let (answers, sessions, has_unknown_classes) =
        read.map_err(|error| advice::of_store(&error, program))?;
    Ok(Found {
        commits: commits.into_iter().zip(answers).collect(),
        sessions,
        has_unknown_classes,
        is_cut,
        with_withdrawn: asked.with_withdrawn,
    })
}

type Answers = (Vec<Said>, BTreeMap<SessionKey, Read>, bool);

/// What the ledger says of each commit, and what the store holds of their sessions.
fn read(
    machine: &mut impl Host,
    layout: &Layout,
    commits: &[CommitId],
    with_withdrawn: bool,
) -> Result<Answers, StoreError> {
    let answer = |ledger: &Ledger| -> Vec<Said> {
        let said = commits.iter().map(|commit| {
            let answer = commit_sessions(ledger, commit, with_withdrawn);
            let pairs = ledger.pairs_of_commit(commit);
            let withdrawn = pairs.iter().filter(|pair| pair.withdrawn()).count();
            Said { answer, withdrawn }
        });
        said.collect()
    };
    let mut restarts = 0;
    loop {
        let mut store = open(machine, layout);
        let Some(head) = store.ledger_head()? else {
            return Ok((answer(&Ledger::new()), BTreeMap::new(), false));
        };
        // Asked for together, so that the way to both is read once.
        let ids: Vec<SessionId> = store
            .sessions_named_by(&head, commits)?
            .into_iter()
            .collect();
        let part = store.read_ledger_part(&head, commits, &ids)?;
        let answers = answer(&part.ledger);
        let facts = answers.iter().flat_map(|said| &said.answer.sessions);
        let facts: BTreeMap<&SessionKey, &SessionFacts> =
            facts.map(|one| (&one.facts.key, &one.facts)).collect();
        let facts: Vec<&SessionFacts> = facts.into_values().collect();
        let found = contents(machine, layout, &facts)?;
        if restarts < MAX_RESTARTS && has_moved(machine, layout, &head, &found)? {
            restarts += 1;
            continue;
        }
        let read = facts.into_iter().zip(found);
        let sessions = read.map(|(facts, content)| (facts.key.clone(), Read::of(content)));
        let sessions = sessions.collect();
        return Ok((answers, sessions, part.has_unknown_classes));
    }
}

impl Read {
    /// What the manifest says of the beginning. No transcript is opened for it.
    fn of(content: Content) -> Read {
        let (prompt, title) = match &content {
            Content::Here(held) => (held.manifest.prompt(), held.manifest.title()),
            _ => (None, None),
        };
        let title_of_prompt = prompt.and_then(|prompt| derive_title(prompt.start()));
        Read {
            is_title_of_prompt: title_of_prompt.as_deref() == title,
            prompt: prompt.map(start_of),
            content,
        }
    }
}

/// The start of a prompt that is not longer than what is shown of one.
fn start_of(prompt: &Prompt) -> Start {
    let start = prompt.start();
    let mut lines = 0;
    let mut end = start.len();
    for (at, c) in start.char_indices() {
        lines += usize::from(c == '\n');
        if lines == PROMPT_LINES || at + c.len_utf8() > PROMPT_BYTES {
            end = at;
            break;
        }
    }
    let text = start.get(..end).unwrap_or_default().trim_end();
    Start {
        text: text.to_string(),
        left_out: prompt.bytes().saturating_sub(text.len() as u64),
    }
}

#[cfg(test)]
mod tests {
    use register_core::record::derive_prompt;

    use super::*;

    // REQ-QUERY-001: at most 3 lines and 240 bytes, never a part of a character, and what is missing is said.
    #[test]
    fn the_start_of_a_prompt() {
        let bytes = |count| "x".repeat(count);
        let cases = [
            ("a\nb\nc".to_string(), "a\nb\nc".to_string(), 0),
            ("a\nb\nc\n".to_string(), "a\nb\nc".to_string(), 0),
            ("a\nb\nc\nd".to_string(), "a\nb\nc".to_string(), 2),
            (bytes(240), bytes(240), 0),
            (bytes(241), bytes(240), 1),
            (bytes(239) + "é", bytes(239), 2),
            (bytes(238) + "é", bytes(238) + "é", 0),
            // What the manifest does not have is left out too.
            (bytes(3_000), bytes(240), 2_760),
            (
                "a\n".to_string() + &" \n".repeat(600) + "b",
                "a".to_string(),
                1_202,
            ),
        ];
        for (prompt, text, left_out) in cases {
            let start = start_of(&derive_prompt(&prompt).unwrap());
            assert_eq!((start.text, start.left_out), (text, left_out), "{prompt:?}");
        }
    }
}
