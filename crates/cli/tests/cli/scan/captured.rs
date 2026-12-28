//! The sessions that `scan` finds without a hook, and the commits that it links them to.

use std::fs;

use register_core::ids::SessionKey;
use register_core::json::Json;
use register_core::record::Scope;
use register_kernel::names::LEDGER_REF;

use super::{claude_commits, number, rollout};
use crate::drain::commits::{BEGIN, link};
use crate::drain::parts::{names, next};
use crate::drain::{
    CLAUDE, CLAUDE_ID, CLAUDE_SUB, CODEX, CODEX_ID, CODEX_SUB, CODEX_SUB_ID, claude, codex,
};
use crate::import::packed;
use crate::{Fixture, git, run_on};

/// The numbers of the sessions in a document: captured, grown, unchanged, elsewhere, before and purged.
pub fn sessions(document: &Json) -> [u64; 6] {
    let of = |name: &str| number(document, &format!("sessions.{name}"));
    [
        "captured",
        "grown",
        "unchanged",
        "elsewhere",
        "before",
        "purged",
    ]
    .map(of)
}

/// Every object of the store in one text.
fn objects(fixture: &Fixture) -> String {
    let all = ["cat-file", "--batch-all-objects", "--batch"];
    let output = std::process::Command::new("git")
        .args(all)
        .current_dir(fixture.store())
        .envs([crate::support::ceiling()])
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8_lossy(&output.stdout).into_owned()
}

// REQ-CAPTURE-007, REQ-LINK-007, REQ-LINK-008: a session that no hook told of made a commit, and a person commits a file later that
// it edited. Of both agents and in both object formats. Codex compresses a file that is some days old.
#[test]
fn a_session_without_hooks_is_found_with_its_commits() {
    for (format, session, text, file, is_packed) in [
        (
            "sha1",
            claude(CLAUDE_ID),
            claude_commits(),
            "beds/north.txt",
            false,
        ),
        (
            "sha256",
            claude(CLAUDE_ID),
            claude_commits(),
            "beds/north.txt",
            false,
        ),
        (
            "sha1",
            codex(CODEX_ID),
            CODEX.to_string(),
            "beds.txt",
            false,
        ),
        (
            "sha256",
            codex(CODEX_ID),
            CODEX.to_string(),
            "beds.txt",
            true,
        ),
    ] {
        let fixture = Fixture::with_store(format);
        fixture.begun_at(0);
        let own = fixture.commit(11, &["x"]);
        let later = fixture.commit(100, &[file]);
        let text = fixture.told(&text, &own);
        match (session.provider(), is_packed) {
            ("claude-code", _) => fixture.place_claude(&text),
            (_, false) => fixture.place_codex(&text),
            (_, true) => {
                let name = format!("{}.zst", rollout(CODEX_ID));
                fixture.place_at(&name, 700, packed(&fixture, &text))
            }
        };
        let document = fixture.scanned(&[]);
        assert_eq!(sessions(&document), [1, 0, 0, 0, 0, 0]);
        assert_eq!(number(&document, "links"), 2);
        assert_eq!(number(&document, "commits.looked"), 2);
        assert_eq!(fixture.stored(&session), [text]);
        assert_eq!(fixture.stated(&session), (Scope::Repo, None));
        let made = link(session.clone(), "agent", &["scan", "tool-commit"]);
        assert_eq!(fixture.links(&own), [made]);
        let edited = link(session.clone(), "assisted", &["files:1", "scan"]);
        assert_eq!(fixture.links(&later), [edited]);
        // No hook told of it, so nothing says that it is open.
        let id = session.id().as_str();
        let states = [format!("captured/{id}"), format!("facts/{id}")];
        assert_eq!(fixture.states(), states);
        assert_eq!(fixture.log(), "");
    }
}

// REQ-CAPTURE-010: sub-agents come with the session that started them, whether their files lie beside its own or among all others.
#[test]
fn sub_agents_are_found_with_their_session() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let own = fixture.commit(602, &["x"]);
    fixture.place_claude(fixture.told(CLAUDE, &own));
    let sub = format!(
        "p/../{}/{CLAUDE_ID}/subagents/agent-a1b2c3d4e5f60718.jsonl",
        fixture.project(&fixture.code)
    );
    fixture.place_at(&sub, 700, fixture.told(CLAUDE_SUB, &own));
    fixture.place_codex(fixture.told(CODEX, &own));
    fixture.place_at(&rollout(CODEX_SUB_ID), 4000, fixture.told(CODEX_SUB, &own));
    let document = fixture.scanned(&[]);
    assert_eq!(sessions(&document), [4, 0, 0, 0, 0, 0]);
    let claude_sub = claude(&format!("{CLAUDE_ID}.a1b2c3d4e5f60718"));
    for (sub, parent) in [
        (claude_sub.clone(), claude(CLAUDE_ID)),
        (codex(CODEX_SUB_ID), codex(CODEX_ID)),
    ] {
        assert_eq!(fixture.stated(&sub), (Scope::Repo, Some(parent)));
    }
    let made = link(claude_sub, "agent", &["scan", "tool-commit"]);
    assert_eq!(fixture.links(&own), [made]);
}

// REQ-CAPTURE-007, REQ-NFR-008: a project beside this one whose name begins the same, and a thread of Codex, whose name says nothing.
// They are counted, and not one byte of them is anywhere.
#[test]
fn of_a_session_of_elsewhere_there_is_only_a_number() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let other = format!("{}-other", fixture.code);
    fs::create_dir_all(&other).unwrap();
    let secret = |text: &str| {
        let text = text.replace("/work/garden", &other);
        text.replace("watering", "zanzibar")
    };
    assert!(secret(CLAUDE).contains("zanzibar") && secret(CODEX).contains("zanzibar"));
    let name = format!("p/../{}/{CLAUDE_ID}.jsonl", fixture.project(&other));
    fixture.place_at(&name, 700, secret(CLAUDE));
    fixture.place_codex(secret(CODEX));
    let before = fixture.everything();
    for arguments in [
        &["--dry-run"][..],
        &["--dry-run", "--json"],
        &[],
        &["--json"],
    ] {
        let ran = fixture.scan(arguments);
        for word in ["zanzibar", "proj", "-other", CLAUDE_ID, CODEX_ID] {
            assert!(!ran.out.contains(word), "{word}: {}", ran.out);
        }
    }
    let document = fixture.scanned(&[]);
    assert_eq!(sessions(&document), [0, 0, 0, 2, 0, 0]);
    assert_eq!(fixture.refs(), "");
    let ids = [claude(CLAUDE_ID), codex(CODEX_ID)].map(|one| one.id().as_str().to_string());
    for word in ["zanzibar", "code-other", &ids[0], &ids[1]] {
        assert!(!objects(&fixture).contains(word), "{word}");
        for (path, content) in fixture.everything() {
            let content = String::from_utf8_lossy(&content).into_owned();
            let is_there = content.contains(word) || path.to_string_lossy().contains(word);
            assert!(!is_there, "{word} in {}", path.display());
        }
    }
    let new = fixture.everything();
    let changed = crate::differences(&before, &new);
    let is_lock = |line: &str| line.contains("/lock");
    assert!(changed.lines().all(is_lock), "{changed}");
}

// REQ-CAPTURE-007: a session that worked here and in another place is captured, and marked so that it is not shared by itself.
#[test]
fn a_session_that_worked_outside_too_is_mixed() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let own = fixture.commit(11, &["x"]);
    let text = fixture.told(CODEX, &own);
    let edit = format!("{}/plan.txt", fixture.code);
    assert!(text.contains(&edit));
    fixture.place_codex(text.replace(&edit, "/elsewhere/plan.txt"));
    let document = fixture.scanned(&[]);
    assert_eq!(sessions(&document), [1, 0, 0, 0, 0, 0]);
    assert_eq!(fixture.stated(&codex(CODEX_ID)), (Scope::Mixed, None));
    assert_eq!(fixture.links(&own).len(), 1);
}

// REQ-CAPTURE-007: a session that was never in a directory of this repository, and wrote a file here.
#[test]
fn a_session_that_only_wrote_a_file_here_is_found() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let later = fixture.commit(100, &["beds.txt"]);
    let written = format!("{}/beds.txt", fixture.code);
    fixture.place_codex(CODEX.replace("/work/garden/beds.txt", &written));
    assert_eq!(sessions(&fixture.scanned(&[])), [1, 0, 0, 0, 0, 0]);
    assert_eq!(fixture.stated(&codex(CODEX_ID)), (Scope::Mixed, None));
    let edited = link(codex(CODEX_ID), "assisted", &["files:1", "scan"]);
    assert_eq!(fixture.links(&later), [edited]);
}

// REQ-CAPTURE-007: what was before `init` is only taken when somebody says so, and the text says how.
#[test]
fn what_was_before_init_has_to_be_asked_for() {
    let taken = |init: u64, arguments: &[&str]| {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(init);
        let own = fixture.commit(11, &["x"]);
        fixture.place_codex(fixture.told(CODEX, &own));
        let text = fixture.scan(&[arguments, &["--dry-run"]].concat()).out;
        let document = fixture.scanned(arguments);
        let links = fixture.links(&own).len();
        (sessions(&document), links, text)
    };
    // It began at the first second, and its file was changed after the bound.
    assert_eq!(taken(1, &[]).0, [1, 0, 0, 0, 0, 0]);
    let (numbers, links, text) = taken(2, &[]);
    assert_eq!((numbers, links), ([0, 0, 0, 0, 1, 0], 0));
    let words = "1 session of this repository began before that and was not taken. To take them too: --since 2026-11-03, or --since all.";
    assert!(text.contains(words), "{text}");
    // The file was changed before the bound, so nobody knows whose it is.
    let (numbers, links, text) = taken(1000, &[]);
    assert_eq!((numbers, links), ([0; 6], 0));
    assert!(text.contains("; 1 last changed before that."), "{text}");
    assert!(text.contains(OLDER), "{text}");
    for since in ["2026-11-03", "2026-11-03T09:00:00+01:00", "all"] {
        let (numbers, links, text) = taken(1000, &["--since", since]);
        assert_eq!((numbers, links), ([1, 0, 0, 0, 0, 0], 1), "{since}");
        assert!(!text.contains("--since"), "{text}");
    }
}

/// What a scan says that has not looked at everything and knows of no day to name.
const OLDER: &str = "\nOlder sessions were not looked at. To take them too: --since all.\n";

// REQ-CAPTURE-007: who installs gitregister and scans at once finds nothing, and is told how to go further back. That is so when nothing
// was found at all, because the days of Codex before the bound are not even listed, and when files were left for their age beside a
// session that was found. With everything looked at there is no further back.
#[test]
fn whoever_finds_nothing_is_told_how_to_look_further_back() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(500);
    let says = |arguments: &[&str]| {
        let text = fixture.scan(&[&["--dry-run"], arguments].concat()).out;
        assert!(!text.contains("began before that"), "{text}");
        text.contains(OLDER)
    };
    assert!(says(&[]) && says(&["--since", "2026-11-03"]) && !says(&["--since", "all"]));
    // One of elsewhere is none of this repository.
    fixture.place_codex(CODEX);
    assert!(says(&[]) && !says(&["--since", "all"]));
    fixture.place_codex(CODEX.replace("/work/garden", &fixture.code));
    assert!(!says(&["--since", "2026-11-03"]));
    let old = format!("p/../{}/{CLAUDE_ID}.jsonl", fixture.project(&fixture.code));
    // The day before.
    let path = fixture.place_at(&old, 0, CLAUDE);
    let before = std::time::UNIX_EPOCH + std::time::Duration::from_secs(BEGIN - 86_400);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(before).unwrap();
    assert!(says(&["--since", "2026-11-03"]) && !says(&["--since", "all"]));
}

// REQ-CAPTURE-007, REQ-CAPTURE-005: Codex goes on with a thread in the directory of the day on which it began. A plain scan lists no days
// from before the bound, and finds one that is recorded by what this clone noted of it. Of one that is not recorded it knows nothing.
#[test]
fn a_recorded_thread_of_an_earlier_day_is_found_when_it_goes_on() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(200_000);
    let text = CODEX.replace("/work/garden", &fixture.code);
    let other = "01a1a06c-1400-7c2b-9d3e-000000000000";
    let of_other = text.replace(CODEX_ID, other);
    let scan = |arguments: &[&str]| {
        let mut machine = fixture.scanner();
        machine.now += 300_000 * 1_000_000_000;
        let ran = run_on(&[&["scan", "--json"], arguments].concat(), &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let document = ran.json();
        assert_eq!(number(&document, "files.notOpened"), 0);
        let opened = number(&document, "files.opened");
        (opened, sessions(&document))
    };
    fixture.place_codex(&text);
    assert_eq!(scan(&["--since", "2026-11-03"]), (1, [1, 0, 0, 0, 0, 0]));
    assert_eq!(scan(&[]), (0, [0; 6]));
    let grown = text + "\n";
    fixture.place_at(&rollout(CODEX_ID), 250_000, &grown);
    fixture.place_at(&rollout(other), 250_000, of_other);
    assert_eq!(scan(&[]), (1, [0, 1, 0, 0, 0, 0]));
    assert_eq!(fixture.stored(&codex(CODEX_ID)), [grown]);
    assert_eq!(scan(&[]), (1, [0, 0, 1, 0, 0, 0]));
}

// REQ-CAPTURE-007: the day that the text names is the one on which the earliest of them began, whichever is read first, so that who
// copies it gets them all.
#[test]
fn the_day_to_ask_for_is_that_of_the_earliest() {
    for (of_claude, of_codex, day) in [
        ("2026-10-31", "2026-11-03", "2026-10-31"),
        ("2026-11-03", "2026-10-30", "2026-10-30"),
    ] {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(600);
        let text = |text: &str, day| {
            let text = text.replace("/work/garden", &fixture.code);
            text.replace("2026-11-03", day)
        };
        fixture.place_claude(text(CLAUDE, of_claude));
        fixture.place_codex(text(CODEX, of_codex));
        let ran = fixture.scan(&["--dry-run"]).out;
        let words = format!(
            "2 sessions of this repository began before that and were not taken. To take them too: --since {day}, or --since all."
        );
        assert!(ran.contains(&words), "{ran}");
        let document = fixture.scanned(&["--since", day]);
        assert_eq!(sessions(&document), [2, 0, 0, 0, 0, 0]);
    }
}

// REQ-CAPTURE-007, REQ-CAPTURE-005: the bound is about sessions that nobody knows here. One that the register has goes on being recorded
// whatever the bound is, also where there are no locks and so no file says that it was captured, and only the others are counted.
#[test]
fn a_session_that_is_recorded_is_taken_whatever_the_bound_is() {
    for without_locks in [false, true] {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(600);
        let own = fixture.commit(11, &["x"]);
        let text = fixture.told(CODEX, &own);
        fixture.place_codex(&text);
        let scan = |arguments: &[&str]| {
            let mut machine = fixture.scanner();
            machine.without_locks = without_locks;
            let ran = run_on(&[&["scan", "--json"], arguments].concat(), &mut machine);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""));
            sessions(&ran.json())
        };
        assert_eq!(scan(&[]), [0, 0, 0, 0, 1, 0]);
        assert_eq!(scan(&["--since", "2026-11-03"]), [1, 0, 0, 0, 0, 0]);
        assert_eq!(scan(&[]), [0, 0, 1, 0, 0, 0]);

        let grown = [&text, "\n"].concat();
        fixture.place_codex(&grown);
        fixture.place_claude(CLAUDE.replace("/work/garden", &fixture.code));
        assert_eq!(scan(&["--dry-run"]), [0, 1, 0, 0, 1, 0]);
        assert_eq!(scan(&[]), [0, 1, 0, 0, 1, 0]);
        assert_eq!(fixture.stored(&codex(CODEX_ID)), [grown]);
        assert!(fixture.current(&claude(CLAUDE_ID)).is_empty());
        // What was purged is known too, and is not one that the bound kept out.
        fixture.purge(&codex(CODEX_ID));
        assert_eq!(scan(&[]), [0, 0, 0, 0, 1, 1]);
    }
}

// REQ-CAPTURE-007: a thread that a person archived, and one whose plain file Codex has not removed yet when it compressed it.
#[test]
fn a_thread_is_one_session_wherever_its_files_are() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let own = fixture.commit(11, &["x"]);
    let text = fixture.told(CODEX, &own);
    let name = rollout(CODEX_ID);
    let archived = name.replace("c/2026/11/03/", "c/../archived_sessions/");
    let packed = packed(&fixture, &text);
    fixture.place_at(&archived, 700, &text);
    fixture.place_at(&name, 700, &text);
    fixture.place_at(&format!("{name}.zst"), 700, &packed);
    let document = fixture.scanned(&[]);
    assert_eq!(sessions(&document), [1, 0, 0, 0, 0, 0]);
    assert_eq!(number(&document, "files.opened"), 2);
    assert_eq!(fixture.stored(&codex(CODEX_ID)), [text]);
    assert_eq!(fixture.links(&own).len(), 1);
}

// REQ-CAPTURE-005: another scan finds nothing new, so it writes nothing and says so. When the session goes on, it finds that.
#[test]
fn a_second_scan_changes_nothing() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        fixture.begun_at(0);
        let own = fixture.commit(11, &["x"]);
        let text = fixture.told(CODEX, &own);
        fixture.place_codex(&text);
        fixture.scan(&[]);
        let ledger = || git(fixture.store(), &["rev-parse", LEDGER_REF]);
        let before = (ledger(), fixture.everything());
        let document = fixture.scanned(&[]);
        assert_eq!(sessions(&document), [0, 0, 1, 0, 0, 0]);
        assert_eq!(number(&document, "files.opened"), 1);
        assert_eq!(number(&document, "links"), 0);
        assert_eq!(document.get("captured"), Some(&Json::Array(Vec::new())));
        let after = (ledger(), fixture.everything());
        assert!(
            before == after,
            "{}",
            crate::differences(&before.1, &after.1)
        );
        let said = fixture.scan(&[]).out;
        assert!(said.contains("0 captured, 0 grown, 1 unchanged"), "{said}");
        assert!(said.contains("0 links added"), "{said}");

        let session: SessionKey = codex(CODEX_ID);
        fixture.place_codex([&text, "\n"].concat());
        let document = fixture.scanned(&[]);
        assert_eq!(sessions(&document), [0, 1, 0, 0, 0, 0]);
        assert_eq!(fixture.current(&session).len(), 1);
        assert_eq!(fixture.links(&own).len(), 1);
    }
}

// REQ-CAPTURE-007 (FORMATS section 5.4): Codex went on with a thread in a second file, and compressed the first one. The scan unpacks what
// a drain would refuse, and has the whole thread.
#[test]
fn a_thread_in_several_files_is_captured_whole() {
    let [first, second] = names(CODEX_ID);
    let later = next(CODEX);
    for is_packed in [false, true] {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(0);
        let text = CODEX.replace("/work/garden", &fixture.code);
        let end = later.replace("/work/garden", &fixture.code);
        let place = format!("c/2026/11/03/{first}");
        match is_packed {
            true => {
                let bytes = packed(&fixture, &text);
                fixture.place_at(&format!("{place}.zst"), 700, bytes)
            }
            false => fixture.place_at(&place, 700, &text),
        };
        fixture.place_at(&format!("c/2026/11/05/{second}"), 90_000, &end);
        // It began with its first file, also when only the second one was changed since then.
        let since = ["--since", "2026-11-04"];
        assert_eq!(sessions(&fixture.scanned(&since)), [0, 0, 0, 0, 1, 0]);
        assert!(fixture.scan(&since).out.contains("--since 2026-11-03, or"));
        let document = fixture.scanned(&[]);
        assert_eq!(sessions(&document), [1, 0, 0, 0, 0, 0]);
        assert_eq!(fixture.stored(&codex(CODEX_ID)), [text + &end]);
        assert_eq!(sessions(&fixture.scanned(&[])), [0, 0, 1, 0, 0, 0]);
    }
}

// REQ-STORE-007 (DECISIONS D89): where there are no locks a scan writes the store and no file of `state/`, as `import` does. Another scan
// reads the transcript again and has nothing to write.
#[test]
fn without_locks_only_the_store_is_written() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let own = fixture.commit(11, &["x"]);
    let transcript = fixture.place_codex(fixture.told(CODEX, &own));
    for (does, expected) in [("scan", 1), ("scan", 1), ("import", 1)] {
        let mut machine = fixture.scanner();
        machine.without_locks = true;
        machine.drains = does == "scan";
        let arguments = match does {
            "scan" => vec!["scan"],
            _ => vec!["import", &transcript],
        };
        let ran = run_on(&arguments, &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        assert_eq!(fixture.current(&codex(CODEX_ID)).len(), expected);
        assert_eq!((fixture.states(), fixture.tried()), Default::default());
        let made = link(codex(CODEX_ID), "agent", &["scan", "tool-commit"]);
        assert_eq!(fixture.links_at(&own, 100_000), [made]);
    }
}
