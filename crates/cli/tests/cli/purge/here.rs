//! What a purge does in the clone where it runs.

use super::*;
use crate::drain::{CLAUDE, CLAUDE_ID, claude};
use crate::naming::two_alike;
use crate::recorded::transcript;
use crate::support::Footprint;

// REQ-PRIV-002, REQ-STORE-004: nothing of the session is left in the store in any form, not in a pack that is marked to be
// kept either, and nothing of the user's repository changes. What another session has stays, also a file that both have.
#[test]
fn no_object_of_the_session_is_left() {
    for git_program in gits() {
        let two = Two::new(git_program);
        let one = &two.a;
        one.did("codex:7", "stays", 1, "HEAD");
        one.did(SESSION, MARKER, 1, "HEAD");
        one.did(SESSION, &format!("{MARKER} again"), 2, "HEAD");
        let store = one.store();
        git(&store, &["gc", "-q"]);
        let pack = fs::read_dir(format!("{store}/objects/pack")).unwrap();
        let pack = pack.map(|entry| entry.unwrap().path());
        let pack = pack
            .into_iter()
            .find(|path| path.extension().unwrap() == "pack");
        fs::write(pack.unwrap().with_extension("keep"), "").unwrap();
        // It is in a pack and loose now.
        one.did(SESSION, &format!("{MARKER} loose"), 3, "HEAD");
        assert!(one.holds(MARKER));
        let code = Footprint::of(&one.code);

        let source = one.transcript();
        let done = two.purge(one, 0);
        assert!(is(&done, "wasKnown") && !is(&done, "isDryRun"));
        let (snapshots, bytes) = here(&done);
        assert!((1..=3).contains(&snapshots) && bytes > 100, "{done:?}");
        assert_eq!(text(&done, "sourceFile"), source);
        assert_eq!(list(&done, "remotes").len(), 0);

        assert!(!one.holds(MARKER) && one.holds("stays"));
        one.shows_purged();
        assert_eq!(Footprint::of(&one.code), code);
        assert!(fs::read_to_string(source).unwrap().contains(MARKER));
        for state in ["captured", "facts", "sessions", "purging"] {
            let id = key(SESSION).id().as_str().to_string();
            assert!(
                !one.names(&format!("state/{state}")).contains(&id),
                "{state}"
            );
        }
        one.ok(&["verify"]);
        git(&store, &["fsck", "--strict"]);
    }
}

// REQ-PRIV-002: an object that another session has too stays, and that session can be read as before.
#[test]
fn what_another_session_has_too_stays() {
    for git_program in gits() {
        let two = Two::new(git_program);
        let one = &two.a;
        // The same transcript byte for byte, in the refs of both.
        one.did(SESSION, MARKER, 1, "HEAD");
        one.did("codex:7", "shared words", 1, "HEAD");
        let store = one.store();
        let (goes, stays) = (
            crate::sync::session_name(SESSION),
            crate::sync::session_name("codex:7"),
        );
        let path = git(&store, &["ls-tree", "-r", "--name-only", &stays]);
        let path = path
            .lines()
            .find(|path| path.ends_with("/transcript"))
            .unwrap()
            .to_string();
        let blob = git(&store, &["rev-parse", &format!("{stays}:{path}")]);
        let blob = blob.trim();
        let tree = |name: &str| git(&store, &["ls-tree", "-r", name]);
        assert!(!tree(&goes).contains(blob));
        // Its tree gets the file of the other one.
        let index = one.dir.at("index");
        let run = |arguments: &[&str]| {
            let done = Command::new("git")
                .envs([
                    crate::support::ceiling(),
                    ("GIT_INDEX_FILE".into(), index.clone().into()),
                ])
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
                .args(arguments)
                .current_dir(&store)
                .output()
                .unwrap();
            assert!(done.status.success());
            String::from_utf8(done.stdout).unwrap().trim().to_string()
        };
        run(&["read-tree", &goes]);
        run(&[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("100644,{blob},shared"),
        ]);
        let written = run(&["write-tree"]);
        let commit = run(&["commit-tree", "-m", "session", &written]);
        run(&["update-ref", &goes, &commit]);
        assert!(tree(&goes).contains(blob));

        two.purge(one, 0);
        assert!(!one.holds(MARKER) && one.holds("shared words"));
        assert!(git(&store, &["cat-file", "blob", blob]).contains("shared words"));
        assert!(one.ok(&["transcript", "codex:7"]).contains("shared words"));
    }
}

// REQ-PRIV-002, REQ-CAPTURE-005: a key that nobody has seen gets its tombstone, also where no register was, and the session
// is never captured then.
#[test]
fn a_key_that_was_never_seen_is_purged() {
    for fixture in [Fixture::new("sha1"), Fixture::with_store("sha256")] {
        let ran = fixture.run(&["purge", SESSION, "--json"]);
        assert_eq!(ran.status, 0, "{}", ran.err);
        let done = of(&ran, SESSION);
        assert!(!is(&done, "wasKnown"));
        assert_eq!((here(&done), list(&done, "remotes").len()), ((0, 0), 0));
        assert!(done.get("sourceFile").is_none());

        fixture.put(transcript(SESSION, MARKER, 1));
        let ran = fixture.import();
        assert!(ran.out.contains("purged: not captured"), "{ran:?}");
        assert!(!fixture.holds(MARKER));
        let said = fixture.ok(&["purge", SESSION]);
        assert!(said.starts_with("already purged  codex:1"), "{said}");
    }
    let fixture = Fixture::with_store("sha1");
    let said = fixture.ok(&["purge", SESSION]);
    assert_eq!(
        said,
        "purged  codex:1  (no record of it was here, so no remote was asked; it is never recorded in this clone from now on)\n"
    );
}

// REQ-PRIV-002: digits have to name one session. Nothing is written otherwise.
#[test]
fn digits_that_name_no_session_or_two_write_nothing() {
    let ([one, other], digits) = two_alike();
    let (one, other, digits) = (one.as_str(), other.as_str(), digits.as_str());
    let without = Fixture::new("sha1");
    let before = without.everything();
    without.refused(&["purge", "0123abcd"]);
    assert_eq!(without.everything(), before);

    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD", one]);
    fixture.ok(&["link", "HEAD", other]);
    let refs = fixture.refs();
    fixture.refused(&["purge", "0123abcd"]);
    let said = fixture.refused(&["purge", digits]);
    assert!(said.contains(one) && said.contains(other), "{said}");
    fixture.refused(&["purge", "codex"]);
    assert_eq!(fixture.refs(), refs);
    assert_eq!(fixture.names("state/purging"), [""; 0]);
    // More digits name one of them.
    let id = key(one).id().as_str().to_string();
    let ran = fixture.run(&["purge", &id[..16], "--json"]);
    assert_eq!((ran.status, is(&of(&ran, one), "wasKnown")), (0, true));
}

// REQ-PRIV-002: a second purge is no error, and says so.
#[test]
fn a_second_purge_says_that_it_is_purged() {
    let two = Two::with_session("all", gits()[0].clone());
    two.purge(&two.a, 0);
    let (refs, there) = (two.a.refs(), two.refs());
    let ran = two.run(&two.a, &["purge", SESSION]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let lines: Vec<&str> = ran.out.lines().collect();
    assert_eq!(
        lines[..2],
        [
            "already purged  codex:1  (no transcript was in this clone)",
            &format!("origin: done  ({})", two.remote)
        ]
    );
    assert_eq!(two.a.refs(), refs);
    assert_eq!(two.refs(), there);
    assert_eq!(two.a.waits(SESSION), []);
}

// REQ-PRIV-002: a dry run says what there is and where a run would go. Not one byte changes, and no remote is asked.
#[test]
fn a_dry_run_changes_nothing() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let transcript = two.a.place("p/s.jsonl", CLAUDE);
        two.a.stop(1, &claude(CLAUDE_ID), &transcript);
        let (before, there) = (two.a.everything(), two.refs());
        let mut machine = two.machine(&two.a);
        let ran = run_on(&["purge", SESSION, "--dry-run", "--json"], &mut machine);
        assert_eq!(ran.status, 0, "{}", ran.err);
        assert_eq!((two.a.everything(), two.refs()), (before, there));
        for line in &machine.git {
            let is_of_remote = ["ls-remote", " fetch ", " push ", &two.remote];
            assert!(
                !is_of_remote.iter().any(|word| line.contains(word)),
                "{line}"
            );
        }
        let said = of(&ran, SESSION);
        assert!(is(&said, "isDryRun") && is(&said, "wasKnown"));
        // The one of this clone and the one that came with the ref of the remote.
        assert_eq!(here(&said).0, 2);
        let [origin] = &list(&said, "remotes")[..] else {
            panic!("{said:?}");
        };
        assert!(origin.get("result").is_none() && origin.get("error").is_none());
        let urls = origin.get("urls").unwrap();
        let place = Json::String(two.remote.clone());
        for way in ["fetch", "push"] {
            assert_eq!(list(urls, way), std::slice::from_ref(&place));
        }
        let out = two.a.ok(&["purge", SESSION, "--dry-run"]);
        assert!(
            out.starts_with("would purge  codex:1  (2 snapshots"),
            "{out}"
        );
        assert!(out.contains(&format!("\norigin: would be visited  ({})\n", two.remote)));
    }
    // Where no register is, none is made.
    let without = Fixture::new("sha1");
    let before = without.everything();
    without.ok(&["purge", SESSION, "--dry-run"]);
    assert_eq!(without.everything(), before);
}

// REQ-PRIV-002, REQ-CAPTURE-005: the events that wait for the session go with it, those that were set aside too, and the
// events of others stay. One that a hook adds later is dropped by the drain, which reads no transcript for it.
#[test]
fn an_event_that_waits_for_the_session_is_dropped() {
    let fixture = Fixture::with_store("sha1");
    let (session, other) = (claude(CLAUDE_ID), claude("another"));
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    fixture.stop(2, &other, &transcript);
    let queue = format!("{}/events", fixture.register());
    let names = fixture.queued();
    fs::create_dir_all(format!("{queue}/failed")).unwrap();
    for name in &names {
        fs::rename(format!("{queue}/{name}"), format!("{queue}/failed/{name}")).unwrap();
    }
    fixture.ok(&["purge", session.as_str()]);
    assert_eq!(fixture.names("events/failed"), names[1..]);

    let refs = fixture.refs();
    fixture.stop(3, &session, &transcript);
    assert!(fixture.ok(&["status"]).contains("1 event"));
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    assert_eq!(machine.reads_of(&transcript), 0);
    assert_eq!(fixture.queued(), [""; 0]);
    assert_eq!((fixture.refs(), fixture.log()), (refs, String::new()));
}

// REQ-PRIV-002, REQ-LINK-009: digits name a session once, when the command begins. Another writer brings a second session with the
// same digits before the first try is written: the purge goes on with the one that was named, and the other stays.
#[test]
fn digits_name_a_session_once() {
    let ([one, other], digits) = two_alike();
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD", one.as_str()]);
    let (code, name) = (fixture.code.clone(), other.as_str().to_string());
    let mut machine = Disturbed::new(&fixture.code);
    machine.without_locks = true;
    let mut is_first = true;
    machine.meanwhile = Some(Box::new(move || {
        if std::mem::take(&mut is_first) {
            // Another writer that has no lock either.
            let mut other = Disturbed::new(&code);
            other.without_locks = true;
            let ran = run_on(&["link", "HEAD", &name], &mut other);
            assert_eq!(ran.status, 0, "{}", ran.err);
        }
    }));
    let ran = run_on(&["purge", &digits], &mut machine);
    drop(machine);
    // The try that came too late left objects, and without locks nobody deletes one (DECISIONS D89).
    assert_eq!(ran.status, 2, "{}", ran.err);
    let ledger = fixture.ledger();
    let is_purged = [&one, &other].map(|session| {
        let state = ledger.session(session);
        state.is_some_and(|state| state.purged())
    });
    assert_eq!(is_purged, [true, false]);
    assert_eq!(fixture.names("state/purging"), [one.id().as_str()]);
    // Now they name two, and nothing is written.
    let refs = fixture.refs();
    fixture.refused(&["purge", &digits]);
    assert_eq!(fixture.refs(), refs);
}
