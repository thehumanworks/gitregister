//! `verify`: each kind of damage made with plain Git, what is said about it, and what is said about the rest.

mod signed;

use std::fs;

use register_core::ids::{CommitId, SessionKey, Time};
use register_core::json::Json;
use register_core::record::{Body, Manifest, Record, SessionBody, SessionEntry, SessionParts};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::disturbed::Disturbed;
use crate::make::{commit, entry, link, manifest, session, tombstone};
use crate::plant::{
    self, File, file, git_with, ledger_format, record_path, session_at, session_commit,
    session_files, with_mode,
};
use crate::{Fixture, Ran, everything, git, run_on};

const RESULTS: [&str; 4] = ["structure", "history", "signatures", "content"];
pub const TRANSCRIPT: &[u8] = b"{\"kind\":\"prompt\",\"text\":\"hello\"}\n";

/// The file of a record.
pub fn of(record: &Record) -> File {
    file(record.path(), record.encode())
}

/// An entry for the snapshot of `manifest` that says something else.
pub fn false_entry(manifest: &Manifest) -> Record {
    let body = manifest.body();
    let body = SessionBody::new(SessionParts {
        session: body.session().clone(),
        parent: None,
        provider: body.provider().clone(),
        started: None,
        ended: Time::new(body.ended().seconds() + 1).unwrap(),
        stats: body.stats().clone(),
        transcript: body.transcript().clone(),
        replaces: vec![],
        scope: body.scope(),
    });
    let entry = SessionEntry::new(manifest.snapshot_id().clone(), body.unwrap());
    Record::new(Body::Session(entry.unwrap())).unwrap()
}

/// A register made with plain Git: a link, and two sessions whose transcripts are here.
pub struct Planted {
    pub fixture: Fixture,
    pub store: String,
    pub files: Vec<File>,
    pub head: CommitId,
}

impl Planted {
    pub fn new(format: &str) -> Planted {
        let fixture = Fixture::with_store(format);
        let store = fixture.store();
        let mut files = vec![ledger_format(), of(&link(1, 1, 0))];
        for number in [1, 2] {
            let manifest = manifest(&session(number), number, TRANSCRIPT);
            files.push(of(&entry(&manifest)));
            session_commit(&store, &manifest, TRANSCRIPT);
        }
        let head = plant::commit(&store, &files);
        plant::point(&store, LEDGER_REF, head.as_str());
        Planted {
            fixture,
            store,
            files,
            head,
        }
    }

    /// Commits the files as they are now on top of the ledger.
    pub fn commit(&mut self) -> CommitId {
        let parent = Some(&self.head);
        let head = plant::commit_at(&self.store, 2, "records\n", parent, &self.files);
        plant::point(&self.store, LEDGER_REF, head.as_str());
        self.head = head.clone();
        head
    }

    pub fn add(&mut self, files: impl IntoIterator<Item = File>) -> CommitId {
        self.files.extend(files);
        self.commit()
    }

    pub fn verify(&self) -> Ran {
        self.fixture.run(&["verify"])
    }

    pub fn state(&self) -> String {
        format!("{}/state/verified", self.fixture.register())
    }
}

/// The words of the four results.
pub fn results(ran: &Ran) -> [String; 4] {
    let lines: Vec<&str> = ran.out.lines().take(4).collect();
    let word = |at: usize| {
        let line = lines[at].strip_prefix(RESULTS[at]);
        let line = line.unwrap_or_else(|| panic!("{}", ran.out)).trim_start();
        line.split("  ").next().unwrap().to_string()
    };
    [0, 1, 2, 3].map(word)
}

/// The lines below the four results.
pub fn below(ran: &Ran) -> Vec<&str> {
    ran.out.lines().skip(4).collect()
}

/// Asserts the results of structure, history and content, and the lines of the problems with what they are about.
#[track_caller]
fn expect(ran: &Ran, expected: [&str; 3], lines: &[String]) {
    let [structure, history, content] = expected;
    let is = results(ran);
    assert_eq!(
        is,
        [structure, history, "not checked", content],
        "{}",
        ran.out
    );
    assert_eq!(below(ran), lines, "{}", ran.out);
    let status = u8::from(expected.contains(&"fail"));
    assert_eq!((ran.status, ran.err.as_str()), (status, ""));
}

fn name(session: &SessionKey) -> String {
    session_ref(session.id().as_str()).unwrap()
}

/// One link, as text that can be changed.
fn text(record: &Record) -> String {
    String::from_utf8(record.encode().to_vec()).unwrap()
}

fn key(number: u64) -> String {
    commit(number).as_str().to_string()
}

const HASH: &str = "abababababababababababababababababababababababababababababababab";

// REQ-LEDGER-003, REQ-STORE-003: four results for a register in good order. Only the note about the history is new.
#[test]
fn a_healthy_register_passes_and_only_the_note_is_new() {
    for format in ["sha1", "sha256"] {
        let planted = Planted::new(format);
        let before = planted.fixture.everything();
        let ran = planted.verify();
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert_eq!(
            ran.out,
            "structure   pass         all of it (no earlier good check is noted): 3 records\n\
             history     pass         local ledger, all of it (no earlier good check is noted): 1 commit\n\
             signatures  not checked  signing is not required\n\
             content     pass         all of it (no earlier good check is noted): 2 transcripts\n"
        );
        let mut after = planted.fixture.everything();
        let state = planted.state();
        let note = after.remove(state.as_ref() as &std::path::Path).unwrap();
        let head = planted.head.as_str();
        let expected = format!(r#"{{"commit":"{head}","t":"verified","v":1}}"#);
        assert_eq!(String::from_utf8(note).unwrap(), expected);
        // The directory that the note is in.
        after.remove(std::path::Path::new(&state).parent().unwrap());
        assert_eq!(after, before);

        // Again: nothing is new, and nothing is written.
        let before = planted.fixture.everything();
        let ran = planted.verify();
        assert_eq!(
            ran.out,
            "structure   pass         nothing new since the last check\n\
             history     pass         local ledger, nothing new since the last check\n\
             signatures  not checked  signing is not required\n\
             content     not checked  nothing new since the last check\n"
        );
        assert_eq!(ran.status, 0);
        let full = planted.fixture.run(&["verify", "--full"]);
        assert_eq!(
            full.out,
            "structure   pass         all of it (--full asks for it): 3 records\n\
             history     pass         local ledger, all of it (--full asks for it): 1 commit\n\
             signatures  not checked  signing is not required\n\
             content     pass         all of it (--full asks for it): 2 transcripts\n"
        );
        assert_eq!(planted.fixture.everything(), before);
    }
}

// REQ-LEDGER-003: each clause of "structure" in ARCHITECTURE section 5.8. Adding a bad record is still an addition, so the
// history passes, and nothing is wrong with the transcripts.
#[test]
fn a_record_that_breaks_a_rule_fails_structure() {
    let good = link(2, 1, 0);
    let spaced = text(&good).replace("\"commit\":", "\"commit\": ");
    let disordered = {
        let text = text(&good);
        let (first, rest) = text[1..].split_once(',').unwrap();
        format!("{{{},{first}}}", rest.strip_suffix('}').unwrap())
    };
    let unknown = text(&good).replace("\"at\":", "\"about\":1,\"at\":");
    let at = |content: &str| record_path("links", &key(2), content.as_bytes());
    let shape = "a ledger has nothing at such a path";
    let mode = "not a regular file with mode 100644";
    let (k2, two) = (key(2), key(2)[..2].to_string());
    let directory = format!("links/{two}/{k2}");
    let mut cases: Vec<(File, String, &str)> = vec![
        (file(at(&spaced), &spaced), at(&spaced), "canonical"),
        (
            file(at(&disordered), &disordered),
            at(&disordered),
            "canonical",
        ),
        (file(at(&unknown), &unknown), at(&unknown), ""),
        (
            file(format!("{directory}/{HASH}"), good.encode()),
            format!("{directory}/{HASH}"),
            "the record belongs at another path",
        ),
        (
            // Another commit's directory.
            file(record_path("links", &key(3), good.encode()), good.encode()),
            record_path("links", &key(3), good.encode()),
            "the record belongs at another path",
        ),
        // A tree where a file belongs.
        (
            file(format!("{directory}/{HASH}/x"), "x"),
            format!("{directory}/{HASH}"),
            mode,
        ),
        // Something of another shape inside a directory that has the name of one, below each level.
        (file("Voids/x", "x"), "Voids".to_string(), shape),
        (file("links/xx/x", "x"), "links/xx".to_string(), shape),
    ];
    // A path of unknown shape at each level, and a file where a tree belongs.
    for path in [
        "readme".to_string(),
        "voids".to_string(),
        "voids/ab".to_string(),
        "links/readme".to_string(),
        format!("links/{two}/readme"),
        format!("links/{two}/{k2}"),
        format!("{directory}/readme"),
    ] {
        cases.push((file(&path, good.encode()), path, shape));
    }
    for of_mode in ["100755", "120000", "160000"] {
        let content = match of_mode {
            "160000" => "1".repeat(40).into_bytes(),
            _ => good.encode().to_vec(),
        };
        cases.push((
            with_mode(of_mode, good.path(), content),
            good.path().to_string(),
            mode,
        ));
    }
    let huge = "x".repeat(2 * 1024 * 1024);
    cases.push((file(at(&huge), &huge), at(&huge), "larger than"));

    for (number, (bad, path, words)) in cases.into_iter().enumerate() {
        let format = ["sha1", "sha256"][number % 2];
        if bad.mode == "160000" && format == "sha256" {
            continue;
        }
        let mut planted = Planted::new(format);
        planted.add([bad]);
        let ran = planted.verify();
        let found = below(&ran);
        assert_eq!(found.len(), 2, "{path}: {}", ran.out);
        assert_eq!(found[0], "structure: 1 problem");
        let start = format!("  {path}: ");
        assert!(
            found[1].starts_with(&start) && found[1].contains(words),
            "{}",
            ran.out
        );
        assert_eq!(
            results(&ran),
            ["fail", "pass", "not checked", "pass"],
            "{path}"
        );
        assert_eq!((ran.status, ran.err.as_str()), (1, ""));
    }
}

// REQ-LEDGER-003, FORMATS section 3.3: the content knows which of the two is false.
#[test]
fn two_entries_for_one_snapshot_fail_structure() {
    let mut planted = Planted::new("sha1");
    let manifest = manifest(&session(1), 1, TRANSCRIPT);
    let (own, other) = (entry(&manifest), false_entry(&manifest));
    planted.add([of(&other)]);
    let second = own.path().max(other.path());
    let snapshot = manifest.snapshot_id().as_str();
    let commit = git(&planted.store, &["rev-parse", &name(&session(1))]);
    expect(
        &planted.verify(),
        ["fail", "pass", "fail"],
        &[
            "structure: 1 problem".to_string(),
            format!("  {second}: one of several different entries for the snapshot {snapshot}"),
            "content: 1 problem".to_string(),
            format!(
                "  {} (commit {}) snapshots/{snapshot}/manifest: the entry {} of the ledger is not the one that this manifest gives",
                name(&session(1)),
                commit.trim(),
                other.id().as_str()
            ),
        ],
    );
}

// REQ-LEDGER-003: without `format`, or with one that nobody knows.
#[test]
fn a_ledger_without_its_format_fails() {
    for (format, words) in [
        (None, "this file is missing"),
        (
            Some("gitregister-ledger 9\n"),
            "not ledger format 1; a newer gitregister may be able to read it",
        ),
    ] {
        let mut planted = Planted::new("sha1");
        planted.files.remove(0);
        planted
            .files
            .extend(format.map(|text| file("format", text)));
        planted.head = plant::commit(&planted.store, &planted.files);
        plant::point(&planted.store, LEDGER_REF, planted.head.as_str());
        let lines = [
            "structure: 1 problem".to_string(),
            format!("  format: {words}"),
        ];
        expect(&planted.verify(), ["fail", "pass", "pass"], &lines);
    }
}

// REQ-NFR-007
#[test]
fn records_of_a_newer_format_pass_and_are_counted() {
    let mut planted = Planted::new("sha1");
    let newer = text(&link(2, 1, 0)).replace("\"v\":1", "\"v\":2");
    let class = r#"{"t":"note","v":1}"#;
    planted.add([
        file(record_path("links", &key(2), newer.as_bytes()), &newer),
        file(record_path("note", &key(2), class.as_bytes()), class),
    ]);
    let ran = planted.verify();
    expect(&ran, ["pass", "pass", "pass"], &[]);
    let line = "structure   pass         all of it (no earlier good check is noted): 5 records, 2 of a newer format\n";
    assert!(ran.out.starts_with(line), "{}", ran.out);
}

// REQ-LEDGER-001, REQ-LEDGER-003: every way in which a commit can lose what a parent has. The commit that did it is named,
// also after a good one.
#[test]
fn a_commit_that_does_not_only_add_fails_history() {
    let removed = |planted: &mut Planted| {
        let gone = planted.files.remove(1);
        (gone, "removed by this commit; its parent {} has it")
    };
    let made_executable = |planted: &mut Planted| {
        planted.files[1].mode = "100755";
        let words = "changed by this commit; its parent {} has it otherwise";
        (planted.files[1].clone(), words)
    };
    let changed = |planted: &mut Planted| {
        planted.files[1].content = b"{}".to_vec();
        let words = "changed by this commit; its parent {} has it otherwise";
        (planted.files[1].clone(), words)
    };
    let made_a_link = |planted: &mut Planted| {
        planted.files[1].mode = "120000";
        let words = "made another type of file by this commit; it was one in its parent {}";
        (planted.files[1].clone(), words)
    };
    type Damage<'a> = &'a dyn Fn(&mut Planted) -> (File, &'static str);
    let cases: [(Damage<'_>, bool); 4] = [
        (&removed, true),
        (&made_executable, false),
        (&changed, false),
        (&made_a_link, false),
    ];
    for format in ["sha1", "sha256"] {
        for (damage, is_valid_tree) in cases {
            let mut planted = Planted::new(format);
            // The check begins after this one, and finds it all the same with `--full`.
            assert_eq!(planted.verify().status, 0);
            let parent = planted.head.clone();
            let good = planted.files.clone();
            let (file, words) = damage(&mut planted);
            let bad = planted.commit();
            // Putting it back does not repair the history.
            if !is_valid_tree {
                planted.files = good;
            }
            planted.add([of(&link(7, 1, 0))]);
            let path = String::from_utf8(file.path).unwrap();
            let line = format!(
                "  {path} (commit {}): {}",
                bad.as_str(),
                words.replace("{}", parent.as_str())
            );
            let runs = [&["verify"][..], &["verify", "--full"], &["verify"]];
            for (number, arguments) in runs.into_iter().enumerate() {
                let ran = planted.fixture.run(arguments);
                let found = below(&ran);
                assert!(found.contains(&line.as_str()), "{line}\n{}", ran.out);
                // No session is new, so the first run looks at no transcript.
                let content = if number == 0 { "not checked" } else { "pass" };
                let expected = ["pass", "fail", "not checked", content];
                assert_eq!(results(&ran), expected, "{}", ran.out);
                assert_eq!(ran.status, 1);
            }
        }
    }
}

// REQ-LEDGER-001, REQ-LEDGER-003: a merge is compared with each of its parents.
#[test]
fn a_merge_that_drops_a_record_of_one_parent_fails_history() {
    for dropped in [0, 1] {
        let planted = Planted::new("sha1");
        let own = [of(&link(8, 1, 0)), of(&link(9, 1, 0))];
        let sides = own.clone().map(|own| {
            let files = [planted.files.clone(), vec![own]].concat();
            let base = Some(&planted.head);
            plant::commit_at(&planted.store, 2, "records\n", base, &files)
        });
        let files = [planted.files.clone(), vec![own[1 - dropped].clone()]].concat();
        let tree = plant::commit(&planted.store, &files);
        let merge = git(
            &planted.store,
            &[
                "commit-tree",
                "-m",
                "merge",
                "-p",
                sides[0].as_str(),
                "-p",
                sides[1].as_str(),
                &format!("{}^{{tree}}", tree.as_str()),
            ],
        );
        let merge = merge.trim();
        plant::point(&planted.store, LEDGER_REF, merge);
        let path = String::from_utf8(own[dropped].path.clone()).unwrap();
        expect(
            &planted.verify(),
            ["pass", "fail", "pass"],
            &[
                "history: 1 problem".to_string(),
                format!(
                    "  {path} (commit {merge}): removed by this commit; its parent {} has it",
                    sides[dropped].as_str()
                ),
            ],
        );
        assert!(
            fs::metadata(planted.state()).is_err(),
            "no note about a bad history"
        );
    }
}

// REQ-LEDGER-003: each clause of "content" in ARCHITECTURE section 5.8, and what FORMATS section 4 calls an invalid tree.
#[test]
fn a_session_that_is_not_what_was_recorded_fails_content() {
    let one = manifest(&session(1), 1, TRANSCRIPT);
    let snapshot = one.snapshot_id().as_str().to_string();
    let transcript = format!(" snapshots/{snapshot}/transcript");
    let own_manifest = format!(" snapshots/{snapshot}/manifest");
    let ended = one.body().ended().seconds();
    let mut flipped = TRANSCRIPT.to_vec();
    flipped[3] ^= 1;
    let longer = [TRANSCRIPT, b"\n"].concat();
    let stranger = manifest(&session(1), 5, TRANSCRIPT);
    let not_its_id = {
        let mut files = session_files(&one, TRANSCRIPT);
        files[1].content = stranger.encode().to_vec();
        files
    };
    let with_more = |more: File| {
        let mut files = session_files(&one, TRANSCRIPT);
        files.push(more);
        files
    };
    let without = |at: usize| {
        let mut files = session_files(&one, TRANSCRIPT);
        files.remove(at);
        files
    };
    let cases: Vec<(Vec<File>, u64, String, &str)> = vec![
        (
            session_files(&one, &flipped),
            ended,
            transcript.clone(),
            "the transcript has another hash than its manifest says",
        ),
        (
            session_files(&one, &longer),
            ended,
            transcript.clone(),
            "the transcript has another size than its manifest says",
        ),
        (
            not_its_id,
            stranger.body().ended().seconds(),
            own_manifest.clone(),
            "the manifest belongs to another snapshot ID",
        ),
        (
            session_files(&stranger, TRANSCRIPT),
            stranger.body().ended().seconds(),
            format!(" snapshots/{}/manifest", stranger.snapshot_id().as_str()),
            "the ledger has no entry for this snapshot",
        ),
        (
            with_more(file("readme", "x")),
            ended,
            " readme".to_string(),
            "a session tree has nothing at such a path",
        ),
        (
            with_more(file("snapshots/x/y", "x")),
            ended,
            " snapshots/x".to_string(),
            "not a regular file with mode 100644",
        ),
        (
            without(0),
            ended,
            " format".to_string(),
            "this file is missing",
        ),
        (
            without(1),
            ended,
            own_manifest.clone(),
            "the manifest of this transcript is missing",
        ),
        (
            without(2),
            ended,
            transcript.clone(),
            "the transcript of this snapshot is missing",
        ),
        (
            session_files(&one, TRANSCRIPT),
            ended + 1,
            String::new(),
            "not the commit that the format fixes for this tree: it has a parent, or another text",
        ),
    ];
    for (number, (files, ended, path, words)) in cases.into_iter().enumerate() {
        let format = ["sha1", "sha256"][number % 2];
        let planted = Planted::new(format);
        let commit = session_at(&planted.store, &session(1), ended, &files);
        expect(
            &planted.verify(),
            ["pass", "pass", "fail"],
            &[
                "content: 1 problem".to_string(),
                format!(
                    "  {} (commit {}){path}: {words}",
                    name(&session(1)),
                    commit.as_str()
                ),
            ],
        );
    }
}

// REQ-LEDGER-003: a session commit with a parent, the manifest of another session, and an entry that is the only one for its
// snapshot and says something else.
#[test]
fn a_session_with_a_parent_of_another_session_or_with_a_false_entry_fails_content() {
    let one = manifest(&session(1), 1, TRANSCRIPT);
    let snapshot = one.snapshot_id().as_str();

    let planted = Planted::new("sha1");
    let files = session_files(&one, TRANSCRIPT);
    let old = git(&planted.store, &["rev-parse", &name(&session(1))]);
    let old = CommitId::new(old.trim()).unwrap();
    let message = format!("session {}\n", session(1).id().as_str());
    let ended = one.body().ended().seconds();
    let commit = plant::commit_at(&planted.store, ended, &message, Some(&old), &files);
    plant::point(&planted.store, &name(&session(1)), commit.as_str());
    let line = |commit: &CommitId, words: &str| {
        [
            "content: 1 problem".to_string(),
            format!(
                "  {} (commit {}){words}",
                name(&session(1)),
                commit.as_str()
            ),
        ]
    };
    let words =
        ": not the commit that the format fixes for this tree: it has a parent, or another text";
    expect(
        &planted.verify(),
        ["pass", "pass", "fail"],
        &line(&commit, words),
    );

    let planted = Planted::new("sha1");
    let other = manifest(&session(2), 2, TRANSCRIPT);
    let commit = session_commit(&planted.store, &other, TRANSCRIPT);
    git(
        &planted.store,
        &["update-ref", &name(&session(1)), commit.as_str()],
    );
    let ran = planted.verify();
    assert_eq!(results(&ran), ["pass", "pass", "not checked", "fail"]);
    assert!(
        below(&ran)[1].starts_with(&format!("  {} (commit", name(&session(1)))),
        "{}",
        ran.out
    );

    let mut planted = Planted::new("sha256");
    let own = of(&entry(&one));
    planted.files.retain(|file| file.path != own.path);
    let lie = false_entry(&one);
    planted.files.push(of(&lie));
    planted.head = plant::commit(&planted.store, &planted.files);
    plant::point(&planted.store, LEDGER_REF, planted.head.as_str());
    let commit = git(&planted.store, &["rev-parse", &name(&session(1))]);
    let commit = CommitId::new(commit.trim()).unwrap();
    let words = format!(
        " snapshots/{snapshot}/manifest: the entry {} of the ledger is not the one that this manifest gives",
        lie.id().as_str()
    );
    expect(
        &planted.verify(),
        ["pass", "pass", "fail"],
        &line(&commit, &words),
    );
}

/// Takes an object out of the store, which has to be a file of its own.
fn lose(store: &str, id: &str) {
    let path = format!("{store}/objects/{}/{}", &id[..2], &id[2..]);
    fs::remove_file(path).unwrap();
}

fn parse(store: &str, name: &str) -> String {
    git(store, &["rev-parse", name]).trim().to_string()
}

/// Replaces what the file of an object has.
fn spoil(store: &str, id: &str, by: impl Fn(Vec<u8>) -> Vec<u8>) {
    let path = format!("{store}/objects/{}/{}", &id[..2], &id[2..]);
    let bytes = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    fs::write(&path, by(bytes)).unwrap();
}

// REQ-LEDGER-003: an object that is missing or damaged on the disk is a problem with a name, and the rest is still checked.
#[test]
fn an_object_that_is_lost_is_named_and_the_rest_is_checked() {
    let missing = "missing in the store, or damaged there";
    let one = manifest(&session(1), 1, TRANSCRIPT);
    let snapshot = one.snapshot_id().as_str();
    let record = link(1, 1, 0);
    let directory = record.path().rsplit_once('/').unwrap().0.to_string();
    let session_name = name(&session(1));
    let transcript = format!("snapshots/{snapshot}/transcript");
    let manifest_path = format!("snapshots/{snapshot}/manifest");

    type Harm = fn(&str, &str);
    let harms: [Harm; 5] = [
        lose,
        |store, id| spoil(store, id, |_| Vec::new()),
        |store, id| spoil(store, id, |_| b"no zlib at all".to_vec()),
        // Git reads what it is and then stops within its content.
        |store, id| spoil(store, id, |bytes| bytes[..bytes.len() - 5].to_vec()),
        |store, id| spoil(store, id, |bytes| bytes[..bytes.len() * 2 / 3].to_vec()),
    ];
    for harm in harms {
        // Of the ledger: a record, a directory, the tree at the top.
        for (object, named) in [
            (format!("{LEDGER_REF}:{}", record.path()), record.path()),
            (format!("{LEDGER_REF}:{directory}"), &directory),
            (format!("{LEDGER_REF}^{{tree}}"), LEDGER_REF),
        ] {
            let planted = Planted::new("sha1");
            harm(&planted.store, &parse(&planted.store, &object));
            let ran = planted.verify();
            assert_eq!(ran.status, 1, "{}{}", ran.out, ran.err);
            let line = format!("  {named}: {missing}");
            assert!(below(&ran).contains(&line.as_str()), "{line}\n{}", ran.out);
            assert_eq!(results(&ran)[0], "fail");
            if named != LEDGER_REF {
                assert_eq!(results(&ran)[3], "pass");
            }
        }
        // Of a session: the transcript, the manifest, the tree, the commit.
        for (object, named) in [
            (
                format!("{session_name}:{transcript}"),
                format!(" {transcript}"),
            ),
            (
                format!("{session_name}:{manifest_path}"),
                format!(" {manifest_path}"),
            ),
            (
                format!("{session_name}:snapshots"),
                " snapshots".to_string(),
            ),
            (format!("{session_name}^{{tree}}"), String::new()),
            (session_name.clone(), String::new()),
        ] {
            let planted = Planted::new("sha1");
            // The two sessions share the transcript, so the second gets another one.
            let other = manifest(&session(2), 3, b"other\n");
            session_commit(&planted.store, &other, b"other\n");
            let mut planted = planted;
            planted.add([of(&entry(&other))]);
            let commit = parse(&planted.store, &session_name);
            harm(&planted.store, &parse(&planted.store, &object));
            let line = format!("  {session_name} (commit {commit}){named}: {missing}");
            let lines = ["content: 1 problem".to_string(), line];
            expect(&planted.verify(), ["pass", "pass", "fail"], &lines);
        }
    }
}

// REQ-LEDGER-003: "Ledger history missing … never passed" (ARCHITECTURE section 7.4). A commit is missing, a tree of an earlier
// commit is, or a file tells Git that the history begins later.
#[test]
fn a_history_with_a_gap_never_passes() {
    let words = "what this commit changed cannot be read; an object of it or of a parent is missing or damaged";
    let grown = || {
        let mut planted = Planted::new("sha1");
        let first = planted.head.clone();
        let second = planted.add([of(&link(5, 1, 0))]);
        let third = planted.add([of(&link(6, 1, 0))]);
        (planted, first, second, third)
    };
    let (planted, first, _, third) = grown();
    lose(&planted.store, first.as_str());
    let line = |commit: &CommitId| {
        [
            "history: 1 problem".to_string(),
            format!("  {LEDGER_REF} (commit {}): {words}", commit.as_str()),
        ]
    };
    expect(&planted.verify(), ["pass", "fail", "pass"], &line(&third));

    // Both commits that need the tree of the second one.
    let (planted, _, second, third) = grown();
    lose(
        &planted.store,
        &parse(&planted.store, &format!("{}^{{tree}}", second.as_str())),
    );
    let ran = planted.verify();
    assert_eq!(results(&ran), ["pass", "fail", "not checked", "pass"]);
    for commit in [&second, &third] {
        assert!(
            below(&ran).contains(&line(commit)[1].as_str()),
            "{}",
            ran.out
        );
    }

    let (planted, _, second, _) = grown();
    fs::write(
        format!("{}/shallow", planted.store),
        format!("{}\n", second.as_str()),
    )
    .unwrap();
    expect(&planted.verify(), ["pass", "fail", "pass"], &line(&second));
}

// REQ-LEDGER-003: a ledger ref that leads nowhere is a failure and no error, and the transcripts are not called good.
#[test]
fn a_ledger_that_cannot_be_opened_fails() {
    let nowhere = "1".repeat(40);
    for (content, words) in [
        ("garbage\n", "not a readable ref"),
        (
            &*format!("{nowhere}\n"),
            "missing in the store, or damaged there",
        ),
    ] {
        let planted = Planted::new("sha1");
        fs::write(format!("{}/{LEDGER_REF}", planted.store), content).unwrap();
        let ran = planted.verify();
        let lines = [
            "structure: 1 problem".to_string(),
            format!("  {LEDGER_REF}: {words}"),
        ];
        assert_eq!(below(&ran), lines, "{}{}", ran.out, ran.err);
        let expected = ["fail", "not checked", "not checked", "not checked"];
        assert_eq!(results(&ran), expected);
        assert_eq!(ran.out.matches("the ledger cannot be opened").count(), 3);
        assert_eq!(ran.status, 1);
    }
    // The ref of a session.
    let planted = Planted::new("sha1");
    let session = name(&session(1));
    fs::write(format!("{}/{session}", planted.store), "").unwrap();
    let lines = [
        "content: 1 problem".to_string(),
        format!("  {session}: not a readable ref"),
    ];
    expect(&planted.verify(), ["pass", "pass", "fail"], &lines);
}

/// A store with ten problems, and a part of the line of each.
pub fn ten_problems() -> (Planted, Vec<String>) {
    let mut planted = Planted::new("sha1");
    let good = link(2, 1, 0);
    let spaced = text(&good).replace("\"commit\":", "\"commit\": ");
    let spaced_path = record_path("links", &key(2), spaced.as_bytes());
    let elsewhere = format!("links/{}/{}/{HASH}", &key(3)[..2], key(3));
    let executable = link(4, 1, 0);
    let first = manifest(&session(1), 1, TRANSCRIPT);
    let lie = false_entry(&first);
    let second = entry(&first).path().max(lie.path()).to_string();
    let four = manifest(&session(4), 4, TRANSCRIPT);
    let mut gone = planted.files.remove(1);
    let parent = planted.commit();
    planted.add([
        file(&spaced_path, &spaced),
        file(&elsewhere, good.encode()),
        with_mode("100755", executable.path(), executable.encode()),
        file("links/readme", "x"),
        of(&lie),
        of(&entry(&four)),
    ]);
    let mut flipped = TRANSCRIPT.to_vec();
    flipped[3] ^= 1;
    session_commit(
        &planted.store,
        &manifest(&session(2), 2, TRANSCRIPT),
        &flipped,
    );
    session_commit(
        &planted.store,
        &manifest(&session(3), 3, TRANSCRIPT),
        TRANSCRIPT,
    );
    let longer = [TRANSCRIPT, b"\n"].concat();
    session_commit(&planted.store, &four, &longer);
    let gone = String::from_utf8(std::mem::take(&mut gone.path)).unwrap();
    let parts = vec![
        format!("  {spaced_path}: "),
        format!("  {elsewhere}: the record belongs at another path"),
        format!("  {}: not a regular file", executable.path()),
        "  links/readme: a ledger has nothing".to_string(),
        format!("  {second}: one of several different entries"),
        format!(
            "  {gone} (commit {}): removed by this commit",
            parent.as_str()
        ),
        format!(
            "the entry {} of the ledger is not the one",
            lie.id().as_str()
        ),
        "the transcript has another hash".to_string(),
        "the ledger has no entry for this snapshot".to_string(),
        "the transcript has another size".to_string(),
    ];
    (planted, parts)
}

// REQ-LEDGER-003, REQ-NFR-006: ten problems at once: ten lines, and ten members of the JSON.
#[test]
fn all_of_ten_problems_are_reported() {
    let (planted, parts) = ten_problems();
    let ran = planted.verify();
    assert_eq!(results(&ran), ["fail", "fail", "not checked", "fail"]);
    let found = below(&ran);
    assert_eq!(
        found.iter().filter(|line| line.starts_with("  ")).count(),
        10
    );
    for part in &parts {
        let lines = found.iter().filter(|line| line.contains(part.as_str()));
        assert_eq!(lines.count(), 1, "{part}\n{}", ran.out);
    }
    let ran = planted.fixture.run(&["verify", "--json"]);
    assert_eq!((ran.status, ran.err.as_str()), (1, ""));
    let json = ran.json();
    assert_eq!(json.get("error"), None);
    let count = |name: &str| {
        let result = json.get(name).unwrap();
        assert_eq!(result.get("result").unwrap().as_str(), Some("fail"));
        let problems = result.get("problems").unwrap().as_array().unwrap();
        let count = result.get("problemCount").unwrap();
        assert_eq!(count, &Json::Number(problems.len().to_string()));
        problems.len()
    };
    assert_eq!(["structure", "history", "content"].map(count), [5, 1, 4]);
}

// REQ-LEDGER-003: the document, member by member.
#[test]
fn the_json_has_what_the_text_says() {
    let mut planted = Planted::new("sha1");
    planted.add([file("links/readme", "x")]);
    let run = |planted: &Planted| planted.fixture.run(&["verify", "--json"]).out;
    assert_eq!(
        run(&planted),
        concat!(
            r#"{"structure":{"result":"fail","records":4,"newerFormat":0,"covered":"all of it","because":"no earlier good check is noted","problemCount":1,"problems":[{"name":"links/readme","problem":"a ledger has nothing at such a path"}]},"#,
            r#""history":{"result":"pass","ledger":"local","commits":2,"covered":"all of it","because":"no earlier good check is noted","problemCount":0,"problems":[]},"#,
            r#""signatures":{"result":"not checked","reason":"signing is not required"},"#,
            r#""content":{"result":"pass","transcripts":2,"sessionsWithoutTranscript":0,"newerFormat":0,"covered":"all of it","because":"no earlier good check is noted","problemCount":0,"problems":[]}}"#,
            "\n"
        )
    );

    planted.files.pop();
    planted.head = plant::commit(&planted.store, &planted.files);
    plant::point(&planted.store, LEDGER_REF, planted.head.as_str());
    let last = planted.head.clone();
    assert_eq!(planted.verify().status, 0);
    planted.add([of(&link(5, 1, 0))]);
    let covered = format!(
        r#""covered":"since the last check","since":"{}","problemCount":0,"problems":[]"#,
        last.as_str()
    );
    assert_eq!(
        run(&planted),
        [
            r#"{"structure":{"result":"pass","records":1,"newerFormat":0,"#,
            &covered,
            r#"},"history":{"result":"pass","ledger":"local","commits":1,"#,
            &covered,
            r#"},"signatures":{"result":"not checked","reason":"signing is not required"},"content":{"result":"not checked","reason":"nothing new since the last check","transcripts":0,"sessionsWithoutTranscript":0,"newerFormat":0,"#,
            &covered,
            "}}\n"
        ]
        .concat()
    );
}

// REQ-LEDGER-003: at most 50 lines for a result, and all of them in the JSON.
#[test]
fn many_problems_are_cut_in_the_text_only() {
    let mut planted = Planted::new("sha1");
    planted.add((0..51).map(|number| file(format!("links/x{number:02}"), "x")));
    let ran = planted.verify();
    let found = below(&ran);
    assert_eq!(found.len(), 52);
    assert_eq!(
        (found[0], found[51]),
        ("structure: 51 problems", "  and 1 more")
    );
    let json = planted.fixture.run(&["verify", "--json"]).json();
    let problems = json.get("structure").unwrap().get("problems").unwrap();
    assert_eq!(problems.as_array().unwrap().len(), 51);
}

// REQ-LEDGER-003: why all of it was looked at. A note of a newer version is not replaced (FORMATS section 6), and a
// place that cannot be written is said and is no failure.
#[test]
fn the_note_says_where_the_check_begins() {
    let mut planted = Planted::new("sha1");
    let state = planted.state();
    let all = |because: &str| {
        [
            ("structure", "", "3 records"),
            ("history", "local ledger, ", "1 commit"),
            ("content", "", "2 transcripts"),
        ]
        .map(|(name, of, count)| {
            format!("{name:<10}  pass         {of}all of it ({because}): {count}\n")
        })
    };
    let note = |commit: &str| format!(r#"{{"commit":"{commit}","t":"verified","v":1}}"#);
    let stranger = plant::commit(&planted.store, &planted.files[..1]);
    // A commit before the head whose files are gone. The history has it, and nothing can be compared with it.
    let without_files = |planted: &mut Planted| {
        let parent = planted.head.clone();
        planted.add([of(&link(6, 1, 0))]);
        let tree = git(
            &planted.store,
            &["rev-parse", &format!("{}^{{tree}}", parent.as_str())],
        );
        lose(&planted.store, tree.trim());
        parent
    };
    for (content, because, is_replaced) in [
        (
            "{damaged".to_string(),
            "the note about the last check cannot be read",
            true,
        ),
        (
            note(&"1".repeat(40)),
            "the store lacks the commit of the last check",
            true,
        ),
        (
            note(stranger.as_str()),
            "the commit of the last check is not one of this ledger",
            true,
        ),
        (
            note(planted.head.as_str()).replace("\"v\":1", "\"v\":2"),
            "a newer gitregister wrote the note about the last check",
            false,
        ),
    ] {
        crate::write(&state, content.as_bytes());
        let ran = planted.verify();
        for line in all(because) {
            assert!(ran.out.contains(&line), "{line}{}", ran.out);
        }
        assert_eq!(ran.status, 0);
        let expected = if is_replaced {
            note(planted.head.as_str())
        } else {
            content
        };
        assert_eq!(fs::read_to_string(&state).unwrap(), expected);
    }

    fs::write(&state, note(planted.head.as_str())).unwrap();
    planted.add([of(&link(5, 1, 0))]);
    let ran = planted.verify();
    assert!(
        ran.out
            .contains("local ledger, 1 commit since the last check\n"),
        "{}",
        ran.out
    );

    fs::remove_file(&state).unwrap();
    fs::create_dir(&state).unwrap();
    let ran = planted.verify();
    let line = "all of it (the note about the last check cannot be read): 2 commits; how far that went could not be noted, so the next run looks at it again\n";
    assert!(ran.out.contains(line), "{}", ran.out);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));

    fs::remove_dir(&state).unwrap();
    let last = without_files(&mut planted);
    crate::write(&state, note(last.as_str()).as_bytes());
    let ran = planted.verify();
    let line = "structure   pass         all of it (the ledger of the last check cannot be read): 5 records\n";
    assert!(ran.out.starts_with(line), "{}", ran.out);
    assert_eq!(results(&ran), ["pass", "fail", "not checked", "pass"]);
}

// REQ-LEDGER-003: "Not checked for sessions with no local transcript, listed by count".
#[test]
fn sessions_without_a_transcript_are_counted() {
    let mut planted = Planted::new("sha1");
    git(&planted.store, &["update-ref", "-d", &name(&session(1))]);
    let ran = planted.verify();
    expect(&ran, ["pass", "pass", "pass"], &[]);
    let line = "content     pass         all of it (no earlier good check is noted): 1 transcript; 1 session has no transcript here\n";
    assert!(ran.out.ends_with(line), "{}", ran.out);
    git(&planted.store, &["update-ref", "-d", &name(&session(2))]);
    let ran = planted.fixture.run(&["verify", "--full"]);
    expect(&ran, ["pass", "pass", "not checked"], &[]);
    let line = "content     not checked  all of it (--full asks for it): no transcript; 2 sessions have no transcript here\n";
    assert!(ran.out.ends_with(line), "{}", ran.out);
    // That is no reason to look at everything again. A session that is new is counted by itself.
    let three = manifest(&session(3), 3, TRANSCRIPT);
    planted.add([of(&entry(&three))]);
    let ran = planted.verify();
    expect(&ran, ["pass", "pass", "not checked"], &[]);
    let line = "content     not checked  no new transcript since the last check; 1 session has no transcript here\n";
    assert!(ran.out.ends_with(line), "{}", ran.out);

    // One that a newer version wrote.
    let files = [file("format", "gitregister-session 9\n")];
    session_at(&planted.store, &session(1), 1, &files);
    fs::remove_file(planted.state()).unwrap();
    let ran = planted.verify();
    expect(&ran, ["pass", "pass", "not checked"], &[]);
    // A later version can read it, so the next check has to come back to it.
    assert!(fs::metadata(planted.state()).is_err());
    assert!(
        ran.out.contains("1 session written by a newer gitregister"),
        "{}",
        ran.out
    );
}

// REQ-LEDGER-003: nothing recorded is not a pass. No store and a store that is none are status 2.
#[test]
fn without_a_ledger_nothing_is_checked_and_without_a_store_it_cannot_run() {
    let fixture = Fixture::with_store("sha1");
    let before = fixture.everything();
    let ran = fixture.run(&["verify"]);
    assert_eq!(
        ran.out,
        "structure   not checked  nothing is recorded\n\
         history     not checked  nothing is recorded\n\
         signatures  not checked  signing is not required\n\
         content     not checked  nothing is recorded\n"
    );
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(fixture.everything(), before);

    fs::remove_file(format!("{}/HEAD", fixture.store())).unwrap();
    let ran = fixture.run(&["verify"]);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains("is not a Git repository"), "{}", ran.err);

    let fixture = Fixture::new("sha1");
    let before = fixture.everything();
    for command in ["verify", "repair"] {
        let ran = fixture.run(&[command]);
        let words = "gitregister: this repository has no register yet. Run 'gitregister init'.\n";
        assert_eq!(
            (ran.status, ran.out.as_str(), ran.err.as_str()),
            (2, "", words)
        );
    }
    assert_eq!(fixture.everything(), before);
}

// REQ-LEDGER-003: Git that gives no answer is status 2 and never a result, at whatever call it happens. It takes no lock.
#[test]
fn a_failure_of_the_machine_is_no_result() {
    let planted = Planted::new("sha1");
    let mut machine = Disturbed::new(&planted.fixture.code);
    let whole = run_on(&["verify"], &mut machine);
    assert_eq!((whole.status, machine.locked), (0, 0));
    let calls = machine.calls;
    drop(machine);
    for at in 1..=calls {
        let _ = fs::remove_file(planted.state());
        let mut machine = Disturbed::new(&planted.fixture.code);
        machine.fault = Some((at, crate::disturbed::Fault::EndsAfter));
        let ran = run_on(&["verify"], &mut machine);
        match ran.status {
            2 => assert_eq!(ran.out, "", "{at}"),
            // Only the note is left at that point, and what was found out before it is right.
            status => {
                assert_eq!(status, 0, "{at}: {}", ran.out);
                assert!(at + 1 >= calls, "{at} of {calls}");
            }
        }
    }
}

// REQ-NFR-006, REQ-REDACT-001: what is in a damaged record or transcript is printed nowhere and logged nowhere.
#[test]
fn no_byte_of_the_content_is_told() {
    let secret = "correct-horse-battery";
    let mut planted = Planted::new("sha1");
    let with_secret =
        text(&link(2, 1, 0)).replace("\"kind\":\"agent\"", &format!("\"kind\":\"{secret}\""));
    assert!(with_secret.contains(secret));
    let as_key = format!(r#"{{"{secret}":1,"t":"link","v":1}}"#);
    let cut = format!("{{\"commit\":\"{secret}");
    let files = [&with_secret, &as_key, &cut]
        .map(|bad| file(record_path("links", &key(2), bad.as_bytes()), bad));
    planted.add(files);
    planted.files.pop();
    planted.commit();
    let one = manifest(&session(1), 1, TRANSCRIPT);
    session_commit(&planted.store, &one, secret.as_bytes());
    let mut files = session_files(&manifest(&session(2), 2, TRANSCRIPT), TRANSCRIPT);
    files[1].content = secret.as_bytes().to_vec();
    session_at(&planted.store, &session(2), 1, &files);
    let captured = format!(
        "{}/state/captured/{}",
        planted.fixture.register(),
        session(1).id().as_str()
    );
    crate::write(&captured, secret.as_bytes());
    crate::write(&planted.state(), secret.as_bytes());

    let is_told = |text: &str| text.contains(secret) || text.contains(&secret[..12]);
    for arguments in [
        &["verify"][..],
        &["verify", "--full", "--json"],
        &["doctor"],
        &["repair", "--json"],
        &["repair", "--nothing-running"],
        &["verify"],
    ] {
        let ran = match arguments {
            ["doctor"] => planted.fixture.run(arguments),
            _ => run_on(arguments, &mut Disturbed::new(&planted.fixture.code)),
        };
        assert!(
            !is_told(&ran.out) && !is_told(&ran.err),
            "{arguments:?}: {}{}",
            ran.out,
            ran.err
        );
    }
    let store = planted.store.clone();
    for (path, content) in everything(&planted.fixture.register()) {
        // The store keeps what it had, packed.
        if !path.starts_with(&store) {
            assert!(!is_told(&String::from_utf8_lossy(&content)), "{path:?}");
        }
    }
}

// REQ-NFR-008: thirteen trees that make more files than any disk has. What cannot be a directory of a ledger or of a session
// is one problem, however much it holds.
#[test]
fn a_few_objects_that_make_a_huge_tree_end_in_a_result() {
    let mut planted = Planted::new("sha1");
    let mut id = git_with(&planted.store, &["mktree"], b"");
    for _ in 0..12 {
        let line = |number: u32| format!("040000 tree {id}\t{number:040x}\n");
        let tree: String = (0..1_000).map(line).collect();
        id = git_with(&planted.store, &["mktree"], tree.as_bytes());
    }
    let commit = |entries: String| {
        let top = git_with(&planted.store, &["mktree"], entries.as_bytes());
        git(&planted.store, &["commit-tree", "-m", "x", &top])
            .trim()
            .to_string()
    };
    let fan = git_with(
        &planted.store,
        &["mktree"],
        format!("040000 tree {id}\t00\n").as_bytes(),
    );
    let ledger = commit(format!("040000 tree {fan}\tlinks\n"));
    let of_session = commit(format!("040000 tree {id}\tsnapshots\n"));
    plant::point(&planted.store, &name(&session(1)), &of_session);
    planted.head = CommitId::new(&ledger).unwrap();
    plant::point(&planted.store, LEDGER_REF, &ledger);
    let ran = planted.verify();
    assert_eq!((ran.status, ran.err.as_str()), (1, ""));
    assert_eq!(
        results(&ran),
        ["fail", "pass", "not checked", "fail"],
        "{}",
        ran.out
    );
}

// REQ-LEDGER-003: a purge took the content away everywhere, so nothing is missing.
#[test]
fn a_purged_session_is_not_one_without_a_transcript() {
    let mut planted = Planted::new("sha1");
    git(&planted.store, &["update-ref", "-d", &name(&session(1))]);
    planted.add([of(&tombstone(1, None))]);
    let ran = planted.verify();
    assert!(ran.out.ends_with("): 1 transcript\n"), "{}", ran.out);
}

/// Takes the bytes of a record and of the transcript of a session out of the store, and gives the lines about them.
fn lose_both(planted: &Planted, record: &Record, manifest: &Manifest) -> [String; 2] {
    let of = |name: &str| git(&planted.store, &["rev-parse", name]).trim().to_string();
    let session = name(manifest.body().session());
    let path = format!("snapshots/{}/transcript", manifest.snapshot_id().as_str());
    lose(
        &planted.store,
        &of(&format!("{LEDGER_REF}:{}", record.path())),
    );
    lose(&planted.store, &of(&format!("{session}:{path}")));
    [
        format!(
            "  {}: missing in the store, or damaged there",
            record.path()
        ),
        format!(
            "  {session} (commit {}) {path}: missing in the store, or damaged there",
            of(&session)
        ),
    ]
}

// REQ-LEDGER-003, ARCHITECTURE section 5.8 "What a check without `--full` covers": damage to what was checked before is
// found with `--full` and not without it, and the line says that nothing else was looked at. When it was found, the note
// goes, so that no later check passes over it.
#[test]
fn damage_to_what_was_checked_before_is_found_by_a_full_check() {
    for format in ["sha1", "sha256"] {
        let mut planted = Planted::new(format);
        // A transcript of its own, because the two sessions have the same.
        let three = manifest(&session(3), 3, b"three\n");
        session_commit(&planted.store, &three, b"three\n");
        planted.add([of(&entry(&three))]);
        assert_eq!(planted.verify().status, 0);
        let lines = lose_both(&planted, &link(1, 1, 0), &three);

        let ran = planted.verify();
        expect(&ran, ["pass", "pass", "not checked"], &[]);
        assert_eq!(
            ran.out.matches("nothing new since the last check").count(),
            3
        );
        // The same beside something new.
        let more = link(5, 1, 0);
        let tree = git(&planted.store, &["ls-tree", "-r", LEDGER_REF]);
        let blob = plant::object(&planted.store, "blob", more.encode());
        let index = planted.fixture.dir.at("index");
        let info = format!("{tree}100644 blob {blob}\t{}\n", more.path());
        let run = |arguments: &[&str], input: &str| {
            let quoted = arguments.join(" ");
            let script = format!("GIT_INDEX_FILE='{index}' git {quoted}");
            let mut child = std::process::Command::new("/bin/sh")
                .envs([crate::support::ceiling()])
                .args(["-c", &script])
                .current_dir(&planted.store)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            std::io::Write::write_all(&mut child.stdin.take().unwrap(), input.as_bytes()).unwrap();
            String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
        };
        run(&["update-index", "--index-info"], &info);
        let tree = run(&["write-tree", "--missing-ok"], "");
        let head = planted.head.as_str();
        let new = git(
            &planted.store,
            &["commit-tree", "-m", "x", "-p", head, tree.trim()],
        );
        plant::point(&planted.store, LEDGER_REF, new.trim());
        let ran = planted.verify();
        expect(&ran, ["pass", "pass", "not checked"], &[]);
        assert!(
            ran.out
                .contains("pass         1 record since the last check\n"),
            "{}",
            ran.out
        );

        for arguments in [&["verify", "--full"][..], &["verify"]] {
            let ran = planted.fixture.run(arguments);
            let [record, transcript] = &lines;
            expect(
                &ran,
                ["fail", "pass", "fail"],
                &[
                    "structure: 1 problem".to_string(),
                    record.clone(),
                    "content: 1 problem".to_string(),
                    transcript.clone(),
                ],
            );
        }
    }
}

// REQ-LEDGER-003: the same damage to a record and a snapshot that came since then is found without `--full`, again and again.
#[test]
fn damage_to_what_is_new_is_found_without_full() {
    for format in ["sha1", "sha256"] {
        let mut planted = Planted::new(format);
        assert_eq!(planted.verify().status, 0);
        let three = manifest(&session(3), 3, b"three\n");
        session_commit(&planted.store, &three, b"three\n");
        planted.add([of(&entry(&three)), of(&link(5, 1, 0))]);
        let [record, transcript] = lose_both(&planted, &link(5, 1, 0), &three);
        for _ in 0..2 {
            let ran = planted.verify();
            expect(
                &ran,
                ["fail", "pass", "fail"],
                &[
                    "structure: 1 problem".to_string(),
                    record.clone(),
                    "content: 1 problem".to_string(),
                    transcript.clone(),
                ],
            );
            for line in [
                "structure   fail         2 records since the last check\n",
                "history     pass         local ledger, 1 commit since the last check\n",
                "content     fail         1 transcript since the last check\n",
            ] {
                assert!(ran.out.contains(line), "{line}{}", ran.out);
            }
        }
    }
}

// REQ-LEDGER-003, FORMATS section 3.3: a new entry beside an old one for the same snapshot. The session is looked at again.
#[test]
fn a_new_entry_that_contradicts_an_old_one_is_found_without_full() {
    let mut planted = Planted::new("sha1");
    assert_eq!(planted.verify().status, 0);
    let lie = false_entry(&manifest(&session(1), 1, TRANSCRIPT));
    planted.add([of(&lie)]);
    let ran = planted.verify();
    assert_eq!(results(&ran), ["fail", "pass", "not checked", "fail"]);
    assert!(
        ran.out.contains(" 1 record since the last check\n"),
        "{}",
        ran.out
    );
    assert!(
        ran.out.contains(" 1 transcript since the last check\n"),
        "{}",
        ran.out
    );
}

// REQ-LEDGER-003, FORMATS section 6: a check of everything that fails takes the note away, also when the ledger could not be
// opened, and whatever the note said. That of a newer version stays.
#[test]
fn a_full_check_that_fails_removes_the_note() {
    let planted = Planted::new("sha1");
    assert_eq!(planted.verify().status, 0);
    let note = planted.state();
    let good = fs::read(&note).unwrap();
    let head = format!("{}/{LEDGER_REF}", planted.store);
    fs::write(&head, format!("{}\n", "ab".repeat(20))).unwrap();
    let newer = br#"{"t":"verified","v":2}"#;
    for (content, stays) in [(&good[..], false), (b"damaged", false), (newer, true)] {
        fs::write(&note, content).unwrap();
        let ran = planted.fixture.run(&["verify", "--full"]);
        assert_eq!(ran.status, 1, "{}", ran.out);
        let left = fs::read(&note).ok();
        assert_eq!(left, stays.then(|| content.to_vec()));
    }
}
