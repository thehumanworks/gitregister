//! `stats` and `export` when Git says too much, too little or nothing of a commit, and whom `export` names of several (REQ-QUERY-007,
//! REQ-QUERY-008, REQ-NFR-008, ARCHITECTURE section 5.7).

use std::collections::BTreeSet;
use std::rc::Rc;

use register_core::ids::CommitId;
use register_core::json::{Json, Limits, parse};
use register_core::record::{Body, Record, Void};
use register_host::Output;

use crate::machines::watched;
use crate::recorded::{at, key, linked};
use crate::{Fixture, Ran, copy, git, real, run_on};

pub const EXPORT: [&str; 3] = ["export", "--format", "agent-trace"];
pub const LINE: &str = "a line that is long enough";
const NOTE: &str =
    "A link says that a session was recorded with a commit, not who wrote its changes.\n";

/// A repository with this many commits after the first two, each of which adds a file of its own with the same line. All of
/// these are linked to one session that has no transcript.
pub fn many(count: usize) -> (Fixture, Vec<String>) {
    let fixture = Fixture::with_store("sha1");
    let ids: Vec<String> = (0..count)
        .map(|at| add(&fixture, &format!("d{at}/f"), LINE))
        .collect();
    let links = ids
        .iter()
        .map(|id| linked(id, "codex:gone", &["env:codex"], None));
    fixture.add(links.collect());
    (fixture, ids)
}

/// Commits a file with this line, and gives the ID of the commit.
pub fn add(fixture: &Fixture, file: &str, line: &str) -> String {
    crate::write(
        &format!("{}/{file}", fixture.code),
        format!("{line}\n").as_bytes(),
    );
    // The repository has other files that are not committed.
    git(&fixture.code, &["add", file]);
    git(&fixture.code, &["commit", "-q", "-m", "x", "--", file]);
    fixture.id("HEAD")
}

pub fn records(ran: &Ran) -> Vec<Json> {
    assert_eq!(ran.status, 0, "{}", ran.err);
    let records = ran.out.lines();
    let records = records.map(|line| parse(line.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap());
    records.collect()
}

/// The commit of a record, how many files it has, and whether it says that they were not read.
pub fn facts(record: &Json) -> (String, usize, bool) {
    let id = record.get("vcs").unwrap().get("revision").unwrap();
    let ours = record.get("metadata").unwrap().get("gitregister").unwrap();
    let files = record.get("files").unwrap().as_array().unwrap().len();
    (
        id.as_str().unwrap().to_string(),
        files,
        ours.get("patchNotRead").is_some(),
    )
}

// REQ-QUERY-007, REQ-QUERY-008, REQ-NFR-008: an answer that is too large is asked for in parts, and what is said is the same.
#[test]
fn a_large_answer_is_asked_for_in_parts() {
    let (fixture, _) = many(9);
    for (arguments, parts) in [
        (&["stats"][..], &["--name-status", "%ae"][..]),
        (&["stats", "--json"], &["--name-status", "%ae"]),
        (&EXPORT, &["-p --unified=0", "%ae"]),
    ] {
        let whole = fixture.run(arguments);
        assert_eq!(whole.status, 0, "{}", whole.err);
        for part in parts {
            for most in [1, 2, 4] {
                let mut machine = watched(real(&fixture.code));
                machine.too_large = Some((part, most));
                let ran = run_on(arguments, &mut machine);
                assert_eq!(ran, whole, "{arguments:?} {part} {most}");
            }
        }
    }
}

// REQ-NFR-007, REQ-QUERY-007, REQ-QUERY-008: of a commit that Git refuses or says too much of, this is said, and the others are
// as they are without it.
#[test]
fn a_commit_that_cannot_be_read_spoils_no_other() {
    let (fixture, ids) = many(9);
    let parent = fixture.id("HEAD~1");
    for refused in [&ids[..1], &ids[3..5], &ids[8..]] {
        let count = refused.len();
        let (commits, records_of, their) = match count {
            1 => ("1 commit", "its record has", "its"),
            _ => ("2 commits", "their records have", "their"),
        };
        let lines: BTreeSet<String> = refused.iter().cloned().collect();
        let mut machine = watched(real(&fixture.code));
        machine.broken = Some(("--name-status", lines));
        let ran = run_on(&["stats"], &mut machine);
        assert_eq!((ran.status, &*ran.err), (0, ""));
        let end = format!(
            "\n{commits} could not be compared with the one before, so {their} paths are not counted. 'git show' of one of them says why.\n\n{NOTE}"
        );
        assert!(
            ran.out.starts_with("11 commits: 9 linked") && ran.out.ends_with(&end),
            "{}",
            ran.out
        );
        assert_eq!(ran.out.matches("  d").count(), 9 - count, "{}", ran.out);

        let line = |id: &String| {
            let parent = git(&fixture.code, &["rev-parse", &format!("{id}~1")]);
            format!("{id} {}", parent.trim())
        };
        let mut machine = watched(real(&fixture.code));
        machine.broken = Some(("-p --unified=0", refused.iter().map(line).collect()));
        let ran = run_on(&EXPORT, &mut machine);
        let first = &refused.last().unwrap()[..12];
        let says = format!(
            "gitregister: the lines of {commits} could not be read here, so {records_of} no files and 'patchNotRead'. 'git show {first}' says more.\n"
        );
        assert!(ran.err.ends_with(&says), "{}", ran.err);
        assert!(!ran.err.contains("a secret"));
        let expected = ids.iter().rev().map(|id| {
            let is_read = !refused.contains(id);
            (id.clone(), usize::from(is_read), !is_read)
        });
        let facts: Vec<_> = records(&ran).iter().map(facts).collect();
        assert_eq!(facts, expected.collect::<Vec<_>>());
    }
    assert_ne!(parent, ids[8]);
}

// REQ-NFR-007, REQ-NFR-008: a patch that cannot be read is that of one commit, and not that of the others that Git was asked
// about with it.
#[test]
fn a_patch_that_cannot_be_read_spoils_no_other() {
    let (fixture, ids) = many(9);
    let parent = git(&fixture.code, &["rev-parse", &format!("{}~1", ids[4])]);
    let mut machine = watched(real(&fixture.code));
    machine.garbled = Some(("-p --unified=0", format!("{} {}", ids[4], parent.trim())));
    let ran = run_on(&EXPORT, &mut machine);
    let expected = ids.iter().rev().map(|id| {
        let is_read = *id != ids[4];
        (id.clone(), usize::from(is_read), !is_read)
    });
    let facts: Vec<_> = records(&ran).iter().map(facts).collect();
    assert_eq!(facts, expected.collect::<Vec<_>>());
}

// REQ-NFR-008: a Git that refuses every commit is not started for each of them without an end.
#[test]
fn git_can_fail_so_often() {
    let fixture = Fixture::with_store("sha1");
    fixture.commits("long", 1_500);
    let ids = git(&fixture.code, &["rev-list", "long"]);
    let mut machine = watched(real(&fixture.code));
    machine.broken = Some(("--name-status", ids.lines().map(str::to_string).collect()));
    let ran = run_on(&["stats", "long"], &mut machine);
    // Nine to find the first one among a thousand, and one for each of the others.
    let says = "\n191 commits could not be compared with the one before, so their paths are not counted. 'git show' of one of them says why.\nGit failed 200 times in a row and was not asked any more about 1,309 commits, so their paths are not counted either.\n";
    assert!(ran.out.contains(says), "{}", ran.out);
    let asked = machine
        .calls
        .iter()
        .filter(|call| call.contains("--name-status"));
    assert_eq!(asked.count(), 200);
}

// REQ-NFR-008: what Git prints is not trusted. A patch that is none is a commit that was not read; another answer that is none
// ends the command.
#[test]
fn an_answer_that_is_none() {
    let (fixture, ids) = many(2);
    let printed = |text: String| Output {
        status: 0,
        stdout: text.into_bytes(),
        stderr: Vec::new(),
    };
    for text in [
        "nonsense\n".to_string(),
        format!(
            "{}\ndiff --git a/f b/f\n+++ b/f\n@@ -0,0 +1,2 @@\n+x\n",
            ids[1]
        ),
    ] {
        let mut machine = watched(real(&fixture.code));
        machine.instead = vec![("-p --unified=0", printed(text))];
        let ran = run_on(&EXPORT, &mut machine);
        assert!(
            records(&ran)
                .iter()
                .map(facts)
                .all(|(_, files, unread)| files == 0 && unread)
        );
        assert_eq!(ran.out.lines().count(), 2);
        assert!(
            ran.err
                .contains("the lines of 2 commits could not be read here"),
            "{}",
            ran.err
        );
    }
    for (arguments, part) in [
        (&["stats"][..], "--name-status"),
        (&["stats"], "%ae"),
        (&EXPORT, "%ae"),
    ] {
        let mut machine = watched(real(&fixture.code));
        machine.instead = vec![(part, printed("nonsense".to_string()))];
        let ran = run_on(arguments, &mut machine);
        assert_eq!((ran.status, &*ran.out), (2, ""), "{part}");
        assert!(
            ran.err
                .contains("gave an answer that gitregister does not understand")
        );
    }
    // A patch of a commit that nobody asked about.
    let mut machine = watched(real(&fixture.code));
    let other = fixture.id("HEAD~2");
    machine.instead = vec![("-p --unified=0", printed(format!("{other}\n")))];
    let ran = run_on(&EXPORT, &mut machine);
    assert_eq!((ran.status, &*ran.out), (2, ""));
    // Names without end.
    let mut machine = watched(real(&fixture.code));
    let name = "x".repeat(17 * 1024 * 1024);
    machine.instead = vec![("--name-status", printed(format!("{}\0A\0{name}\0", ids[1])))];
    let ran = run_on(&["stats"], &mut machine);
    let says = "gitregister: the authors and the directories of 'HEAD' have too many different names: more than 16.0 MiB. Name a shorter range.\n";
    assert_eq!((ran.status, &*ran.out, &*ran.err), (2, "", says));
}

/// A session that wrote the line to a file, and that began at this time.
pub fn wrote(fixture: &Fixture, session: &str, start: u64, file: &str) {
    wrote_with(fixture, session, start, file, "success");
}

/// The same with what became of the call.
fn wrote_with(fixture: &Fixture, session: &str, start: u64, file: &str, status: &str) {
    let (provider, id) = session.split_once(':').unwrap();
    fixture.imported(&format!(
        "{{\"gitregister\":\"transcript\",\"v\":1,\"provider\":\"{provider}\",\"session\":\"{id}\"}}\n{{\"kind\":\"prompt\",\"at\":{start},\"text\":\"Do it\"}}\n{{\"kind\":\"tool\",\"at\":{start},\"tool\":{{\"name\":\"Write\",\"args\":{{\"content\":\"{LINE}\"}},\"status\":\"{status}\"}},\"files\":[\"/work/{file}\"]}}\n"
    ));
}

/// The sessions of the conversations of the only file of the only record, by the start of their URLs.
pub fn named(ran: &Ran) -> Vec<Option<String>> {
    let records = records(ran);
    let [record] = &records[..] else {
        panic!("{} records", records.len());
    };
    let files = record.get("files").unwrap().as_array().unwrap();
    let conversations = files[0].get("conversations").unwrap().as_array().unwrap();
    let url = |one: &Json| Some(one.get("url")?.as_str().unwrap().to_string());
    conversations.iter().map(url).collect()
}

pub fn url(session: &str) -> Option<String> {
    let id = key(session);
    Some(format!("urn:gitregister:session:{}", id.id().as_str()))
}

// REQ-QUERY-007, REQ-QUERY-004: of several sessions that wrote the same lines the one that began last is named, as `why` does,
// whatever the order of their names; and one whose call wrote another file with the same name is not.
#[test]
fn the_session_that_is_named() {
    for (first, second) in [("a:1", "b:1"), ("b:1", "a:1")] {
        let fixture = Fixture::with_store("sha1");
        let id = add(&fixture, "f.txt", LINE);
        let start = 1_000_000_000;
        wrote(&fixture, first, start, "f.txt");
        wrote(&fixture, second, start + 60, "f.txt");
        let all = [first, second].map(|session| {
            let evidence = format!("env:{}", &session[..1]);
            linked(&id, session, &[&evidence], None)
        });
        fixture.add(all.into());
        assert_eq!(
            named(&fixture.run(&[&EXPORT[..], &["HEAD^!"]].concat())),
            [url(second)]
        );
        let why = fixture.run(&["why", "f.txt:1"]);
        assert!(
            why.out.contains(&format!("  session     {second}  ")),
            "{}",
            why.out
        );
    }

    let fixture = Fixture::with_store("sha1");
    let id = add(&fixture, "f.txt", LINE);
    wrote(&fixture, "a:1", 1_000_000_000, "docs/f.txt");
    fixture.add(vec![linked(&id, "a:1", &["env:a"], None)]);
    let range = format!("{id}^!");
    let of_that = [&EXPORT[..], &[&range]].concat();
    assert_eq!(named(&fixture.run(&of_that)), [url("a:1")]);
    // A later commit of the range has the file that the call meant.
    let next = add(&fixture, "docs/f.txt", "x");
    let range = format!("{id}~1..{next}");
    let both = [&EXPORT[..], &[&range]].concat();
    assert_eq!(named(&fixture.run(&both)), [None]);
}

// REQ-QUERY-007, DECISIONS D79: a call that failed wrote nothing, and one after the commit wrote no line of it.
#[test]
fn a_call_that_failed_or_came_too_late() {
    // When the commits of the tests were made.
    let committed = 1_700_000_000;
    for (at, status, is_named) in [
        (committed, "success", true),
        (committed + 1, "success", false),
        (committed, "failure", false),
        (committed, "cancelled", false),
    ] {
        let fixture = Fixture::with_store("sha1");
        let id = add(&fixture, "f.txt", LINE);
        wrote_with(&fixture, "a:1", at, "f.txt", status);
        fixture.add(vec![linked(&id, "a:1", &["env:a"], None)]);
        let ran = fixture.run(&[&EXPORT[..], &["HEAD^!"]].concat());
        assert_eq!(ran.err, "");
        let expected = is_named.then(|| url("a:1")).flatten();
        assert_eq!(named(&ran), [expected], "{at} {status}");
    }
}

// REQ-NFR-005, packet M5-8 point 5: a session of many commits is read once, and none is read for commits that add no line.
#[test]
fn a_transcript_is_read_once() {
    let fixture = Fixture::with_store("sha1");
    wrote(&fixture, "a:1", 1_000_000_000, "f.txt");
    let ids: Vec<String> = (0..3)
        .map(|at| add(&fixture, &format!("{at}/f.txt"), LINE))
        .collect();
    git(&fixture.code, &["rm", "-q", "--cached", "staged"]);
    git(&fixture.code, &["commit", "-q", "--allow-empty", "-m", "x"]);
    let empty = fixture.id("HEAD");
    assert_eq!(fixture.id("HEAD^{tree}"), fixture.id("HEAD~1^{tree}"));
    let links = ids.iter().chain([&empty]);
    fixture.add(
        links
            .map(|id| linked(id, "a:1", &["env:a"], None))
            .collect(),
    );
    let reads = |range: &str| {
        let mut machine = watched(real(&fixture.code));
        let ran = run_on(&[&EXPORT[..], &[range]].concat(), &mut machine);
        assert_eq!((ran.status, &*ran.err), (0, ""));
        let reads = machine
            .calls
            .iter()
            .filter(|call| call.starts_with("Store"));
        reads.count()
    };
    let (one, all, none) = (reads("HEAD~1^!"), reads("HEAD~4..HEAD"), reads("HEAD^!"));
    assert_eq!(one, all);
    assert!(none < one, "{none} {one}");
}

// REQ-QUERY-007, REQ-NFR-005: of a register that is too large only a part is read, for the sessions of a hundred commits. That of
// the next ones is another part.
#[test]
fn a_large_register_is_read_in_parts() {
    let fixture = Fixture::with_store("sha1");
    wrote(&fixture, "a:1", 1_000_000_000, "f.txt");
    let id = add(&fixture, "f.txt", LINE);
    let mut links = vec![linked(&id, "a:1", &["env:a"], None)];
    for at in 0..100 {
        let id = add(&fixture, &format!("d{at}/f"), LINE);
        links.push(linked(&id, "codex:gone", &["env:codex"], None));
    }
    fixture.add(links);
    fixture.overfill();
    let ran = fixture.run(&EXPORT);
    let last = ran.out.lines().last().unwrap();
    assert_eq!((ran.status, ran.out.lines().count()), (0, 101));
    assert!(last.contains(&url("a:1").unwrap()), "{last}");
    assert!(
        ran.err
            .contains("gitregister: 1 linked session has no transcript"),
        "{}",
        ran.err
    );
}

/// Records a session with one call that writes the line to `f.txt`, started by another one.
pub fn started(fixture: &Fixture, name: &str, parent: &str) {
    let at = 1_000_000_000;
    fixture.imported(&format!(
        "{{\"gitregister\":\"transcript\",\"v\":1,\"provider\":\"a\",\"session\":\"{name}\",\"parent\":\"{parent}\"}}\n{{\"kind\":\"prompt\",\"at\":{at},\"text\":\"Do it\"}}\n{{\"kind\":\"tool\",\"at\":{at},\"tool\":{{\"name\":\"Write\",\"args\":{{\"content\":\"{LINE}\"}}}},\"files\":[\"/work/f.txt\"]}}\n"
    ));
}

// REQ-QUERY-007, REQ-CAPTURE-010: a session of one commit is not looked at for another one of the same range that has nothing to do
// with it, and three levels are looked at, as in `why`.
#[test]
fn whose_sub_agents_are_looked_at() {
    let fixture = Fixture::with_store("sha1");
    for (name, parent) in [("2", "1"), ("3", "2"), ("4", "3"), ("5", "4")] {
        started(&fixture, name, parent);
    }
    // The same line three times, each in a commit of its own.
    add(&fixture, "f.txt", "1\n2\n3");
    let near = add(&fixture, "f.txt", &format!("1\n{LINE}\n2\n3"));
    let far = add(&fixture, "f.txt", &format!("1\n{LINE}\n2\n{LINE}\n3"));
    let all = format!("1\n{LINE}\n2\n{LINE}\n3\n{LINE}");
    let other = add(&fixture, "f.txt", &all);
    fixture.add(vec![
        linked(&near, "a:2", &["env:a"], None),
        linked(&far, "a:1", &["env:a"], None),
        linked(&other, "b:none", &["env:b"], None),
    ]);
    let of = |id: &str| named(&fixture.run(&[&EXPORT[..], &[&format!("{id}^!")]].concat()));
    // All began at the same time, so that the last name counts: the one that is three levels away.
    assert_eq!(of(&near), [url("a:5")]);
    assert_eq!(of(&far), [url("a:4")]);
    assert_eq!(of(&other), [None]);
    // The same when they are looked at together.
    let ran = fixture.run(&EXPORT);
    let whole = ran.out.lines().map(|line| Ran {
        status: 0,
        out: format!("{line}\n"),
        err: String::new(),
    });
    let whole: Vec<_> = whole.map(|one| named(&one)).collect();
    assert_eq!(whole, [of(&other), of(&far), of(&near)]);
}

// REQ-NFR-005: the ledger is read whole once, however many commits there are, and again when somebody wrote.
#[test]
fn the_register_is_read_once() {
    let (fixture, _) = many(120);
    let mut machine = watched(real(&fixture.code));
    let ran = run_on(&EXPORT, &mut machine);
    assert_eq!((ran.status, ran.out.lines().count()), (0, 120));
    let is_whole = |call: &&String| call.contains("ls-tree -r") && call.starts_with("Store");
    assert_eq!(
        machine.calls.iter().filter(is_whole).count(),
        1,
        "{:#?}",
        machine.calls
    );
}

// REQ-NFR-009: a link that is withdrawn after it was read is still in the record that has it, which has its time too.
#[test]
fn a_link_that_is_withdrawn_meanwhile() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let id = add(&fixture, "f.txt", LINE);
    wrote(&fixture, "a:1", 1_000_000_000, "f.txt");
    fixture.add(vec![linked(&id, "a:1", &["env:a"], None)]);
    let whole = fixture.run(&EXPORT);
    let mut machine = watched(real(&fixture.code));
    let (theirs, mut withdrawn) = (fixture.clone(), Some(id));
    machine.meanwhile = Some(Box::new(move |args| {
        if args.iter().any(|arg| arg.contains("%ae"))
            && let Some(id) = withdrawn.take()
        {
            let id = CommitId::new(&id).unwrap();
            let void = Void::new(id, key("a:1"), at(1_800_000_000));
            theirs.add(vec![Record::new(Body::Void(void)).unwrap()]);
        }
    }));
    assert_eq!(run_on(&EXPORT, &mut machine), whole);
    assert_eq!(fixture.run(&EXPORT).out, "");
}

// REQ-QUERY-007, REQ-NFR-005, REQ-NFR-007: when the register is too large to be read whole, or has a record that only a newer
// version can read, a sub-agent can be missing. That is said, and what is linked has its lines.
#[test]
fn a_sub_agent_that_may_be_missing() {
    let fixture = Fixture::with_store("sha1");
    let id = add(&fixture, "f.txt", LINE);
    wrote(&fixture, "a:main", 1_000_000_000, "other.txt");
    started(&fixture, "sub", "main");
    fixture.add(vec![linked(&id, "a:main", &["env:a"], None)]);
    let ran = fixture.run(&EXPORT);
    assert_eq!((named(&ran), &*ran.err), (vec![url("a:sub")], ""));
    let other = key("a:other").id().as_str().to_string();
    let entry = "{\"session\":\"a:other\",\"t\":\"session\",\"v\":2}";
    fixture.plant(&[(&format!("sessions/{other}"), entry)]);
    let ran = fixture.run(&EXPORT);
    assert_eq!(named(&ran), [url("a:sub")]);
    let kind = "gitregister: The register has records of a kind that only a newer gitregister knows, so this may be incomplete: update to see everything.\n";
    assert_eq!(ran.err, kind);
    fixture.overfill();
    let ran = fixture.run(&EXPORT);
    assert_eq!(named(&ran), [None]);
    let says = "gitregister: the register is too large to be read whole, so the sessions that the linked ones started were not looked at.\n";
    assert!(ran.err.contains(says), "{}", ran.err);
    fixture.add(vec![linked(&id, "a:sub", &["env:a"], None)]);
    assert_eq!(named(&fixture.run(&EXPORT)), [url("a:sub")]);
}

// REQ-QUERY-007, REQ-CAPTURE-005: as for `why`, a capture that takes the place of another at any point of the export does not make
// a transcript look as if it was never here, of a linked session or of one that it started.
#[test]
fn a_capture_during_the_export_is_waited_out() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let first = add(&fixture, "f.txt", LINE);
    let second = add(&fixture, "g.txt", LINE);
    let call = |name: &str, more: &str, file: &str| {
        format!(
            "{{\"gitregister\":\"transcript\",\"v\":1,\"provider\":\"a\",\"session\":\"{name}\"{more}}}\n{{\"kind\":\"tool\",\"at\":1000000000,\"tool\":{{\"name\":\"Write\",\"args\":{{\"content\":\"{LINE}\"}}}},\"files\":[\"/work/{file}\"]}}\n"
        )
    };
    let main = call("main", "", "f.txt");
    let sub = call("sub", ",\"parent\":\"main\"", "g.txt");
    fixture.imported(&main);
    fixture.imported(&sub);
    let links = [&first, &second].map(|id| linked(id, "a:main", &["env:a"], None));
    fixture.add(links.into());
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let mut machine = watched(real(&fixture.code));
    let whole = run_on(&EXPORT, &mut machine);
    let owned = whole.out.matches("\"type\":\"ai\"").count();
    assert_eq!((whole.status, owned, &*whole.err), (0, 2, ""));
    let is_git = |call: &&String| call.contains(": git ");
    let commands = machine.calls.iter().filter(is_git).count();
    let mut restarts = 0;
    for grown in [&main, &sub] {
        let grown = format!("{grown}{{\"kind\":\"prompt\",\"at\":1000000009,\"text\":\"More\"}}\n");
        for at in 1..=commands {
            copy(&start, &register);
            let mut machine = watched(real(&fixture.code));
            let (other, grown, mut count) = (fixture.clone(), grown.clone(), 0);
            machine.meanwhile = Some(Box::new(move |_| {
                count += 1;
                if count == at {
                    other.imported(&grown);
                }
            }));
            assert_eq!(run_on(&EXPORT, &mut machine), whole, "{at}");
            restarts += usize::from(machine.calls.iter().filter(is_git).count() > commands);
        }
    }
    assert!(restarts > 0);
}
