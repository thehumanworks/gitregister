//! A deletion can travel without consent. A replacement cannot (D48 and D57).

use super::*;

pub(super) fn there(two: &Two) -> Vec<String> {
    let Some(commit) = two.session_on_remote(KEY) else {
        return Vec::new();
    };
    let names = git(&two.remote, &["ls-tree", "-r", "--name-only", &commit]);
    names
        .lines()
        .filter(|name| name.ends_with("/transcript"))
        .map(|name| {
            git(
                &two.remote,
                &["cat-file", "blob", &format!("{commit}:{name}")],
            )
        })
        .collect()
}

fn sent(doc: &Json, expected: bool) {
    let remotes = list(doc, "remotes");
    assert_eq!(remotes.len(), 1);
    assert_eq!(remotes[0].get("sent"), Some(&Json::Bool(expected)));
}

// REQ-PRIV-003, REQ-PRIV-004, REQ-SYNC-002
#[test]
fn only_a_consent_to_share_this_session_sends_its_replacement() {
    for case in ["all", "ledger", "none", "private", "pending"] {
        let two = shared();
        let one = &two.a;
        // A waiting link about another session must never follow a deletion.
        one.did("codex:2", "not part of the scrub", 2, "HEAD");
        match case {
            "ledger" | "none" => {
                one.ok(&["share", "origin", case]);
            }
            "private" => {
                one.ok(&["private", KEY]);
            }
            "pending" => {
                one.ok(&["link", &one.committed("not published"), KEY]);
            }
            _ => {}
        }
        sent(&scrub(one, 0), case == "all");
        let records = two.records_on_remote();
        assert_eq!(
            records
                .iter()
                .filter(|p| p.starts_with("tombstones/"))
                .count(),
            1
        );
        assert_eq!(
            records
                .iter()
                .filter(|p| p.starts_with("sessions/"))
                .count(),
            if matches!(case, "all" | "ledger") {
                2
            } else {
                1
            },
            "{case}"
        );
        assert_eq!(
            records.iter().filter(|p| p.starts_with("links/")).count(),
            1
        );
        let texts = there(&two);
        assert_eq!(texts.len(), usize::from(case == "all"), "{case}");
        assert!(
            texts
                .iter()
                .all(|s| s.contains(CLEAN) && !s.contains(SECRET))
        );
        assert!(holds(one, CLEAN) && !holds(one, SECRET));
    }
}

// REQ-PRIV-003, REQ-SYNC-007, REQ-LEDGER-001: a replaced state that somebody still holds goes with the tombstone.
#[test]
fn older_copies_go_only_after_a_change() {
    let two = Two::sharing("all", gits()[0].clone());
    let (a, b) = (&two.a, &two.b);
    a.did(KEY, SECRET, 1, "HEAD");
    let old = a.snapshots(KEY).remove(0);
    two.sync(a, &[], 0);
    b.ok(&["fetch", "origin"]);
    b.ok(&["transcript", KEY, "--fetch"]);
    a.imported(&a.worked_here(KEY, SECRET, 3));
    two.sync(a, &[], 0);
    b.ok(&["fetch", "origin"]);
    assert!(holds(b, SECRET));
    scrub(a, 0);
    assert!(a.ledger().session(&key(KEY)).unwrap().scrubbed().is_empty());
    rule(a);
    scrub(a, 0);
    b.ok(&["fetch", "origin"]);
    assert!(!holds(b, SECRET));
    for one in [a, b] {
        let state = one.ledger().session(&key(KEY)).unwrap();
        assert!(state.scrubbed().contains(&old));
        assert_eq!(state.scrubbed().len(), 2);
    }
}

// REQ-PRIV-003, REQ-STORE-007
#[test]
fn absence_needs_an_answer_from_every_candidate() {
    let two = shared();
    let b = &two.b;
    let before = b.refs();
    let away = b.dir.at("away");
    fs::rename(&two.remote, &away).unwrap();
    assert!(text(&scrub_error(b), "error").contains("origin"));
    assert_eq!(b.refs(), before);
    assert!(note(b).is_none());
    fs::rename(away, &two.remote).unwrap();
    git(&two.remote, &["update-ref", "-d", &session_name(KEY)]);
    let done = scrub(b, 0);
    assert_eq!(text(&list(&done, "snapshots")[0], "result"), "removed");
    assert!(b.snapshots(KEY).is_empty());
    assert!(note(b).is_none());
}

fn scrub_error(one: &Fixture) -> Json {
    let ran = one.run(SCRUB);
    assert_eq!(ran.status, 2, "{ran:?}");
    ran.json()
}

// REQ-PRIV-003, REQ-STORE-007, REQ-SYNC-002: the clone acting for two remotes fetched the session only to redact it.
#[test]
fn a_temporary_copy_waits_for_the_last_remote_then_goes() {
    for finish in [&["sync", "origin"][..], SCRUB] {
        let two = shared();
        let (a, b) = (&two.a, &two.b);
        let other = b.dir.at("other.git");
        git(&a.code, &["clone", "-q", "--mirror", &two.remote, &other]);
        git(&b.code, &["remote", "add", "other", &other]);
        b.ok(&["share", "other", "all"]);
        b.ok(&["fetch", "other"]);
        let away = b.dir.at("away");
        fs::rename(&two.remote, &away).unwrap();
        let doc = scrub(b, 2);
        assert_eq!(list(&doc, "remotes").len(), 2);
        let waiting = note(b).unwrap();
        assert_eq!(waiting.remotes().len(), 1);
        assert_eq!(waiting.remotes()[0].remote.as_str(), "origin");
        assert!(holds(b, CLEAN) && !holds(b, SECRET));
        fs::rename(away, &two.remote).unwrap();
        b.ok(finish);
        assert!(note(b).is_none());
        assert!(!holds(b, CLEAN) && !holds(b, SECRET));
        assert_eq!(there(&two).len(), 1);
        assert!(there(&two)[0].contains(CLEAN));
    }
}

// REQ-PRIV-003, REQ-SYNC-002: this clone never agreed to send the transcript.
#[test]
fn what_was_sent_nowhere_is_kept_here() {
    let two = shared();
    two.b.ok(&["share", "origin", "none"]);
    sent(&scrub(&two.b, 0), false);
    assert!(note(&two.b).is_none());
    assert!(holds(&two.b, CLEAN) && !holds(&two.b, SECRET));
    assert!(there(&two).is_empty());
}

// REQ-PRIV-003, REQ-STORE-007: a session that comes back through a new remote without consent is noted there.
#[test]
fn a_merge_notes_an_old_snapshot_that_came_back() {
    let two = shared();
    let other = two.b.dir.at("copy.git");
    git(
        &two.a.code,
        &["clone", "-q", "--mirror", &two.remote, &other],
    );
    scrub(&two.a, 0);
    git(&two.a.code, &["remote", "add", "other", &other]);
    two.a.ok(&["fetch", "other"]);
    let file = note(&two.a).unwrap();
    assert_eq!(file.remotes().len(), 1);
    let waiting = &file.remotes()[0];
    assert_eq!(waiting.remote.as_str(), "other");
    assert!(!waiting.is_ordered);
    two.a.ok(&["share", "other", "all"]);
    two.a.ok(&["sync", "other"]);
    assert!(note(&two.a).is_none());
    assert!(!holds(&two.a, SECRET));
}
