//! The read endpoints that are publicly known of GitRegister, in their shapes (REQ-SERVE-002).

use std::collections::BTreeSet;
use std::io::sink;

use register_core::http::SessionName;
use register_core::ids::{CommitId, SessionKey};
use register_core::json::{Json, Limits, parse};
use register_core::ledger::Ledger;
use register_core::query::commit_sessions;
use register_render::Kinds;
use register_render::terminal::Safe;

use super::Problem;
use super::session::{find, summary};
use crate::advice;
use crate::machine::Machine;
use crate::named::whole_ledger;
use crate::output::{Form, Status, object, print};
use crate::place::{enter_store, open};
use crate::transcript;
use crate::view::text;

/// What the body of a lookup can be: the server has a limit for its size, and it is an object with a list in it.
const LOOKUP: Limits = Limits {
    max_bytes: register_core::http::Limits::VIEWER.body,
    max_depth: 8,
};

const NOT_A_LOOKUP: &str =
    "The body has to be a JSON object with the member 'shas', a list of whole commit IDs.";

/// The document that says why there is no other.
pub fn error(sentence: String) -> Vec<u8> {
    document(&object([("error", Json::String(sentence))]))
}

/// Which sessions are linked to the commits that the body names, for those that have one.
pub fn lookup(
    machine: &mut impl Machine,
    body: &[u8],
    most: usize,
    program: &str,
) -> Result<Vec<u8>, Problem> {
    let asked = asked(body).ok_or_else(|| Problem::BadRequest(NOT_A_LOOKUP.to_string()))?;
    if asked.len() > most {
        let sentence = format!("At most {most} commits are looked up at once.");
        return Err(Problem::BadRequest(sentence));
    }
    let mut seen = BTreeSet::new();
    let asked = asked.into_iter().filter(|id| seen.insert(id.clone()));
    let asked: Vec<CommitId> = asked.collect();
    let ledger = ledger_of(machine, &asked, program)?;
    let commits = asked.iter().filter_map(|id| {
        let sessions = linked(&ledger, id);
        let sessions = sessions
            .iter()
            .map(|key| object([("client_ref", text(key.as_str()))]));
        let sessions = Vec::from_iter(sessions);
        let commit = [
            ("sha", text(id.as_str())),
            ("sessions", Json::Array(sessions.clone())),
        ];
        (!sessions.is_empty()).then(|| object(commit))
    });
    Ok(document(&object([(
        "commits",
        Json::Array(commits.collect()),
    )])))
}

/// The IDs in the body of a lookup, or none when it is no such body.
fn asked(body: &[u8]) -> Option<Vec<CommitId>> {
    let Ok(Json::Object(members)) = parse(body, LOOKUP) else {
        return None;
    };
    let mut lists = members.iter().filter(|(name, _)| name == "shas");
    let (Some((_, list)), None) = (lists.next(), lists.next()) else {
        return None;
    };
    let ids = list.as_array()?.iter();
    ids.map(|id| CommitId::new(id.as_str()?)).collect()
}

/// The sessions of one commit. Whether there is such a commit is not asked.
pub fn sessions_of(
    machine: &mut impl Machine,
    id: &CommitId,
    program: &str,
) -> Result<Vec<u8>, Problem> {
    let ledger = ledger_of(machine, std::slice::from_ref(id), program)?;
    let ids = linked(&ledger, id);
    let ids = ids.iter().map(|key| text(key.id().as_str())).collect();
    Ok(document(&object([("sessionIds", Json::Array(ids))])))
}

/// What `transcript --json` prints of a session. When it has no transcript to print, this is the summary, which has the form of
/// the document all the same.
pub fn session(
    machine: &mut impl Machine,
    name: &SessionName,
    program: &str,
) -> Result<Vec<u8>, Problem> {
    let layout = enter_store(machine, program)?;
    let found = find(machine, &layout, name, program)?;
    let (_, key) = &found;
    let asked = transcript::Asked {
        session: key.as_str(),
        form: Form::Json,
        kinds: Kinds::ALL,
        snapshot: None,
        // The viewer uses no network.
        fetch: false,
    };
    let answer = transcript::here(machine, &asked, program);
    // One without a page and without a document has nothing but a failure to tell.
    if let (None, true, Some(problem)) = (&answer.page, answer.json.is_empty(), &answer.problem) {
        return Err(Problem::Unavailable(problem.clone()));
    }
    if answer.page.is_none() {
        return summary(machine, &layout, &found, program);
    }
    let mut body = Vec::new();
    let status = print(answer, true, &mut body, &mut sink());
    if status != Status::Done as u8 {
        let sentence = format!("The transcript cannot be read. Run '{program} doctor'.");
        return Err(Problem::Unavailable(sentence));
    }
    Ok(body)
}

/// Whether the ledger can be read. One that is too large to be read whole is none the worse for it. Whoever asks need not
/// have the key, so the answer does not say more, such as a path.
pub fn readiness(machine: &mut impl Machine, program: &str) -> Result<Vec<u8>, Problem> {
    let is_ready = enter_store(machine, program).is_ok_and(|layout| {
        let mut store = open(machine, &layout);
        let head = store.ledger_head();
        let read = head.and_then(|head| match head {
            Some(head) => whole_ledger(&mut store, &head).map(drop),
            None => Ok(()),
        });
        read.is_ok()
    });
    match is_ready {
        true => Ok(b"ok\n".to_vec()),
        false => Err(Problem::Unavailable(format!(
            "The register cannot be read. Run '{program} doctor' to see why."
        ))),
    }
}

/// What the ledger has about these commits.
fn ledger_of(
    machine: &mut impl Machine,
    commits: &[CommitId],
    program: &str,
) -> Result<Ledger, Problem> {
    let layout = enter_store(machine, program)?;
    let mut store = open(machine, &layout);
    let part = store.ledger_head().and_then(|head| match head {
        Some(head) => Ok(store.read_ledger_part(&head, commits, &[])?.ledger),
        None => Ok(Ledger::new()),
    });
    Ok(part.map_err(|error| advice::of_store(&error, program))?)
}

/// The sessions with a link to a commit that counts.
fn linked(ledger: &Ledger, id: &CommitId) -> Vec<SessionKey> {
    let sessions = commit_sessions(ledger, id, false).sessions.into_iter();
    sessions.map(|one| one.facts.key).collect()
}

fn document(value: &Json) -> Vec<u8> {
    format!("{}\n", Safe::json(value).as_str()).into_bytes()
}
