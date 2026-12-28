//! What `scan` prints (ARCHITECTURE section 7.5, FORMATS section 8).

use register_core::json::Json;

use super::traces::waits;
use super::{number, rollout};
use crate::drain::CODEX;
use crate::drain::waiting::at;
use crate::{Fixture, run_on};

fn keys(of: &Json) -> Vec<&str> {
    let Json::Object(members) = of else {
        panic!("{of:?}");
    };
    members.iter().map(|(name, _)| name.as_ref()).collect()
}

fn found() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let commit = fixture.commit(11, &["x"]);
    fixture.commit(100, &["beds.txt"]);
    fixture.place_codex(fixture.told(CODEX, &commit));
    fixture
}

// FORMATS section 8: the members of the document, and those of a session as `sessions` has them.
#[test]
fn the_document_has_the_members_of_its_format() {
    let fixture = found();
    let document = fixture.scanned(&[]);
    assert_eq!(
        keys(&document),
        [
            "since", "isDryRun", "files", "sessions", "commits", "links", "captured"
        ]
    );
    let of = |name: &str| document.get(name).unwrap().clone();
    assert_eq!(keys(&of("files")), ["opened", "notOpened", "refused"]);
    assert_eq!(
        keys(of("files").get("refused").unwrap()),
        ["tooLarge", "excluded", "compressed", "unreadable", "newer"]
    );
    assert_eq!(
        keys(&of("sessions")),
        [
            "captured",
            "grown",
            "unchanged",
            "elsewhere",
            "before",
            "purged",
            "isPaused"
        ]
    );
    assert_eq!(keys(&of("commits")), ["looked", "unreachable", "rewritten"]);
    assert_eq!(of("since").as_str(), Some("2026-11-03T08:00:00Z"));
    assert_eq!(of("isDryRun"), Json::Bool(false));
    let listed = fixture.run(&["sessions", "--json"]).json();
    let Some(Json::Array(sessions)) = listed.get("sessions") else {
        panic!("{listed:?}");
    };
    assert_eq!(of("captured"), Json::Array(sessions.clone()));
    let all = fixture.scanned(&["--since", "all"]);
    assert_eq!(all.get("since"), Some(&Json::Null));
}

// REQ-CAPTURE-007: a dry run leaves every byte as it was, and has the numbers of the run that follows.
#[test]
fn a_dry_run_changes_nothing_and_says_what_would_be() {
    let fixture = found();
    let before = fixture.everything();
    let text = fixture.scan(&["--dry-run"]);
    let dry = fixture.scanned(&["--dry-run"]);
    let after = fixture.everything();
    assert!(before == after, "{}", crate::differences(&before, &after));
    assert!(
        text.out
            .contains("Nothing was changed: these are the numbers of a dry run."),
        "{}",
        text.out
    );
    assert!(text.out.contains("2 links would be added"), "{}", text.out);
    let real = fixture.scanned(&[]);
    for name in keys(&real) {
        if name != "isDryRun" {
            assert_eq!(dry.get(name), real.get(name), "{name}");
        }
    }
    assert_eq!(dry.get("isDryRun"), Some(&Json::Bool(true)));
}

// REQ-CAPTURE-007: the text of a scan, line by line.
#[test]
fn the_text_has_a_line_for_each_session_and_the_numbers() {
    let fixture = found();
    let text = fixture.scan(&[]).out;
    let listed = fixture.run(&["sessions"]).out;
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(Some(lines[0]), listed.lines().next());
    assert_eq!(
        lines[1..],
        [
            "Read 1 transcript from 2026-11-03 08:00 UTC on.",
            "Sessions: 1 captured, 0 grown, 0 unchanged, 0 of elsewhere.",
            "Commits: 2 looked at, 2 links added.",
        ]
    );
    let all = fixture.scan(&["--since", "all"]).out;
    assert!(all.starts_with("Read 1 transcript of any age.\n"), "{all}");
}

// REQ-CAPTURE-007: a value that says no time is refused with the three forms, and so is a register of which nobody knows when it began.
#[test]
fn a_wrong_bound_is_refused() {
    let fixture = Fixture::with_store("sha1");
    let before = fixture.everything();
    for arguments in [
        &["scan"][..],
        &["scan", "--since", "yesterday"],
        &["scan", "--since", ""],
    ] {
        let ran = run_on(arguments, &mut fixture.scanner());
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        for form in [" 2026-12-01 ", " 2026-12-01T09:30:00+01:00,", " all."] {
            assert!(ran.err.contains(form), "{}", ran.err);
        }
        assert!(!ran.err.contains("yesterday"), "{}", ran.err);
    }
    assert!(before == fixture.everything());
}

// REQ-CAPTURE-007: whoever waits for more than a thousand files is told so before it begins, and never what is in them.
#[test]
fn a_long_look_is_announced() {
    for (count, is_told) in [(1000, false), (1001, true)] {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(0);
        for number in 0..count {
            let name = rollout(&format!("{number:08}-1400-7c2b-9d3e-4f5a6b7c8d9e"));
            fixture.place_at(&name, 700, "");
        }
        let ran = run_on(&["scan", "--json"], &mut fixture.scanner());
        assert_eq!(ran.status, 0);
        assert_eq!(number(&ran.json(), "files.opened"), count);
        let words = "gitregister: 1,001 transcripts are read to find those of this repository, which can take some minutes.\n";
        assert_eq!(ran.err, if is_told { words } else { "" });
    }
}

// Point 12 of the packet: how many commits wait, only when there are any, and nothing of it in the document.
#[test]
fn commits_that_wait_have_a_line() {
    let (fixture, _, _) = waits();
    let ran = |arguments: &[&str]| {
        let mut machine = at(&fixture, 40);
        machine.drains = true;
        let ran = run_on(arguments, &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        ran.out
    };
    let words = "1 commit waits for a session that is still open or that could not be read yet. Run 'gitregister scan' again later.";
    let text = ran(&["scan"]);
    assert!(text.lines().any(|line| line == words), "{text}");
    assert!(!ran(&["scan", "--json"]).contains("wait"));
    // A day later nobody is waited for.
    let text = fixture.scan(&[]).out;
    assert!(!text.contains("waits for a session"), "{text}");
}

// REQ-CAPTURE-007: what a scan did not look at is said: older commits when the reflog is long, and the sessions of Antigravity.
#[test]
fn what_was_not_looked_at_is_said() {
    let fixture = found();
    let reflog = format!("{}/.git/logs/HEAD", fixture.code);
    let entries = std::fs::read_to_string(&reflog).unwrap();
    let last = entries
        .lines()
        .last()
        .unwrap()
        .replace("commit: work", "checkout: moving");
    let cut = "The newest 10,000 entries of the reflog do not go back that far, so older commits were not looked at.";
    let of_antigravity = "No sessions are found for Antigravity: its files do not say where they worked. 'gitregister import <file>' takes one.";
    let says = |words: &str| {
        let text = fixture.scan(&["--dry-run"]).out;
        text.lines().any(|line| line == words)
    };
    assert!(!says(cut) && !says(of_antigravity));
    crate::write(
        &reflog,
        (entries + &format!("{last}\n").repeat(10_000)).as_bytes(),
    );
    assert!(says(cut));
    std::fs::create_dir_all(fixture.dir.at("home/.gemini/antigravity/brain")).unwrap();
    assert!(says(of_antigravity));
}

// REQ-NFR-004: when somebody else keeps the lock, the scan says so and has stored nothing.
#[test]
fn a_lock_that_somebody_keeps_ends_the_scan() {
    let fixture = found();
    let before = fixture.refs();
    let mut machine = fixture.scanner();
    machine.busy = 1_000_000;
    let ran = run_on(&["scan"], &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert_eq!(ran.err, crate::REFUSED);
    assert_eq!(fixture.refs(), before);
}
