//! What `export` and `stats` say that they do not know, how often they ask, and whom `export` leaves out (REQ-QUERY-007, REQ-QUERY-008,
//! REQ-NFR-008, REQ-PRIV-004, DECISIONS D97).

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::{self, ErrorKind, Write};

use register_cli::{Start, run};
use register_core::ids::CommitId;
use register_core::json::Json;
use register_core::record::{Body, Manifest, Record, SessionBody, SessionParts, Void};
use register_host::Output;

use crate::changes::{EXPORT, LINE, add, facts, many, named, records, started, url, wrote};
use crate::import::EXAMPLE;
use crate::machines::{printed, watched};
use crate::recorded::{at, key, linked};
use crate::transcript::stored_as;
use crate::{Fixture, Ran, git, make, plant, real, run_on};

const LATER: &str = "The register has records of a kind that only a newer gitregister knows, so this may be incomplete: update to see everything.";

// REQ-NFR-007, DECISIONS D97: failures count in a row. However many commits Git refuses, each of them is said and no other, as long
// as it answers about one between them.
#[test]
fn a_success_starts_the_count_again() {
    let fixture = Fixture::with_store("sha1");
    fixture.commits("long", 500);
    let ids = git(&fixture.code, &["rev-list", "long"]);
    let mut machine = watched(real(&fixture.code));
    let refused = ids.lines().step_by(2).map(str::to_string);
    machine.broken = Some(("--name-status", refused.collect()));
    let ran = run_on(&["stats", "long"], &mut machine);
    let says = "\n250 commits could not be compared with the one before, so their paths are not counted. 'git show' of one of them says why.\n";
    assert!(ran.out.contains(says), "{}", ran.out);
    assert!(!ran.out.contains("not asked"), "{}", ran.out);
}

// REQ-NFR-008, REQ-NFR-005: a register that is too large to be read whole is tried once, and not again for every hundred commits.
#[test]
fn a_register_that_is_too_large_is_tried_once() {
    let (fixture, _) = many(250);
    fixture.overfill();
    let mut machine = watched(real(&fixture.code));
    let ran = run_on(&EXPORT, &mut machine);
    assert_eq!((ran.status, ran.out.lines().count()), (0, 250));
    assert!(
        ran.err
            .contains("the register is too large to be read whole")
    );
    let calls = machine.calls.iter();
    let whole = calls.filter(|call| call.starts_with("Store") && call.contains("ls-tree -r"));
    assert_eq!(whole.count(), 1, "{:#?}", machine.calls);
}

/// An output that takes one line, and then fails in this way.
struct TakesOne(ErrorKind, Vec<u8>);

impl Write for TakesOne {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !self.1.is_empty() {
            return Err(self.0.into());
        }
        self.1.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// REQ-NFR-007, REQ-PRIV-004, packet M5-8 round 5: the reader has the records that were written before a problem, so what is to be
// said beside them is said too. A reader that has gone hears nothing.
#[test]
fn an_export_that_ends_midway() {
    let fixture = Fixture::with_store("sha1");
    wrote(&fixture, "a:1", 1_000_000_000, "f.txt");
    let first = add(&fixture, "f.txt", LINE);
    let second = add(&fixture, "g.txt", LINE);
    let link = |id: &str, session: &str| linked(id, session, &["env:a"], None);
    let of_second = ["a:gone", "a:hidden"].map(|session| link(&second, session));
    let of_first = ["a:1", "a:hidden"].map(|session| link(&first, session));
    fixture.add(of_first.into_iter().chain(of_second).collect());
    fixture.ok(&["private", "a:hidden"]);
    let whole = fixture.run(&EXPORT);
    assert_eq!((whole.status, whole.out.lines().count()), (0, 2));
    assert_eq!(whole.err.lines().count(), 2, "{}", whole.err);
    let line = whole.out.split_inclusive('\n').next().unwrap();

    // Git says nothing that can be understood of what the older commit has.
    let mut machine = watched(real(&fixture.code));
    let of_first: &str = format!("ls-tree -z --full-tree {first}").leak();
    machine.instead = vec![(of_first, printed("nonsense").unwrap())];
    let ran = run_on(&EXPORT, &mut machine);
    assert_eq!((ran.status, &*ran.out), (2, line));
    let problem = ran.err.strip_prefix(&whole.err).unwrap();
    assert!(problem.contains("gave an answer that gitregister does not understand"));
    assert_eq!(problem.lines().count(), 1, "{}", ran.err);
    // Without a record there is nothing to say beside one.
    let ran = run_on(&[&EXPORT[..], &["HEAD~1"]].concat(), &mut machine);
    assert_eq!((ran.status, &*ran.out, &*ran.err), (2, "", problem));

    let arguments = EXPORT.map(OsString::from);
    let start = Start {
        called: "gitregister".as_ref(),
        arguments: &arguments,
        is_terminal: false,
    };
    for (kind, status) in [(ErrorKind::StorageFull, 2), (ErrorKind::BrokenPipe, 0)] {
        let (mut out, mut err) = (TakesOne(kind, Vec::new()), Vec::new());
        let ended = run(&start, |_| Ok(real(&fixture.code)), &mut out, &mut err);
        assert_eq!((ended, &*out.1), (status, line.as_bytes()), "{kind}");
        let err = String::from_utf8(err).unwrap();
        let problem = err.strip_prefix(&whole.err);
        let is_said =
            problem.is_some_and(|it| it.starts_with("gitregister: cannot write the output"));
        assert_eq!(
            (is_said, err.is_empty()),
            (status == 2, status == 0),
            "{err}"
        );
    }
}

// REQ-NFR-007: links that only a newer version can read could add sessions to the record of their commit.
#[test]
fn a_commit_with_a_newer_link() {
    let (fixture, ids) = many(2);
    let whole = fixture.run(&EXPORT);
    let record = format!("{{\"commit\":\"{}\",\"t\":\"link\",\"v\":2}}", ids[0]);
    fixture.plant(&[(&format!("links/{}", ids[0]), &record)]);
    let ran = fixture.run(&EXPORT);
    assert_eq!((ran.status, &ran.out), (0, &whole.out));
    let says = format!(
        "gitregister: 1 commit has records of a newer format and may have more sessions: update gitregister to read them. The first is {}.\n",
        &ids[0][..12]
    );
    assert!(
        ran.err.contains(&says) && !whole.err.contains("newer"),
        "{}",
        ran.err
    );
}

// REQ-NFR-007, FORMATS section 3.0: a class of records that this version does not know can hold anything.
#[test]
fn a_class_that_is_not_known() {
    let (fixture, ids) = many(1);
    assert!(!fixture.ok(&["stats"]).contains(LATER));
    fixture.plant(&[(&format!("notes/{}", ids[0]), "{\"t\":\"note\",\"v\":2}")]);
    assert!(fixture.ok(&["stats"]).contains(LATER));
    assert!(fixture.run(&EXPORT).err.contains(LATER));
}

// REQ-NFR-007, REQ-QUERY-008: a commit whose author and message Git does not give is counted, and what it says is not.
#[test]
fn a_commit_that_says_nothing() {
    let (fixture, ids) = many(3);
    let says = "\nThe author or the message of 1 commit could not be read, so what it says is not counted.\n";
    assert!(!fixture.ok(&["stats"]).contains(says));
    let mut machine = watched(real(&fixture.code));
    machine.broken = Some(("%ae", BTreeSet::from([ids[1].clone()])));
    let ran = run_on(&["stats"], &mut machine);
    assert!(ran.out.starts_with("5 commits: 3 linked"), "{}", ran.out);
    assert!(ran.out.contains(says), "{}", ran.out);
}

// REQ-NFR-008, DECISIONS D97: more than 64 MiB of a patch are not read, however sound it is.
#[test]
fn a_patch_that_is_too_large() {
    let (fixture, ids) = many(1);
    let export = |bytes: usize| {
        let mut patch = format!(
            "{}\ndiff --git a/f b/f\nnew file mode 100644\nindex 0000000..1111111\n--- /dev/null\n+++ b/f\n@@ -0,0 +1 @@\n+",
            ids[0]
        );
        patch.push_str(&"x".repeat(bytes - patch.len() - 1));
        patch.push('\n');
        assert_eq!(patch.len(), bytes);
        let mut machine = watched(real(&fixture.code));
        let stdout = patch.into_bytes();
        let answer = Output {
            status: 0,
            stdout,
            stderr: Vec::new(),
        };
        machine.instead = vec![("-p --unified=0", answer)];
        let ran = run_on(&EXPORT, &mut machine);
        records(&ran).iter().map(facts).collect::<Vec<_>>()
    };
    let most = 64 * 1024 * 1024;
    assert_eq!(export(most), [(ids[0].clone(), 1, false)]);
    assert_eq!(export(most + 1), [(ids[0].clone(), 0, true)]);
}

// REQ-NFR-008, REQ-QUERY-007: the names of a commit that do not fit into one question are asked for in several, of which there are
// 64 at most. What was not asked for has no writer, and this is said.
#[test]
fn many_long_names() {
    let deep = vec!["a-directory-with-a-rather-long-name"; 38].join("/");
    let fixture = Fixture::with_store("sha1");
    let mut stream =
        "commit refs/heads/deep\ncommitter A <a@example.com> 1700000000 +0000\ndata 1\nx\n"
            .to_string();
    let mut session = "{\"gitregister\":\"transcript\",\"v\":1,\"provider\":\"a\",\"session\":\"1\"}\n{\"kind\":\"prompt\",\"at\":1000000000,\"text\":\"Do it\"}\n".to_string();
    for at in 0..65 {
        let text = format!("{LINE} {at:02}");
        stream += &format!(
            "M 100644 inline f{at:02}\ndata {}\n{text}\n\n",
            text.len() + 1
        );
        session += &format!(
            "{{\"kind\":\"tool\",\"at\":1000000000,\"tool\":{{\"name\":\"Write\",\"args\":{{\"content\":\"{text}\"}}}},\"files\":[\"/{deep}/f{at:02}\"]}}\n"
        );
    }
    plant::git_with(
        &fixture.code,
        &["fast-import", "--quiet"],
        stream.as_bytes(),
    );
    fixture.imported(&session);
    let id = fixture.id("deep");
    fixture.add(vec![linked(&id, "a:1", &["env:a"], None)]);
    let ran = fixture.run(&[&EXPORT[..], &["deep"]].concat());
    let records = records(&ran);
    let files = records[0].get("files").unwrap().as_array().unwrap().iter();
    let has_writer = |file: &Json| {
        let conversations = file.get("conversations").unwrap().as_array().unwrap();
        conversations[0].get("url").is_some()
    };
    let named: Vec<bool> = files.map(has_writer).collect();
    let expected: Vec<bool> = (0..65).map(|at| at < 64).collect();
    assert_eq!(named, expected);
    let says = format!(
        "gitregister: the search for who wrote the lines of 1 commit was too long and was ended, so more of them are 'unknown' than have to be. The first is {}.\n",
        &id[..12]
    );
    assert_eq!(ran.err, says);
}

// REQ-NFR-007, REQ-QUERY-004: a stored transcript that a newer version wrote is no damage, also when that is seen only as it is read.
#[test]
fn a_transcript_of_a_newer_version() {
    for (content, state) in [
        (EXAMPLE.replace("\"v\":1", "\"v\":2"), "newer format"),
        ("no header\n".to_string(), "damaged"),
    ] {
        let fixture = stored_as("generic-jsonl", &content);
        let id = add(&fixture, "f.txt", LINE);
        fixture.add(vec![linked(
            &id,
            "my-agent:run_42",
            &["env:my-agent"],
            None,
        )]);
        let json = fixture.run(&["why", "f.txt:1", "--json"]).out;
        assert!(json.contains(&format!("\"state\":\"{state}\"")), "{json}");
    }
}

// REQ-QUERY-007: what the first commit of the range has says which file a call meant, also for a commit that is a thousand later.
#[test]
fn the_first_commit_of_a_long_range() {
    let fixture = Fixture::with_store("sha1");
    wrote(&fixture, "a:1", 1_000_000_000, "docs/f.txt");
    let id = add(&fixture, "f.txt", LINE);
    fixture.add(vec![linked(&id, "a:1", &["env:a"], None)]);
    let head = "commit refs/heads/long\ncommitter A <a@example.com> 1700000000 +0000\ndata 1\nx\n";
    let mut stream = format!("{head}from {id}\n\n");
    stream += &head.repeat(1_050);
    // Nobody has the other file until the last commit.
    stream += &format!("{head}M 100644 inline docs/f.txt\ndata 2\nx\n\n");
    plant::git_with(
        &fixture.code,
        &["fast-import", "--quiet"],
        stream.as_bytes(),
    );
    let of = |range: &str| named(&fixture.run(&[&EXPORT[..], &[range]].concat()));
    assert_eq!(of("long~1"), [url("a:1")]);
    assert_eq!(of("long"), [None]);
}

/// An entry of a session that another one started, without a transcript.
pub fn entry(session: &str, parent: &str) -> Record {
    let manifest = make::manifest(&key(session), 0, b"");
    let body = manifest.body();
    let body = SessionBody::new(SessionParts {
        session: key(session),
        parent: Some(key(parent)),
        provider: body.provider().clone(),
        started: None,
        ended: body.ended(),
        stats: body.stats().clone(),
        transcript: body.transcript().clone(),
        replaces: vec![],
        scope: body.scope(),
    });
    make::entry(&Manifest::new(body.unwrap(), None).unwrap())
}

/// How many sessions `export` says that it left out, and whether it wrote a record.
fn left_out(fixture: &Fixture) -> (Option<char>, bool) {
    let ran = fixture.run(&EXPORT);
    assert_eq!(ran.status, 0, "{}", ran.err);
    let says = ran.err.lines().find(|line| line.contains(" left out, "));
    let count = says.map(|line| line["gitregister: ".len()..].chars().next().unwrap());
    (count, !ran.out.is_empty())
}

// REQ-PRIV-004, REQ-NFR-009, DECISIONS D97: whatever makes a session private for `sync` leaves it out: a mark of any session that one
// of its entries states above it, at any distance. More than a hundred of them count as one that has a mark. The same when the
// register is too large to be read whole.
#[test]
fn a_mark_above_a_session() {
    // One above the other, or all of them stated for the one session.
    for (above, is_wide, is_left_out) in [
        (100, false, false),
        (101, false, true),
        (100, true, false),
        (101, true, true),
    ] {
        for is_too_large in [false, true] {
            let fixture = Fixture::with_store("sha1");
            let id = add(&fixture, "f.txt", LINE);
            let mut records = vec![linked(&id, "a:0", &["env:a"], None)];
            let entries = (0..above).map(|at| {
                let below = if is_wide { 0 } else { at };
                entry(&format!("a:{below}"), &format!("a:{}", at + 1))
            });
            records.extend(entries);
            records.push(entry("z:other", "z:its-parent"));
            fixture.add(records);
            if is_too_large {
                fixture.overfill();
            }
            assert_eq!(left_out(&fixture), (None, true));
            // Before somebody marks a session, whichever it is, nothing is asked about these.
            let ran = fixture.run(&["private", "z:other"]);
            assert_eq!(ran.status, 0, "{}", ran.err);
            let expected = (is_left_out.then_some('1'), !is_left_out);
            assert_eq!(
                left_out(&fixture),
                expected,
                "{above} {is_wide} {is_too_large}"
            );
        }
    }
    for (marked, is_left_out) in [
        ("a:0", true),
        ("a:4", true),
        ("a:9", true),
        ("a:b1", true),
        ("a:b2", false),
    ] {
        for is_too_large in [false, true] {
            let fixture = Fixture::with_store("sha1");
            let id = add(&fixture, "f.txt", LINE);
            let mut records = vec![linked(&id, "a:0", &["env:a"], None)];
            // Two entries of one session disagree about what is above it.
            records.extend((0..10).map(|at| entry(&format!("a:{at}"), &format!("a:{}", at + 1))));
            records.push(entry("a:3", "a:b1"));
            records.extend(["a:b1", "a:b2"].map(|name| entry(name, "a:b3")));
            fixture.add(records);
            if is_too_large {
                fixture.overfill();
            }
            let ran = fixture.run(&["private", marked]);
            assert_eq!(ran.status, 0, "{}", ran.err);
            let expected = (is_left_out.then_some('1'), !is_left_out);
            assert_eq!(left_out(&fixture), expected, "{marked} {is_too_large}");
        }
    }
}

// REQ-PRIV-004, DECISIONS D97: nobody is named for a line because of a session that a private one started.
#[test]
fn what_a_private_session_started() {
    let fixture = Fixture::with_store("sha1");
    for (name, parent) in [("2", "1"), ("3", "2")] {
        started(&fixture, name, parent);
    }
    let id = add(&fixture, "f.txt", LINE);
    let other = linked(&id, "b:none", &["env:b"], None);
    fixture.add(vec![linked(&id, "a:1", &["env:a"], None), other]);
    assert_eq!(named(&fixture.run(&EXPORT)), [url("a:3")]);
    fixture.run(&["private", "a:3"]);
    assert_eq!(named(&fixture.run(&EXPORT)), [url("a:2")]);
    fixture.run(&["private", "a:1"]);
    assert_eq!(named(&fixture.run(&EXPORT)), [None]);
    assert_eq!(left_out(&fixture), (Some('3'), true));
}

// REQ-PRIV-004, DECISIONS D97, FORMATS section 9 (`startedSessions`): a private session is named nowhere, also when it is no session of
// the commit any more because a person withdrew it, and one that it started has a mark of its own.
#[test]
fn a_private_session_that_was_withdrawn() {
    let fixture = Fixture::with_store("sha1");
    for (name, parent) in [("2", "1"), ("3", "2")] {
        started(&fixture, name, parent);
    }
    let id = add(&fixture, "f.txt", LINE);
    let void = Void::new(CommitId::new(&id).unwrap(), key("a:2"), at(1_800_000_000));
    fixture.add(vec![
        linked(&id, "a:1", &["env:a"], None),
        linked(&id, "a:2", &["env:a"], None),
        Record::new(Body::Void(void)).unwrap(),
    ]);
    let middle = key("a:2");
    let has_middle = |ran: &Ran| ran.out.contains(middle.id().as_str());
    let before = fixture.run(&EXPORT);
    assert_eq!(named(&before), [url("a:3")]);
    assert!(has_middle(&before));
    fixture.run(&["private", "a:2"]);
    fixture.run(&["allow", "a:3"]);
    let after = fixture.run(&EXPORT);
    assert_eq!(named(&after), [None]);
    assert!(!has_middle(&after) && !after.out.contains("a:2"));
    assert_eq!(left_out(&fixture), (Some('1'), true));
}
