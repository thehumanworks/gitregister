//! The whole ledgers of `docs/spec/vectors/trees.json` through `register_core::ledger`.

use register_core::ids::{CommitId, SessionKey, SnapshotId, Time};
use register_core::json::{self, Json, Limits};
use register_core::ledger::{
    Content, Leaf, Ledger, LogicalLink, MODE_FILE, Pair, SessionState, TreeError, TreeProblem,
};
use register_core::record::{Body, Evidence, Link, Parsed, Record, RecordError, parse};
use register_kernel::canonical::DecodeError;

#[path = "support/trees.rs"]
mod trees;

use trees::{changed_path, usual_files};

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/trees.json"
));

/// The cases of one section of the vector file; there is at least one.
fn vectors(section: &str) -> Vec<Json> {
    let limits = Limits {
        max_bytes: VECTORS.len(),
        ..Limits::TRANSCRIPT_LINE
    };
    let file = json::parse(VECTORS.as_bytes(), limits).unwrap();
    let cases = file.get(section).unwrap().as_array().unwrap().to_vec();
    assert!(!cases.is_empty(), "no vectors under {section}");
    cases
}

fn text<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).unwrap().as_str().unwrap()
}

fn list<'a>(value: &'a Json, key: &str) -> &'a [Json] {
    value.get(key).unwrap().as_array().unwrap()
}

fn flag(value: &Json, key: &str) -> bool {
    value.get(key).unwrap().as_bool().unwrap()
}

fn texts(value: &Json, key: &str) -> Vec<String> {
    let items = list(value, key).iter();
    items.map(|item| item.as_str().unwrap().into()).collect()
}

fn commit(value: &Json) -> CommitId {
    CommitId::new(text(value, "commit")).unwrap()
}

fn session(value: &Json) -> SessionKey {
    SessionKey::new(text(value, "session")).unwrap()
}

fn time(value: &Json, key: &str) -> Time {
    Time::new(value.get(key).unwrap().as_u64().unwrap()).unwrap()
}

fn leaves(entries: &[Json]) -> Vec<Leaf<'_>> {
    entries
        .iter()
        .map(|entry| Leaf {
            path: text(entry, "path"),
            mode: entry.get("mode").map_or(MODE_FILE, |mode| {
                u32::from_str_radix(mode.as_str().unwrap(), 8).unwrap()
            }),
            content: Content::Bytes(text(entry, "text").as_bytes()),
        })
        .collect()
}

fn read(entries: &[Json]) -> Ledger {
    Ledger::read(leaves(entries)).unwrap()
}

/// Asserts that the ledger's files are exactly the entries, which the vector file sorts by path.
fn assert_files(ledger: &Ledger, entries: &[Json], name: &str) {
    let files: Vec<(&str, &[u8])> = ledger.files().collect();
    let expected: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|entry| (text(entry, "path"), text(entry, "text").as_bytes()))
        .collect();
    assert_eq!(files, expected, "{name}");
    assert_eq!(ledger.len(), entries.len() - 1, "{name}");
    assert_eq!(ledger.is_empty(), entries.len() == 1, "{name}");
}

fn assert_link(link: &LogicalLink, expected: &Json, name: &str) {
    assert_eq!(link.kind().as_str(), text(expected, "kind"), "{name}");
    let origin = expected.get("origin").map(|id| id.as_str().unwrap());
    assert_eq!(link.origin().map(CommitId::as_str), origin, "{name}");
    let tags: Vec<String> = link.evidence().iter().map(Evidence::tag).collect();
    assert_eq!(tags, texts(expected, "evidence"), "{name}");
    assert_eq!(link.at(), time(expected, "at"), "{name}");
}

fn assert_pair(pair: &Pair, expected: &Json, name: &str) {
    assert_eq!(pair.commit(), &commit(expected), "{name}");
    assert_eq!(pair.session(), &session(expected), "{name}");
    assert_eq!(pair.withdrawn(), flag(expected, "withdrawn"), "{name}");
    let links = list(expected, "links");
    assert_eq!(pair.links().len(), links.len(), "{name}");
    for (link, expected) in pair.links().iter().zip(links) {
        assert_link(link, expected, name);
    }
}

fn assert_session(state: &SessionState, expected: &Json, name: &str) {
    let ids = |ids: &[SnapshotId]| -> Vec<String> {
        ids.iter().map(|id| id.as_str().to_string()).collect()
    };
    assert_eq!(state.session(), &session(expected), "{name}");
    let id = state.session().id().as_str();
    assert_eq!(id, text(expected, "session_id"), "{name}");
    assert_eq!(state.purged(), flag(expected, "purged"), "{name}");
    assert_eq!(ids(state.scrubbed()), texts(expected, "scrubbed"), "{name}");
    assert_eq!(ids(state.current()), texts(expected, "current"), "{name}");
    let conflicts = texts(expected, "conflicts");
    assert_eq!(ids(state.conflicts()), conflicts, "{name}");
    let shown = expected.get("shown").unwrap().as_str();
    assert_eq!(state.shown().map(SnapshotId::as_str), shown, "{name}");
    assert_eq!(state.diverged(), flag(expected, "diverged"), "{name}");
}

/// Asserts everything that `expect` states, through the queries for all and through those for one.
fn assert_state(ledger: &Ledger, case: &Json) {
    let name = text(case, "name");
    let expect = case.get("expect").unwrap();
    let keys: Vec<&str> = expect.as_object().unwrap().iter().map(|m| &*m.0).collect();
    assert_eq!(keys, ["pairs", "sessions", "unknown_format"], "{name}");

    let pairs = ledger.pairs();
    let expected = list(expect, "pairs");
    assert_eq!(pairs.len(), expected.len(), "{name}");
    for (pair, expected) in pairs.iter().zip(expected) {
        assert_pair(pair, expected, name);
        assert_eq!(&ledger.pair(pair.commit(), pair.session()), pair, "{name}");
    }
    let sessions = ledger.sessions();
    let expected = list(expect, "sessions");
    assert_eq!(sessions.len(), expected.len(), "{name}");
    for (state, expected) in sessions.iter().zip(expected) {
        assert_session(state, expected, name);
        assert_eq!(ledger.session(state.session()).as_ref(), Some(state));
    }
    let unknown = expect.get("unknown_format").unwrap().as_u64().unwrap();
    assert_eq!(ledger.unknown_format() as u64, unknown, "{name}");
}

// REQ-LEDGER-003, REQ-LINK-004, REQ-LINK-009, REQ-CAPTURE-005, REQ-NFR-007
#[test]
fn every_ledger_gives_the_stated_pairs_and_sessions() {
    for case in vectors("ledgers") {
        let entries = list(&case, "entries");
        let ledger = read(entries);
        assert_files(&ledger, entries, text(&case, "name"));
        assert_state(&ledger, &case);
    }
}

/// Where each invalid tree is refused, by the start of the path, and why, so that none is refused by accident.
fn refusal(name: &str) -> Option<(&'static str, TreeProblem)> {
    use TreeProblem::{BadFormat, Mode, NoFormat, NotAtItsPath, Shape};
    Some(match name {
        "no format file" => ("format", NoFormat),
        "another format version" | "format without its newline" => ("format", BadFormat),
        "a file at the top that is not a class" => ("README", Shape),
        "a class name with an uppercase letter" => ("Note/", Shape),
        "a class named like the format file" => ("format/", Shape),
        "a record directly under its class" => ("links/", Shape),
        "a path of five parts" => ("links/", Shape),
        "the wrong fan-out directory" => ("links/00/", Shape),
        "a key that is neither a commit ID nor a session ID" => ("note/ab/", Shape),
        "a link under voids" => ("voids/", NotAtItsPath),
        "a link under another commit" => ("links/", NotAtItsPath),
        "a name that is not the hash of the blob" => ("links/", NotAtItsPath),
        "a known type in a class of its own invention" => ("note/", NotAtItsPath),
        "an unknown type in a known class" => ("links/", NotAtItsPath),
        "a newer link whose commit is not the one of its path" => ("links/", NotAtItsPath),
        "a session entry under another session" => ("sessions/", NotAtItsPath),
        "a newer session entry under another session" => ("sessions/", NotAtItsPath),
        "a blob that is not a valid record" => (
            "links/",
            TreeProblem::Record(RecordError::MissingKey("evidence")),
        ),
        "a record with the executable bit" | "a symbolic link" => ("links/", Mode),
        _ => return None,
    })
}

// REQ-LEDGER-003, REQ-NFR-008
#[test]
fn every_invalid_tree_is_refused_for_its_own_reason() {
    let cases = vectors("invalid_trees");
    let trees = cases.iter().map(|case| leaves(list(case, "entries")));
    let trees: Vec<Vec<Leaf<'_>>> = trees.collect();
    let valid = usual_files(&trees);
    assert_eq!(Ledger::read(valid.iter().copied()).unwrap().len(), 2);
    for (case, tree) in cases.iter().zip(&trees) {
        let name = text(case, "name");
        let TreeError { path, problem } = Ledger::read(tree.iter().copied()).expect_err(name);
        let start = if name == "a blob that is not canonical" {
            let is_expected = matches!(
                problem,
                TreeProblem::Record(RecordError::NotCanonical(DecodeError::TrailingBytes { .. }))
            );
            assert!(is_expected, "{name}: {problem:?}");
            "links/"
        } else {
            let (start, expected) =
                refusal(name).unwrap_or_else(|| panic!("no reason for: {name}"));
            assert_eq!(problem, expected, "{name}");
            start
        };
        let expected = changed_path(&valid, tree, (start, ""), name);
        assert_eq!(path, expected, "{name}");
    }
}

/// Every order of the items.
fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    if items.is_empty() {
        return vec![vec![]];
    }
    let mut all = Vec::new();
    for at in 0..items.len() {
        let mut rest = items.to_vec();
        let first = rest.remove(at);
        for mut tail in permutations(&rest) {
            tail.insert(0, first.clone());
            all.push(tail);
        }
    }
    all
}

// REQ-LEDGER-002, REQ-LINK-009, REQ-CAPTURE-005, REQ-NFR-007
#[test]
fn every_order_and_grouping_of_a_merge_gives_the_stated_union() {
    for case in vectors("merges") {
        let name = text(&case, "name");
        let parts: Vec<Ledger> = list(&case, "parts")
            .iter()
            .map(|part| read(part.as_array().unwrap()))
            .collect();
        for order in permutations(&parts) {
            let left = order[1..]
                .iter()
                .fold(order[0].clone(), |all, part| all.merge(part).unwrap());
            let (last, front) = order.split_last().unwrap();
            let right = front
                .iter()
                .rfold(last.clone(), |all, part| part.merge(&all).unwrap());
            for merged in [left, right] {
                assert_files(&merged, list(&case, "union"), name);
                assert_state(&merged, &case);
                for part in &parts {
                    assert_eq!(merged.extends(part), Ok(()), "{name}");
                }
            }
        }
        for part in &parts {
            assert_eq!(part.merge(part).as_ref(), Ok(part), "{name}");
        }
    }
}

fn link_of(text: &str) -> Link {
    match parse(text.as_bytes()) {
        Ok(Parsed::Known(record)) => match record.body() {
            Body::Link(link) => link.clone(),
            other => panic!("not a link: {other:?}"),
        },
        other => panic!("{text}: {other:?}"),
    }
}

// REQ-LINK-004, REQ-LINK-009, REQ-LEDGER-001
#[test]
fn every_plan_writes_the_stated_records() {
    for case in vectors("plans") {
        let name = text(&case, "name");
        let ledger = read(list(&case, "ledger"));
        let planned: Vec<Record> = match text(&case, "op") {
            "link" => ledger
                .plan_link(&commit(&case), &session(&case), time(&case, "now"))
                .unwrap(),
            "unlink" => ledger
                .plan_unlink(&commit(&case), &session(&case), time(&case, "now"))
                .unwrap()
                .into_iter()
                .collect(),
            "observe" => ledger
                .plan_observation(link_of(text(&case, "link")))
                .unwrap()
                .into_iter()
                .collect(),
            other => panic!("unknown op {other}"),
        };
        let planned: Vec<&str> = planned
            .iter()
            .map(|record| str::from_utf8(record.encode()).unwrap())
            .collect();
        assert_eq!(planned, texts(&case, "writes"), "{name}");
    }
}
