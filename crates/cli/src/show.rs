//! `show`: the sessions of commits, with the evidence for each link (REQ-QUERY-001).

mod page;

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::Ledger;
use register_core::query::{
    CommitAnswer, NamedSession, SessionFacts, commit_sessions, named_sessions,
};
use register_core::record::{Prompt, derive_title};
use register_host::{Host, Layout, StoreError};

use crate::advice;
use crate::code::{Code, Told};
use crate::content::{Content, contents, has_moved};
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{enter_store, open};
pub use page::commit_document;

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
    pub as_json: bool,
    pub has_colour: bool,
}

/// What the store holds of a session, and how it began.
pub struct Read {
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

/// What is known of a commit's sessions.
pub struct Sessions {
    pub answer: CommitAnswer,
    /// How many sessions somebody withdrew from it, whether they are in the answer or not.
    withdrawn: usize,
    /// The sessions that its message names and no link records.
    pub named: Vec<NamedSession>,
    /// Whether its message names more sessions than are read.
    names_more: bool,
}

impl Sessions {
    /// Whether the commit can have more sessions than these.
    pub fn may_be_incomplete(&self) -> bool {
        self.answer.newer_format || self.names_more
    }

    /// The same, or whether there can be more to know about one of them.
    pub fn may_miss_something(&self) -> bool {
        let mut sessions = self.answer.sessions.iter();
        self.may_be_incomplete() || sessions.any(|one| one.facts.newer_format)
    }
}

/// What was read of the sessions of several commits.
pub struct Answers {
    /// One for each commit.
    pub commits: Vec<Sessions>,
    /// The sessions that are linked to one of them, unless only the commits were asked about.
    pub sessions: BTreeMap<SessionKey, Read>,
    pub has_unknown_classes: bool,
}

/// How much is read of the sessions of a commit.
pub enum Depth<'e> {
    /// Which sessions are linked to it.
    Keys,
    /// What the ledger and the store hold of each of them.
    Whole,
    /// The same, and which of the sessions that are only named have an entry. That is asked for the document alone: whoever
    /// writes the messages decides how many there are.
    Document(&'e mut Entries),
}

/// How many sessions [`Entries`] knows at most, unless one piece of a log names more. It is what the messages of 1,000
/// commits can name.
const MOST_ENTRIES: usize = 64_000;

/// Which named sessions have an entry in the ledger, as far as a command has asked. The same ones are named by many
/// commits, and what one piece of a long log found holds for the next.
#[derive(Default)]
pub struct Entries(BTreeMap<SessionId, bool>);

impl Entries {
    /// Those of these sessions that were not asked for. What is known of others is forgotten when it is too much.
    fn unknown(&mut self, named: &BTreeSet<&SessionId>) -> Vec<SessionId> {
        let is_unknown = |id: &&&SessionId| !self.0.contains_key(**id);
        let unknown: Vec<SessionId> = named.iter().filter(is_unknown).copied().cloned().collect();
        if self.0.len().saturating_add(unknown.len()) > MOST_ENTRIES {
            self.0.retain(|id, _| named.contains(id));
        }
        unknown
    }

    /// Notes what the ledger says of those that were not known, and puts what is known into the answers.
    fn settle(&mut self, commits: &mut [Sessions]) {
        for one in commits.iter_mut().flat_map(|one| &mut one.named) {
            let known = self.0.entry(one.key.id().clone());
            one.has_entry = *known.or_insert(one.has_entry);
        }
    }
}

/// Everything that `show` says.
struct Found {
    commits: Vec<Told>,
    answers: Answers,
    /// Whether a range was asked for in a clone that may lack a part of it, and why.
    cut: Option<&'static str>,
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
    let named = code.all(&asked.names, MAX_COMMITS)?;
    let has_range = asked.names.iter().any(|name| name.contains(".."));
    let is_shallow = has_range && code.is_shallow()?;
    let mut entries = Entries::default();
    let depth = match asked.as_json {
        true => Depth::Document(&mut entries),
        false => Depth::Whole,
    };
    let read = read(
        machine,
        &layout,
        &named.commits,
        asked.with_withdrawn,
        depth,
    );
    Ok(Found {
        answers: read.map_err(|error| advice::of_store(&error, program))?,
        commits: named.commits,
        cut: why_cut(is_shallow, named.is_cut),
        with_withdrawn: asked.with_withdrawn,
    })
}

/// Why a range can be without some of its commits, if it can.
pub fn why_cut(is_shallow: bool, lacks_commits: bool) -> Option<&'static str> {
    match (is_shallow, lacks_commits) {
        (true, _) => {
            Some("This clone is shallow: a range has only those of its commits that are here.")
        }
        (false, true) => Some(
            "This clone lacks a commit of the range: a missing commit and those behind it are not shown.",
        ),
        (false, false) => None,
    }
}

/// What the ledger says of each commit, and what the store holds of the sessions that are linked to it.
pub fn read(
    machine: &mut impl Host,
    layout: &Layout,
    commits: &[Told],
    with_withdrawn: bool,
    mut depth: Depth<'_>,
) -> Result<Answers, StoreError> {
    let answer = |ledger: &Ledger| -> Vec<Sessions> {
        let answers = commits.iter().map(|Told { commit, said }| {
            let pairs = ledger.pairs_of_commit(&commit.id);
            Sessions {
                answer: commit_sessions(ledger, &commit.id, with_withdrawn),
                withdrawn: pairs.iter().filter(|pair| pair.withdrawn()).count(),
                named: named_sessions(ledger, &commit.id, said),
                names_more: said.names_more,
            }
        });
        answers.collect()
    };
    let ids: Vec<CommitId> = commits.iter().map(|one| one.commit.id.clone()).collect();
    let named = commits.iter().flat_map(|one| &one.said.sessions);
    let named = match &mut depth {
        Depth::Document(entries) => entries.unknown(&named.map(SessionKey::id).collect()),
        Depth::Keys | Depth::Whole => Vec::new(),
    };
    let mut restarts = 0;
    loop {
        let mut store = open(machine, layout);
        let Some(head) = store.ledger_head()? else {
            return Ok(Answers {
                commits: answer(&Ledger::new()),
                sessions: BTreeMap::new(),
                has_unknown_classes: false,
            });
        };
        // Asked for together, so that the way to both is read once.
        let asked: Vec<SessionId> = match depth {
            Depth::Keys => Vec::new(),
            Depth::Whole | Depth::Document(_) => {
                let mut asked = store.sessions_named_by(&head, &ids)?;
                asked.extend(named.iter().cloned());
                asked.into_iter().collect()
            }
        };
        let part = store.read_ledger_part(&head, &ids, &asked)?;
        let mut commits = answer(&part.ledger);
        let mut sessions = BTreeMap::new();
        if !matches!(depth, Depth::Keys) {
            let facts = commits.iter().flat_map(|one| &one.answer.sessions);
            let facts: BTreeMap<&SessionKey, &SessionFacts> =
                facts.map(|one| (&one.facts.key, &one.facts)).collect();
            let facts: Vec<&SessionFacts> = facts.into_values().collect();
            let found = contents(machine, layout, &facts)?;
            if restarts < MAX_RESTARTS && has_moved(machine, layout, &head, &found)? {
                restarts += 1;
                continue;
            }
            let read = facts.into_iter().zip(found);
            sessions.extend(read.map(|(facts, content)| (facts.key.clone(), Read::of(content))));
        }
        if let Depth::Document(entries) = depth {
            entries.settle(&mut commits);
        }
        return Ok(Answers {
            commits,
            sessions,
            has_unknown_classes: part.has_unknown_classes,
        });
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

    // REQ-NFR-005: a long log asks for a session once, and does not keep what every commit of it named.
    #[test]
    fn what_is_known_of_named_sessions_is_bounded() {
        let ids = |numbers: std::ops::Range<usize>| -> Vec<SessionId> {
            let keys = numbers.map(|number| SessionKey::new(&format!("codex:{number}")));
            keys.map(|key| key.unwrap().id().clone()).collect()
        };
        let mut entries = Entries::default();
        let mut ask = |ids: &[SessionId]| {
            let unknown = entries.unknown(&ids.iter().collect());
            entries
                .0
                .extend(unknown.iter().map(|id| (id.clone(), true)));
            (unknown.len(), entries.0.len())
        };
        assert_eq!(ask(&ids(0..3)), (3, 3));
        assert_eq!(ask(&ids(1..5)), (2, 5));
        assert_eq!(ask(&ids(5..MOST_ENTRIES)), (MOST_ENTRIES - 5, MOST_ENTRIES));
        assert_eq!(ask(&ids(0..3)), (0, MOST_ENTRIES));
        // One too many: what is not named now is forgotten.
        assert_eq!(ask(&ids(MOST_ENTRIES - 1..MOST_ENTRIES + 1)), (1, 2));
        assert_eq!(ask(&ids(0..1)), (1, 3));
    }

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
