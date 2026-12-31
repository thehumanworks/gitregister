//! Which commits `scan` links and which it leaves as they are.

use register_core::event::Phase;
use register_core::ids::CommitId;
use register_kernel::names::session_ref;

use super::{claude_commits, git_at, head, number};
use crate::drain::commits::{BEGIN, commit_in, link, made};
use crate::drain::rewrites::replaced;
use crate::drain::waiting::{at, until_the_commit};
use crate::drain::{CLAUDE, CLAUDE_ID, CODEX, CODEX_ID, claude, codex, name, spoke};
use crate::{Fixture, git, run_on};

/// A repository in which a session of Codex made a commit at second 11 that no hook told of, before the first scan.
fn untold(format: &str) -> (Fixture, CommitId) {
    let fixture = Fixture::with_store(format);
    fixture.begun_at(0);
    let commit = fixture.commit(11, &["x"]);
    fixture.place_codex(fixture.told(CODEX, &commit));
    (fixture, commit)
}

/// Replaces the last commit at a second.
pub fn amend(fixture: &Fixture, seconds: u64) -> CommitId {
    let message = format!("at {seconds}");
    git_at(
        &fixture.code,
        seconds,
        &["commit", "-q", "--amend", "--allow-empty", "-m", &message],
    );
    head(&fixture.code)
}

// REQ-LINK-005, REQ-LINK-008: a commit that came from elsewhere was not made here, whatever files it has. When somebody amends it
// here, the new commit was made here, and the old one still was not.
#[test]
fn a_fetched_commit_is_not_linked() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let elsewhere = fixture.dir.at("elsewhere");
    git("/", &["clone", "-q", &fixture.code, &elsewhere]);
    let fetched = commit_in(&elsewhere, 50, &["beds.txt"]);
    git_at(&fixture.code, 60, &["fetch", "-q", &elsewhere, "main"]);
    git_at(
        &fixture.code,
        60,
        &["merge", "-q", "--ff-only", "FETCH_HEAD"],
    );
    assert_eq!(head(&fixture.code), fetched);
    let session = codex(CODEX_ID);
    fixture.place_codex(fixture.told(CODEX, &fetched));
    let document = fixture.scanned(&[]);
    assert_eq!(number(&document, "sessions.captured"), 1);
    assert_eq!(number(&document, "commits.looked"), 0);
    assert_eq!(fixture.links(&fetched), []);

    let new = amend(&fixture, 100);
    let document = fixture.scanned(&[]);
    assert_eq!(number(&document, "commits.looked"), 1);
    assert_eq!(number(&document, "commits.rewritten"), 1);
    assert_eq!(fixture.links(&fetched), []);
    let edited = link(session, "assisted", &["files:1", "scan"]);
    assert_eq!(fixture.links(&new), [edited]);
}

// REQ-LINEAGE-001: the hook of Git did not get to tell that a commit was amended. Whether the scan before knew the old commit or this
// one finds both, the new one has the link.
#[test]
fn an_amend_that_no_hook_told_of_is_followed() {
    for (format, is_known) in [("sha1", false), ("sha1", true), ("sha256", false)] {
        let (fixture, old) = untold(format);
        if is_known {
            fixture.scan(&[]);
        }
        let new = amend(&fixture, 200);
        let document = fixture.scanned(&[]);
        assert_eq!(number(&document, "commits.rewritten"), 1);
        assert_eq!(number(&document, "commits.unreachable"), 0);
        let session = codex(CODEX_ID);
        let made = link(session.clone(), "agent", &["scan", "tool-commit"]);
        assert_eq!(fixture.links(&old), [made]);
        let copied = link(session, "rewritten", &["rewrite:amend"]);
        assert_eq!(fixture.links(&new), [copied]);
        let again = fixture.scanned(&[]);
        assert_eq!(number(&again, "links"), 0);
    }
}

// REQ-LINEAGE-001: an amend of an amend, all found at once: the links go through to the last one.
#[test]
fn a_chain_of_amends_is_followed_to_its_end() {
    let (fixture, _) = untold("sha1");
    let second = amend(&fixture, 200);
    let third = amend(&fixture, 300);
    assert_ne!(second, third);
    let document = fixture.scanned(&[]);
    assert_eq!(number(&document, "commits.looked"), 3);
    assert_eq!(number(&document, "commits.rewritten"), 2);
    let copied = link(codex(CODEX_ID), "rewritten", &["rewrite:amend"]);
    assert_eq!(fixture.links(&third), [copied]);
}

// REQ-LINEAGE-001 (point 17 of the packet): Git dropped the entry between the two, so the one before the amend names a commit that it did
// not replace. That has another parent, and its links stay its own.
#[test]
fn an_amend_after_a_lost_entry_is_not_followed() {
    let (fixture, own) = untold("sha1");
    let between = fixture.commit(100, &["y"]);
    let new = amend(&fixture, 200);
    git(&fixture.code, &["reflog", "delete", "HEAD@{1}"]);
    let document = fixture.scanned(&[]);
    assert_eq!(number(&document, "commits.rewritten"), 0);
    assert_eq!(fixture.links(&own).len(), 1);
    for commit in [between, new] {
        assert_eq!(fixture.links(&commit), []);
    }
}

// REQ-LINK-008, REQ-CAPTURE-008: the store has a session whose transcript is excluded by now. No new commit is linked to it.
#[test]
fn a_session_that_is_excluded_now_gets_no_link() {
    for is_excluded in [false, true] {
        let (fixture, own) = untold("sha1");
        fixture.scan(&[]);
        if is_excluded {
            fixture.configure("register.exclude", "beds.txt");
        }
        // The file is another one, so it is read again.
        fixture.place_codex(fixture.told(CODEX, &own) + "\n");
        let later = fixture.commit(100, &["beds.txt"]);
        let document = fixture.scanned(&[]);
        let refused = number(&document, "files.refused.excluded");
        assert_eq!(refused, u64::from(is_excluded));
        assert_eq!(fixture.links(&later).is_empty(), is_excluded);
        assert_eq!(fixture.links(&own).len(), 1);
    }
}

// REQ-LINK-005: what a person threw away is not looked at.
#[test]
fn a_commit_that_nothing_reaches_is_left_out() {
    let (fixture, own) = untold("sha1");
    git_at(&fixture.code, 200, &["reset", "-q", "--soft", "HEAD~1"]);
    let document = fixture.scanned(&[]);
    assert_eq!(number(&document, "commits.unreachable"), 1);
    assert_eq!(number(&document, "commits.looked"), 0);
    assert_eq!(fixture.links(&own), []);
    // A tag is enough to reach it.
    git(&fixture.code, &["tag", "kept", own.as_str()]);
    let document = fixture.scanned(&[]);
    assert_eq!(number(&document, "commits.unreachable"), 0);
    assert_eq!(fixture.links(&own).len(), 1);
}

// REQ-LINK-009 (DECISIONS of the packet, point 5): what a person withdrew stays withdrawn, on the commit itself and on the one that
// took its place.
#[test]
fn a_link_that_was_withdrawn_does_not_come_back() {
    let (fixture, old) = untold("sha1");
    let session = codex(CODEX_ID);
    fixture.scan(&[]);
    let ran = fixture.run(&["unlink", old.as_str(), session.as_str()]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(fixture.links(&old), []);
    assert_eq!(number(&fixture.scanned(&[]), "links"), 0);
    assert_eq!(fixture.links(&old), []);
    // Of the new commit it is withdrawn before anybody followed the amend.
    let (fixture, old) = untold("sha1");
    fixture.scan(&[]);
    let new = amend(&fixture, 200);
    for command in ["link", "unlink"] {
        let ran = fixture.run(&[command, new.as_str(), session.as_str()]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    }
    assert_eq!(number(&fixture.scanned(&[]), "links"), 0);
    assert_eq!(fixture.links(&new), []);
    assert_eq!(fixture.links(&old).len(), 1);
}

// REQ-LINK-008, point 5: a commit that the hooks linked gets no second row for having been looked at again, and one that a session
// made none for the files that it wrote too.
#[test]
fn what_the_hooks_recorded_is_not_written_again() {
    // (when the commit was made, its file, the markers of its event, what the drain says)
    let marked = [("codex", Some(CODEX_ID))];
    for (seconds, file, markers, kind, evidence) in [
        (11, "x", &[][..], "agent", "tool-commit"),
        (100, "beds.txt", &[], "assisted", "files:1"),
        // A scan sees no marker. It would say that the session wrote a file of the commit.
        (100, "beds.txt", &marked, "agent", "env:codex"),
    ] {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(0);
        let commit = fixture.commit(seconds, &[file]);
        let session = codex(CODEX_ID);
        let transcript = fixture.place_codex(fixture.told(CODEX, &commit));
        fixture.stop(1, &session, &transcript);
        fixture.queue(2, made(&fixture.code, seconds, &commit, markers));
        fixture.drain();
        let before = fixture.links(&commit);
        let [(_, found, tags)] = &before[..] else {
            panic!("{before:?}");
        };
        assert!(found == kind && tags[0] == evidence, "{before:?}");
        let document = fixture.scanned(&[]);
        assert_eq!(number(&document, "commits.looked"), 1);
        assert_eq!(number(&document, "links"), 0, "{kind}");
        assert_eq!(fixture.links(&commit), before);
        // Nor when a person has withdrawn it.
        let ran = fixture.run(&["unlink", commit.as_str(), session.as_str()]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert_eq!(number(&fixture.scanned(&[]), "links"), 0, "{kind}");
        assert_eq!(fixture.links(&commit), []);
    }
}

// REQ-LINK-008: that is about one session. What is known of another hides nothing.
#[test]
fn a_link_of_one_session_hides_none_of_another() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let commit = fixture.commit(100, &["beds.txt", "beds/north.txt"]);
    let first = codex(CODEX_ID);
    let transcript = fixture.place_codex(fixture.told(CODEX, &commit));
    fixture.stop(1, &first, &transcript);
    fixture.queue_commit(2, 100, &commit);
    fixture.drain();
    assert_eq!(fixture.links(&commit).len(), 1);
    fixture.place_claude(fixture.told(CLAUDE, &commit));
    assert_eq!(number(&fixture.scanned(&[]), "links"), 1);
    let expected = [
        link(claude(CLAUDE_ID), "assisted", &["files:1", "scan"]),
        link(first, "assisted", &["files:1"]),
    ];
    let mut found = fixture.links(&commit);
    found.sort();
    assert_eq!(found, expected);
}

// REQ-LINEAGE-001: the event of an amend that a drain handled leaves nothing for the scan to do.
#[test]
fn an_amend_that_a_hook_told_of_is_not_followed_again() {
    let (fixture, old) = untold("sha1");
    fixture.scan(&[]);
    let new = amend(&fixture, 200);
    let pair = [(old, new.clone())];
    let how = register_core::record::Rewrite::Amend;
    fixture.queue(1, replaced(&fixture, 200, how, &pair));
    fixture.drain();
    let before = fixture.links(&new);
    assert_eq!(before.len(), 1);
    assert_eq!(number(&fixture.scanned(&[]), "links"), 0);
    assert_eq!(fixture.links(&new), before);
}

// REQ-PRIV-004, REQ-LINK-008: a purge ended before it took the ref of the session away. The ledger says that the session is purged, and
// that counts.
#[test]
fn a_purged_session_whose_ref_is_left_gets_no_link() {
    let (fixture, _) = untold("sha1");
    fixture.scan(&[]);
    let session = codex(CODEX_ID);
    let of_it = session_ref(session.id().as_str()).unwrap();
    let kept = git(fixture.store(), &["rev-parse", &of_it]);
    fixture.purge(&session);
    git(fixture.store(), &["update-ref", &of_it, kept.trim()]);
    let later = fixture.commit(100, &["beds.txt"]);
    let document = fixture.scanned(&[]);
    assert_eq!(number(&document, "sessions.purged"), 1);
    assert_eq!(number(&document, "links"), 0);
    assert_eq!(fixture.links(&later), []);
}

// REQ-LINK-005, point 6: a session of last season has nothing to do with the commit of a file that it wrote once.
#[test]
fn a_session_counts_for_thirty_days() {
    const DAY: u64 = 86_400;
    // Its last entry is of second 90.
    for (seconds, is_linked) in [(90 + 30 * DAY, true), (91 + 30 * DAY, false)] {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(0);
        let commit = fixture.commit(seconds, &["beds.txt"]);
        fixture.place_codex(fixture.told(CODEX, &commit));
        let mut machine = fixture.scanner();
        machine.now += 40 * DAY * 1_000_000_000;
        let ran = crate::run_on(&["scan"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert_eq!(!fixture.links(&commit).is_empty(), is_linked, "{seconds}");
    }
}

// REQ-CAPTURE-007, REQ-LINK-008 (ARCHITECTURE section 5.10): the commits of every worktree are looked at, by what was made there and with
// the sessions that worked there.
#[test]
fn the_commits_of_every_worktree_are_found() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let tree = fixture.dir.at("tree");
    git(&fixture.code, &["worktree", "add", "-q", "--detach", &tree]);
    let own = commit_in(&tree, 11, &["x"]);
    git(&fixture.code, &["branch", "kept", own.as_str()]);
    let transcript = claude_commits().replace("/work/garden", &tree);
    let transcript = transcript.replace("3f78685", &own.as_str()[..7]);
    let name = format!("p/../{}/{CLAUDE_ID}.jsonl", fixture.project(&tree));
    fixture.place_at(&name, 700, transcript);
    let other = fixture.commit(12, &["y"]);
    fixture.place_codex(fixture.told(CODEX, &other));
    let document = fixture.scanned(&[]);
    assert_eq!(number(&document, "sessions.captured"), 2);
    for (commit, session) in [(own, claude(CLAUDE_ID)), (other, codex(CODEX_ID))] {
        let made = link(session, "agent", &["scan", "tool-commit"]);
        assert_eq!(fixture.links(&commit), [made]);
    }
}

// REQ-CAPTURE-007: an agent worked in a worktree of its own, and somebody deleted the directory without a word to Git. The commits are in
// a branch, and the reflog that says who made them is still there.
#[test]
fn the_commits_of_a_worktree_that_was_deleted_are_found() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let tree = fixture.dir.at("tree");
    git(
        &fixture.code,
        &["worktree", "add", "-q", "-b", "kept", &tree],
    );
    let own = commit_in(&tree, 11, &["x"]);
    let transcript = CODEX.replace("/work/garden", &tree);
    fixture.place_codex(transcript.replace("3f78685", &own.as_str()[..7]));
    std::fs::remove_dir_all(&tree).unwrap();
    let document = fixture.scanned(&[]);
    assert_eq!(number(&document, "sessions.captured"), 1);
    let made = link(codex(CODEX_ID), "agent", &["scan", "tool-commit"]);
    assert_eq!(fixture.links(&own), [made]);
}

// REQ-LINK-008, REQ-PRIV-001 (ARCHITECTURE section 5.2): the marker of a commit names one session, and the output of another one shows its
// ID. The marker says nothing for the other one, also when the named session is not recorded: nobody knows it yet, the user excluded it,
// or it was purged. And the scan writes no link that names it, unless the ledger has it, such as from another clone.
#[test]
fn a_marker_counts_for_nobody_but_the_session_that_it_names() {
    const NAMED: &str = "0a1b2c3d-1c2d-4e3f-8a9b-0c1d2e3f4a5b";
    for state in ["unknown", "excluded", "purged", "of another clone"] {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(0);
        let commit = fixture.commit(11, &["x"]);
        // The commit waits for a session that is open and says nothing.
        let idle = codex(CODEX_ID);
        let text = fixture.told(CODEX, &commit);
        let transcript = fixture.place_codex(until_the_commit(&text));
        let say = |at, phase| spoke(&fixture.code, BEGIN + at, phase, &idle, &transcript);
        fixture.queue(1, say(8, Phase::Start));
        let markers = [("claude-code", Some(NAMED))];
        fixture.queue(2, made(&fixture.code, 11, &commit, &markers));
        fixture.queue(3, say(12, Phase::Stop));
        if matches!(state, "excluded" | "of another clone") {
            let of_named = fixture.told(CLAUDE, &commit).replace(CLAUDE_ID, NAMED);
            let name = format!("p/../{}/{NAMED}.jsonl", fixture.project(&fixture.code));
            let path = fixture.place_at(&name, 700, of_named);
            if state == "of another clone" {
                assert_eq!(fixture.run(&["import", &path]).status, 0);
                let name = session_ref(claude(NAMED).id().as_str()).unwrap();
                git(fixture.store(), &["update-ref", "-d", &name]);
                std::fs::remove_file(path).unwrap();
            }
        }
        if state == "excluded" {
            fixture.configure("register.exclude", "beds/");
        }
        fixture.drain_with(&mut at(&fixture, 20));
        assert_eq!(fixture.queued(), [name(2)], "{state}");
        assert_eq!(fixture.links_at(&commit, 21), [], "{state}");
        if state == "purged" {
            fixture.purge(&claude(NAMED));
        }
        let maker = fixture.told(&claude_commits(), &commit);
        fixture.place_claude(maker.replace("/beds/north.txt", "/north.txt"));
        let mut machine = at(&fixture, 100);
        machine.drains = true;
        let ran = run_on(&["scan"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        let expected = link(claude(CLAUDE_ID), "agent", &["scan", "tool-commit"]);
        let of_named = match state {
            "of another clone" => vec![link(claude(NAMED), "agent", &["env:claude-code"])],
            _ => Vec::new(),
        };
        let after = fixture.links_at(&commit, 101);
        assert_eq!(after, [of_named, vec![expected]].concat(), "{state}");
    }
}

// REQ-LINK-008 (ARCHITECTURE section 5.3): the marker names a session of which nobody knows the transcript yet. For a day the words of
// another session's command prove nothing, because the named one can have made the commit, and the text says that the commit waits.
#[test]
fn words_alone_do_not_count_while_the_named_session_is_unknown() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let commit = fixture.commit(11, &["x"]);
    let markers = [("claude-code", Some("0a1b2c3d-1c2d-4e3f-8a9b-0c1d2e3f4a5b"))];
    fixture.queue(1, made(&fixture.code, 11, &commit, &markers));
    fixture.drain_with(&mut at(&fixture, 20));
    assert_eq!(fixture.queued(), [name(1)]);
    let words = claude_commits().replace("[main 3f78685] x", "done");
    fixture.place_claude(fixture.told(&words, &commit));
    let scan = |seconds| {
        let mut machine = at(&fixture, seconds);
        machine.drains = true;
        let ran = run_on(&["scan"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        ran.out.contains("1 commit waits for a session")
    };
    assert!(scan(100));
    assert_eq!(fixture.links_at(&commit, 101), []);
    assert!(!scan(90_000));
    let expected = link(claude(CLAUDE_ID), "agent", &["scan", "tool-commit"]);
    assert_eq!(fixture.links_at(&commit, 90_001), [expected]);
}
