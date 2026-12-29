//! `import`, from the file to the store and back.

use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant, SystemTime};

use register_core::ids::{SessionKey, SnapshotId};
use register_core::json::Json;
use register_core::ledger::{Ledger, SessionState};
use register_core::record::{Body, Record, SessionBody, SessionEntry, SessionParts, Tombstone};
use register_core::session_tree::MAX_SNAPSHOTS;
use register_host::{Host, Limits, Locked, Mode, RealHost, SessionManifests, Store};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::disturbed::Disturbed;
use crate::drain::{CODEX, CODEX_ID, codex};
use crate::make::{self, adding};
use crate::plant::{self, file, session_format};
use crate::support::{plain_env, put_program};
use crate::{Fixture, Footprint, Ran, git, in_the_end, real, run_on, take, write};

/// The example of FORMATS section 5.1, whose directory is that of the repository.
pub const EXAMPLE: &str = concat!(
    r#"{"gitregister":"transcript","v":1,"provider":"my-agent","session":"run_42","agent":"My Agent","model":"m-1","client":"cli","version":"0.3","cwd":"/work/project"}"#,
    "\n",
    r#"{"kind":"prompt","at":"2026-09-29T17:38:18Z","text":"Pick up issue 1."}"#,
    "\n",
    r#"{"kind":"tool","at":"2026-09-29T17:38:23Z","end":"2026-09-29T17:38:24Z","tool":{"name":"Bash","args":{"command":"git commit -m x"},"result":"[main 3f78685] x","status":"success"},"shell":true,"cwd":"/work/project"}"#,
    "\n",
    r#"{"kind":"tool","at":"2026-09-29T17:38:30Z","tool":{"name":"Edit","args":{"path":"src/a.rs"},"status":"success"},"files":["/work/project/src/a.rs"]}"#,
    "\n",
    r#"{"kind":"response","at":"2026-09-29T17:39:12Z","text":"Done.","tokens":1200}"#,
    "\n",
);

pub const MORE: &str =
    "{\"kind\":\"prompt\",\"at\":\"2026-09-29T17:40:00Z\",\"text\":\"And 2.\"}\n";

/// A transcript that states no time.
pub fn timeless(prompts: usize) -> String {
    let header = EXAMPLE.lines().next().unwrap().to_string() + "\n";
    let prompt = |number| format!("{{\"kind\":\"prompt\",\"text\":\"number {number}\"}}\n");
    header + &(0..prompts).map(prompt).collect::<String>()
}

pub fn key() -> SessionKey {
    SessionKey::new("my-agent:run_42").unwrap()
}

impl Fixture {
    /// The transcript file of the tests.
    pub fn transcript(&self) -> String {
        self.dir.at("run.jsonl")
    }

    /// Writes the transcript file, which was changed at a time that every test knows.
    pub fn put(&self, content: impl AsRef<[u8]>) {
        self.put_at(content, 1_790_000_000);
    }

    pub fn put_at(&self, content: impl AsRef<[u8]>, seconds: u64) {
        fs::write(self.transcript(), content).unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        let file = File::options().write(true).open(self.transcript()).unwrap();
        file.set_modified(time).unwrap();
    }

    pub fn import(&self) -> Ran {
        self.import_with(&mut Disturbed::new(&self.code))
    }

    pub fn import_with(&self, machine: &mut Disturbed) -> Ran {
        run_on(&["import", &self.transcript()], machine)
    }

    /// Imports this content, which has to succeed, and gives what was printed.
    pub fn imported(&self, content: &str) -> String {
        self.put(content);
        let ran = self.import();
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        ran.out
    }

    /// Records that a session was purged, and removes what the store has of it.
    pub fn purge(&self, session: &SessionKey) {
        self.entomb(session, None);
    }

    /// Writes the tombstone of a session, or of one of its snapshots.
    pub fn entomb(&self, session: &SessionKey, snapshot: Option<SnapshotId>) {
        let (mut host, layout) = (real(&self.code), self.layout());
        let mut store = Store::new(&mut host, &layout, Limits::default());
        let head = store.ledger_head().unwrap();
        let tombstone = Tombstone::new(session.clone(), snapshot, make::at(0));
        let record = Record::new(Body::Tombstone(tombstone)).unwrap();
        let plan = adding(head, vec![record]);
        store.apply(&plan, Locked::Unsupported).unwrap();
    }

    /// Sets a key of the configuration.
    pub fn configure(&self, key: &str, value: &str) {
        git(&self.code, &["config", "--add", key, value]);
    }

    pub fn ledger(&self) -> Ledger {
        let (mut host, layout) = (real(&self.code), self.layout());
        let mut store = Store::new(&mut host, &layout, Limits::default());
        match store.ledger_head().unwrap() {
            Some(head) => store.read_ledger(&head).unwrap(),
            None => Ledger::new(),
        }
    }

    pub fn state(&self) -> SessionState {
        self.ledger().session(&key()).unwrap()
    }

    pub fn session(&self) -> SessionManifests {
        let (mut host, layout) = (real(&self.code), self.layout());
        let mut store = Store::new(&mut host, &layout, Limits::default());
        store.read_session(&key()).unwrap().unwrap()
    }

    /// The transcripts that the store holds, sorted.
    pub fn transcripts(&self) -> Vec<String> {
        let name = session_ref(key().id().as_str()).unwrap();
        let store = self.store();
        let paths = git(&store, &["ls-tree", "-r", "--name-only", &name]);
        let mut found: Vec<String> = paths
            .lines()
            .filter(|path| path.ends_with("/transcript"))
            .map(|path| git(&store, &["cat-file", "blob", &format!("{name}:{path}")]))
            .collect();
        found.sort();
        found
    }

    pub fn state_file(&self) -> String {
        format!("{}/state/captured/{}", self.register(), key().id().as_str())
    }

    pub fn refs(&self) -> String {
        git(self.store(), &["for-each-ref"])
    }
}

/// The first word of an output.
pub fn word(out: &str) -> &str {
    out.split("  ").next().unwrap()
}

// REQ-CAPTURE-003, REQ-CAPTURE-005, REQ-STORE-001: the life of one file in both object formats. It is captured once,
// again when it grew, and beside the old state when it was rewritten; the repository of the user is left alone.
#[test]
fn a_file_is_captured_as_it_changes() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        let before = Footprint::of(&fixture.code);
        let out = fixture.imported(EXAMPLE);
        let first = fixture.state().current().to_vec();
        let [one] = first.as_slice() else {
            panic!("{first:?}");
        };
        let short = |id: &SnapshotId| id.as_str()[..12].to_string();
        let bytes = EXAMPLE.len();
        assert_eq!(
            out,
            format!(
                "captured  my-agent:run_42  snapshot {}\n  {bytes} bytes, nothing redacted, mixed scope\n",
                short(one)
            )
        );
        assert_eq!(fixture.transcripts(), [EXAMPLE]);
        let status = fixture.run(&["status"]).out;
        assert!(status.contains("1 session, 0 without a transcript here"));

        let refs = fixture.refs();
        let state = fs::read(fixture.state_file()).unwrap();
        assert_eq!(
            fixture.imported(EXAMPLE),
            out.replacen("captured", "unchanged", 1)
        );
        assert_eq!(fixture.refs(), refs);
        assert_eq!(fs::read(fixture.state_file()).unwrap(), state);

        let grown = [EXAMPLE, MORE].concat();
        let out = fixture.imported(&grown);
        let second = fixture.state().current().to_vec();
        assert_eq!(second.len(), 1);
        assert_eq!(word(&out), "captured");
        let replaces = format!(", mixed scope, replaces {}\n", short(one));
        assert!(out.ends_with(&replaces), "{out}");
        assert_eq!(fixture.transcripts(), [grown.as_str()]);

        // Back to the beginning: nothing is lost and nothing written.
        let refs = fixture.refs();
        let out = fixture.imported(EXAMPLE);
        assert_eq!(word(&out), "unchanged");
        assert!(out.contains("The file is a beginning of this snapshot"));
        assert_eq!(fixture.refs(), refs);

        let rewritten = EXAMPLE.replace("Pick up", "Leave");
        let out = fixture.imported(&rewritten);
        assert_eq!(word(&out), "captured");
        assert!(!out.contains("replaces"));
        assert!(out.contains("The session has 2 current snapshots"), "{out}");
        let mut both = [grown.as_str(), &rewritten];
        both.sort();
        assert_eq!(fixture.transcripts(), both);
        assert!(fixture.state().diverged());
        assert_eq!(Footprint::of(&fixture.code), before);
    }
}

// REQ-CAPTURE-005, FORMATS section 4: a session that is full takes no other capture, and says so. One that replaces an
// old capture still has room.
#[test]
fn a_capture_beside_511_others_is_not_stored() {
    let fixture = Fixture::with_store("sha1");
    let texts: Vec<_> = (0..MAX_SNAPSHOTS)
        .map(|number| make::redacted(&format!("state {number}\n")))
        .collect();
    // All but one, and then one that `import` can go on from.
    let snapshots: Vec<_> = texts[1..]
        .iter()
        .map(|text| make::snapshot(&key(), 1, text))
        .collect();
    let entries = snapshots.iter().map(|one| make::entry(&one.manifest));
    let mut plan = adding(None, entries.collect());
    plan.replace_session(&key(), None, snapshots).unwrap();
    let (mut host, layout) = (real(&fixture.code), fixture.layout());
    let mut store = Store::new(&mut host, &layout, Limits::default());
    store.apply(&plan, Locked::Unsupported).unwrap();
    assert_eq!(word(&fixture.imported(EXAMPLE)), "captured");
    assert_eq!(fixture.state().current().len(), 511);

    let before = fixture.everything();
    fixture.put(EXAMPLE.replace("Pick up", "Leave"));
    let ran = fixture.import();
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    let says = "my-agent:run_42 has 511 captures that stand beside each other";
    assert!(ran.err.contains(says), "{}", ran.err);
    assert!(ran.err.contains("this one is not stored"), "{}", ran.err);
    assert!(ran.err.contains("new session") && ran.err.contains("gitregister scrub --dry-run"));
    assert!(!ran.err.contains("a later version"));
    assert_eq!(fixture.everything(), before);

    let out = fixture.imported(&[EXAMPLE, MORE].concat());
    assert_eq!(word(&out), "captured");
    assert_eq!(fixture.session().snapshots().len(), 511);
}

// REQ-CAPTURE-010, REQ-CAPTURE-003: a file that names its parent is stored with it, in the manifest and in the ledger,
// and the ledger then finds the root.
#[test]
fn a_file_with_a_parent_is_stored_with_it() {
    let fixture = Fixture::with_store("sha1");
    let header = r#""session":"run_42""#;
    let child = EXAMPLE.replace(header, r#""session":"run_42","parent":"run_41""#);
    assert_eq!(word(&fixture.imported(&child)), "captured");
    let parent = SessionKey::new("my-agent:run_41").unwrap();
    let state = fixture.state();
    let [id] = state.current() else {
        panic!("{state:?}");
    };
    let [entry] = state.entries(id) else {
        panic!("{state:?}");
    };
    assert_eq!(entry.body().parent(), Some(&parent));
    let session = fixture.session();
    let manifest = session.manifest(id).unwrap();
    assert_eq!(manifest.body().parent(), Some(&parent));
    assert_eq!(manifest.entry(), entry);
    assert_eq!(word(&fixture.imported(&child)), "unchanged");

    // The parent has no entry yet.
    assert_eq!(fixture.ledger().root(&key()), &key());
    fixture.imported(&EXAMPLE.replace(header, r#""session":"run_41""#));
    let ledger = fixture.ledger();
    assert_eq!(ledger.root(&key()), &parent);
    assert_eq!(ledger.family(&parent), [&parent, &key()]);

    // A file that names itself is not taken.
    let own = EXAMPLE.replace(header, r#""session":"run_42","parent":"run_42""#);
    fixture.put_at(own, 1_790_000_009);
    let refs = fixture.refs();
    let ran = fixture.import();
    assert_eq!(ran.status, 2);
    assert!(ran.err.contains("`parent`"), "{}", ran.err);
    assert_eq!(fixture.refs(), refs);
}

// REQ-CAPTURE-001, REQ-CAPTURE-010: session files of Claude Code are known by what is in them, and the file of a
// sub-agent is a session of its own that names the one that started it. The files are those of the adapter's tests.
#[test]
fn session_files_of_claude_code_are_captured() {
    let main = include_str!("../../../adapters/tests/fixtures/claude-code/2.1.356/main.jsonl");
    let sub = include_str!("../../../adapters/tests/fixtures/claude-code/2.1.356/sub-agent.jsonl");
    let fixture = Fixture::with_store("sha1");
    let session = SessionKey::new("claude-code:5b1e6f0a-1c2d-4e3f-8a9b-0c1d2e3f4a5b").unwrap();
    let agent = SessionKey::new(&format!("{}.a1b2c3d4e5f60718", session.as_str())).unwrap();
    for (content, key, parent, counts) in [
        (main, &session, None, (2, 2, 7)),
        (sub, &agent, Some(&session), (1, 1, 1)),
    ] {
        let out = fixture.imported(content);
        assert!(
            out.starts_with(&format!("captured  {}  ", key.as_str())),
            "{out}"
        );
        let state = fixture.ledger().session(key).unwrap();
        let [id] = state.current() else {
            panic!("{state:?}");
        };
        let [entry] = state.entries(id) else {
            panic!("{state:?}");
        };
        let body = entry.body();
        assert_eq!(body.parent(), parent);
        assert_eq!(body.transcript().format(), "claude-code-jsonl");
        assert_eq!(body.provider().kind(), "claude-code");
        let stats = body.stats();
        assert_eq!((stats.prompts(), stats.responses(), stats.tools()), counts);
        assert_eq!(word(&fixture.imported(content)), "unchanged");
    }
    assert_eq!(fixture.ledger().family(&session), [&session, &agent]);
}

// REQ-CAPTURE-002, REQ-CAPTURE-010: rollout files of Codex are known by what is in them, and the thread of a sub-agent is
// a session of its own that names the one that started it. The files are those of the adapter's tests.
#[test]
fn rollout_files_of_codex_are_captured() {
    let main = include_str!("../../../adapters/tests/fixtures/codex/0.179/main.jsonl");
    let sub = include_str!("../../../adapters/tests/fixtures/codex/0.179/sub-agent.jsonl");
    let fixture = Fixture::with_store("sha1");
    let session = SessionKey::new("codex:01a1a06c-1400-7c2b-9d3e-4f5a6b7c8d9e").unwrap();
    let agent = SessionKey::new("codex:01a1a0a3-0280-7d11-8a22-1b2c3d4e5f60").unwrap();
    for (content, key, parent, counts) in [
        (main, &session, None, (2, 2, 7)),
        (sub, &agent, Some(&session), (0, 1, 1)),
    ] {
        let out = fixture.imported(content);
        assert!(
            out.starts_with(&format!("captured  {}  ", key.as_str())),
            "{out}"
        );
        let state = fixture.ledger().session(key).unwrap();
        let [id] = state.current() else {
            panic!("{state:?}");
        };
        let [entry] = state.entries(id) else {
            panic!("{state:?}");
        };
        let body = entry.body();
        assert_eq!(body.parent(), parent);
        assert_eq!(body.transcript().format(), "codex-jsonl");
        assert_eq!(body.provider().kind(), "codex");
        let stats = body.stats();
        assert_eq!((stats.prompts(), stats.responses(), stats.tools()), counts);
        assert_eq!(word(&fixture.imported(content)), "unchanged");
    }
    assert_eq!(fixture.ledger().family(&session), [&session, &agent]);
}

// REQ-CAPTURE-003, REQ-CAPTURE-005: the same facts as one JSON document.
#[test]
fn json_has_the_same_facts() {
    let fixture = Fixture::with_store("sha1");
    fixture.configure("register.redact.literal", "issue");
    let run = |content: &str| {
        fixture.put(content);
        let ran = fixture.run(&["import", "--json", &fixture.transcript()]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        ran.json()
    };
    let json = run(EXAMPLE);
    let text = |name: &str, json: &Json| json.get(name).unwrap().as_str().unwrap().to_string();
    let number = |json: &Json| json.as_u64().unwrap();
    let id = fixture.state().current()[0].clone();
    assert_eq!(text("result", &json), "captured");
    assert_eq!(text("session", &json), "my-agent:run_42");
    assert_eq!(text("snapshot", &json), id.as_str());
    // No worktree of the repository is /work/project.
    assert_eq!(text("scope", &json), "mixed");
    let stored = EXAMPLE.len() as u64 + 13;
    assert_eq!(number(json.get("bytes").unwrap()), stored);
    let redactions = json.get("redactions").unwrap();
    assert_eq!(number(redactions.get("total").unwrap()), 1);
    let by_kind = redactions.get("byKind").unwrap();
    assert_eq!(number(by_kind.get("literal").unwrap()), 1);
    assert_eq!(number(json.get("currentSnapshots").unwrap()), 1);
    assert_eq!(json.get("replaces"), Some(&Json::Array(vec![])));
    assert_eq!(json.get("mayBeIncomplete"), Some(&Json::Bool(false)));

    let again = run(EXAMPLE);
    assert_eq!(text("result", &again), "unchanged");
    assert_eq!(text("snapshot", &again), id.as_str());
    assert_eq!(
        again.get("redactions").unwrap().get("total"),
        redactions.get("total")
    );
    let grown = run(&[EXAMPLE, MORE].concat());
    let replaces = Json::Array(vec![Json::String(id.as_str().to_string())]);
    assert_eq!(grown.get("replaces"), Some(&replaces));

    fixture.put("x");
    let ran = fixture.run(&["import", "--json", &fixture.transcript()]);
    assert_eq!(ran.status, 2);
    assert!(text("error", &ran.json()).contains("line 1 must be the header"));
}

// REQ-CAPTURE-005: the commit of the session ref is the one that the format fixes, by any tool that reads it.
#[test]
fn the_session_commit_is_the_one_of_the_format() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        fixture.imported(EXAMPLE);
        let store = fixture.store();
        let name = session_ref(key().id().as_str()).unwrap();
        let tree = git(&store, &["rev-parse", &format!("{name}^{{tree}}")]);
        let session = fixture.session();
        let id = session.snapshots()[0].clone();
        let manifest = session.manifest(&id).unwrap().clone();
        let body = manifest.body();
        assert_eq!(body.ended().seconds(), 1_790_703_552);
        assert_eq!(manifest.title(), Some("Pick up issue 1."));
        let expected = format!(
            "tree {tree}author gitregister <gitregister@localhost> 1790703552 +0000\ncommitter gitregister <gitregister@localhost> 1790703552 +0000\n\nsession {}\n",
            key().id().as_str()
        );
        let id = plant::object(&store, "commit", expected.as_bytes());
        assert_eq!(git(&store, &["rev-parse", &name]).trim_end(), id);
    }
}

// REQ-CAPTURE-005, REQ-NFR-004: what the common cases read. Every file is read once. An unchanged one takes no lock and
// writes nothing; no stored transcript is read for it or for one that grew.
#[test]
fn the_common_cases_read_little() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let blob = |line: &String| line.contains("cat-file");
    for (content, writes) in [
        (EXAMPLE.to_string(), false),
        (EXAMPLE.to_string() + MORE, true),
    ] {
        fixture.put(&content);
        let mut machine = Disturbed::new(&fixture.code);
        assert_eq!(fixture.import_with(&mut machine).status, 0);
        let read = machine
            .read
            .iter()
            .filter(|(path, _)| *path == fixture.transcript());
        assert_eq!(
            read.map(|(_, bytes)| *bytes).collect::<Vec<_>>(),
            [content.len()]
        );
        let imports = machine
            .git
            .iter()
            .filter(|line| line.contains("fast-import"));
        assert_eq!(imports.count(), usize::from(writes));
        assert_eq!(machine.locked, usize::from(writes));
        assert!(
            machine.git.iter().filter(|line| blob(line)).count() < 12,
            "{:#?}",
            machine.git
        );
    }
    // Every command on the repository of the user, which are those that read.
    let mut machine = Disturbed::new(&fixture.code);
    fixture.import_with(&mut machine);
    let on_code = machine.git.iter().filter(|line| line.starts_with("Code"));
    let on_code: Vec<&String> = on_code.collect();
    assert_eq!(on_code.len(), 1);
    assert!(on_code[0].starts_with("Code: git config --get-regexp -z "));
}

// REQ-CAPTURE-005, REQ-REDACT-003: with other rules the same file gives another snapshot, which replaces the old one
// as long as the state file knows that it is the same file.
#[test]
fn other_rules_of_redaction_capture_again() {
    // When something was redacted already, no state file says that the source is the same.
    let token = concat!("ghp", "_0123456789abcdefghijklmnopqrstuvwxyz");
    let secret = EXAMPLE.replace("Done.", token);
    for (content, has_state, is_replaced) in [
        (EXAMPLE, true, true),
        (EXAMPLE, false, false),
        (&secret, true, false),
    ] {
        let fixture = Fixture::with_store("sha1");
        fixture.imported(content);
        fixture.configure("register.redact.literal", "issue");
        if !has_state {
            fs::remove_file(fixture.state_file()).unwrap();
        }
        let out = fixture.imported(content);
        assert_eq!(word(&out), "captured");
        assert!(out.contains("1 literal"), "{out}");
        assert_eq!(out.contains("replaces"), is_replaced);
        assert_eq!(fixture.state().diverged(), !is_replaced);
        assert_eq!(fixture.transcripts().len(), 1 + usize::from(!is_replaced));
        assert!(
            fixture
                .transcripts()
                .iter()
                .any(|one| one.contains("[REDACTED:literal]"))
        );
        assert_eq!(word(&fixture.imported(content)), "unchanged");
    }
}

/// What an import by a clock that shows `now` nanoseconds printed, and how often it read the transcript.
fn import_at(fixture: &Fixture, now: u64) -> (String, usize) {
    let mut machine = Disturbed::new(&fixture.code);
    machine.now = now;
    let ran = fixture.import_with(&mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    (ran.out, machine.reads_of(&fixture.transcript()))
}

const PUT_AT: u64 = 1_790_000_000 * 1_000_000_000;
const TWO_SECONDS: u64 = 2_000_000_000;

// REQ-CAPTURE-005, ARCHITECTURE section 5.3: a file that was captured within two seconds of its time can have been
// changed since without another time. It is read again, and what is new is captured.
#[test]
fn a_change_that_the_time_of_the_file_hides_is_found() {
    let changed = EXAMPLE.replace("Pick up", "Pick it");
    assert_eq!(changed.len(), EXAMPLE.len());
    let has_time = |fixture: &Fixture| {
        let state = fs::read_to_string(fixture.state_file()).unwrap();
        state.contains(&format!("\"modified\":\"{PUT_AT}\""))
    };
    for age in [0, TWO_SECONDS - 1] {
        let fixture = Fixture::with_store("sha1");
        fixture.put(EXAMPLE);
        assert_eq!(word(&import_at(&fixture, PUT_AT + age).0), "captured");
        assert!(!has_time(&fixture));
        fixture.put(&changed);
        let (out, reads) = import_at(&fixture, PUT_AT + age);
        assert_eq!((word(&out), reads), ("captured", 1));
        assert_eq!(fixture.transcripts().len(), 2);

        // Once the time is old enough one more look at the content makes it count.
        for had_time in [false, true] {
            assert_eq!(has_time(&fixture), had_time);
            let again = import_at(&fixture, PUT_AT + TWO_SECONDS);
            assert_eq!((word(&again.0), again.1), ("unchanged", 1));
        }
        // With another time it is read, whatever its size.
        fixture.put_at(EXAMPLE, 1_790_000_001);
        let (out, reads) = import_at(&fixture, PUT_AT + 9 * TWO_SECONDS);
        assert_eq!((word(&out), reads), ("unchanged", 1));
    }
}

// REQ-CAPTURE-005, FORMATS section 6: a symbolic link can lead to another file tomorrow, so the note about the file has
// no time by which the next import would take it for the same.
#[test]
fn a_file_behind_a_symbolic_link_is_always_compared() {
    let fixture = Fixture::with_store("sha1");
    let target = fixture.dir.at("target.jsonl");
    fs::write(&target, EXAMPLE).unwrap();
    std::os::unix::fs::symlink(&target, fixture.transcript()).unwrap();
    for (content, expected) in [
        (EXAMPLE.to_string(), "captured"),
        (EXAMPLE.to_string(), "unchanged"),
        (EXAMPLE.replace("Pick up", "Pick it"), "captured"),
    ] {
        fs::write(&target, content).unwrap();
        // Long after the link was made.
        let (out, reads) = import_at(&fixture, 4_000_000_000_000_000_000);
        assert_eq!((word(&out), reads), (expected, 1));
        let state = fs::read_to_string(fixture.state_file()).unwrap();
        assert!(!state.contains("modified"), "{state}");
    }

    // A file that is known by its time, and then a link in its place to another with that time and that size.
    let fixture = Fixture::with_store("sha1");
    fixture.put(EXAMPLE);
    let later = PUT_AT + TWO_SECONDS;
    assert_eq!(word(&import_at(&fixture, later).0), "captured");
    let state = fs::read_to_string(fixture.state_file()).unwrap();
    assert!(state.contains("modified"), "{state}");
    fs::remove_file(fixture.transcript()).unwrap();
    let target = fixture.dir.at("target.jsonl");
    std::os::unix::fs::symlink(&target, fixture.transcript()).unwrap();
    fixture.put(EXAMPLE.replace("Pick up", "Pick it"));
    assert_eq!(word(&import_at(&fixture, later).0), "captured");
}

// REQ-CAPTURE-005: the first line of the file names the session, and the note about its last capture is found by that, so
// no directory is searched, however many sessions there are. An unchanged file is then not redacted and not compared: no
// content of the store is asked for beyond whether it is there.
#[test]
fn an_unchanged_file_is_known_by_its_session() {
    let fixture = Fixture::with_store("sha1");
    let captured = format!("{}/state/captured", fixture.register());
    fixture.put(EXAMPLE);
    let run = |arguments: &[&str]| {
        let mut machine = Disturbed::new(&fixture.code);
        let ran = run_on(&[&["import"], arguments].concat(), &mut machine);
        let read = machine.read.iter().map(|(path, _)| path.clone());
        (word(&ran.out).to_string(), ran.status, read.collect())
    };
    let path = fixture.transcript();
    let known = (
        "unchanged".to_string(),
        0,
        vec![path.clone(), fixture.state_file()],
    );
    assert_eq!(run(&[&path]).0, "captured");
    assert_eq!(run(&[&path]), known);
    let options = ["--provider", "my-agent", "--format", "generic-jsonl", &path];
    assert_eq!(run(&options), known);
    // What contradicts the snapshot is refused in the words for it.
    for wrong in [["--provider", "other"], ["--format", "codex-jsonl"]] {
        let (out, status, _) = run(&[&wrong[..], &[&path]].concat());
        assert_eq!((out.as_str(), status), ("", 2), "{wrong:?}");
    }
    // With names to exclude it asks for one more file, which says the directories of the session.
    git(&fixture.code, &["config", "register.exclude", "private"]);
    let mut asked = known.clone();
    let of_events = fixture.state_file().replace("/captured/", "/sessions/");
    asked.2.insert(1, of_events);
    assert_eq!(run(&[&path]), asked);
    git(&fixture.code, &["config", "--unset", "register.exclude"]);

    let state = fs::read_to_string(fixture.state_file()).unwrap();
    for number in 0..1_500 {
        let other = format!("{captured}/{number:064x}");
        fs::write(other, state.replace("run.jsonl", "ran.jsonl")).unwrap();
    }
    assert_eq!(run(&[&path]), known);
}

// REQ-CAPTURE-005: a transcript without times ends when its file was changed, also when the file is found through a
// symbolic link. When the link was made says nothing.
#[test]
fn a_transcript_behind_a_link_ends_with_its_file() {
    let fixture = Fixture::with_store("sha1");
    fixture.put_at(timeless(1), 1_780_000_001);
    let link = fixture.dir.at("link.jsonl");
    std::os::unix::fs::symlink(fixture.transcript(), &link).unwrap();
    assert_eq!(fixture.run(&["import", &link]).status, 0);
    let session = fixture.session();
    let manifest = session.manifest(session.snapshots()[0]).unwrap();
    assert_eq!(manifest.body().ended().seconds(), 1_780_000_001);
}

// REQ-CAPTURE-005: two names of one directory are one directory. The transcript has the name by which the agent was
// started, and the worktrees have the one that Git gives them.
#[test]
fn the_scope_does_not_depend_on_the_name_of_a_directory() {
    let fixture = Fixture::with_store("sha1");
    let link = fixture.dir.at("link");
    std::os::unix::fs::symlink(&fixture.code, &link).unwrap();
    let outside = fixture.dir.at("outside");
    fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, format!("{}/out", fixture.code)).unwrap();
    let main = &fixture.code;
    for (directory, expected, at) in [
        (link.clone(), "repo"),
        (format!("{link}/sub"), "repo"),
        (format!("{link}/sub/../sub"), "repo"),
        // Below the worktree by its name, and somewhere else in truth.
        (format!("{main}/out"), "mixed"),
        (outside.clone(), "mixed"),
        // What is not there any more was where the nearest directory above it is.
        (format!("{main}/gone"), "repo"),
        (format!("{link}/gone/deep"), "repo"),
        (format!("{link}/out/gone"), "mixed"),
        // `gone` can have been a link, so nobody knows what was above it.
        (format!("{main}/gone/../sub"), "mixed"),
        ("sub".to_string(), "mixed"),
    ]
    .into_iter()
    .zip(1..)
    .map(|((directory, expected), at)| (directory, expected, at))
    {
        // At another time each, or two of one length would be taken for the same. And a session of its own for each, because one
        // that is stored keeps the scope that it has.
        let time = 1_790_000_000 + at;
        let content = EXAMPLE.replace("run_42", &format!("run_{at}"));
        fixture.put_at(content.replace("/work/project", &directory), time);
        let ran = fixture.run(&["import", "--json", &fixture.transcript()]);
        let json = ran.json();
        let scope = json.get("scope").and_then(Json::as_str);
        assert_eq!(scope, Some(expected), "{directory}");
    }

    // A worktree that is known by a name with a link in it.
    let side = fixture.dir.at("side");
    git(main, &["worktree", "add", "-q", &side, "side"]);
    let other = fixture.dir.at("other");
    std::os::unix::fs::symlink(&side, &other).unwrap();
    let gitdir = format!("{main}/.git/worktrees/side/gitdir");
    fs::write(gitdir, format!("{other}/.git\n")).unwrap();
    // The last two when it is gone, and with it what the link leads to.
    let is_gone = [false, false, true, true];
    for (directory, is_gone) in [&side, &other, &side, &other].into_iter().zip(is_gone) {
        if is_gone && fs::exists(&side).unwrap() {
            fs::remove_dir_all(&side).unwrap();
        }
        let time = 1_790_000_100 + u64::from(is_gone);
        let content = EXAMPLE.replace("run_42", "run_side");
        fixture.put_at(content.replace("/work/project", directory), time);
        let ran = fixture.run(&["import", "--json", &fixture.transcript()]);
        let json = ran.json();
        let scope = json.get("scope").and_then(Json::as_str);
        assert_eq!(scope, Some("repo"), "{directory}");
    }
}

// REQ-CAPTURE-005, ARCHITECTURE section 5.3: a session that ran here and changed a file elsewhere worked in both places.
// Where a file is does not depend on its name in the transcript.
#[test]
fn a_file_that_was_changed_elsewhere_makes_a_session_mixed() {
    let fixture = Fixture::with_store("sha1");
    let main = &fixture.code;
    let outside = fixture.dir.at("outside");
    write(&format!("{outside}/x"), b"x");
    write(&format!("{main}/sub/x"), b"x");
    let link = |target: &str, name: &str| {
        std::os::unix::fs::symlink(target, name).unwrap();
        name.to_string()
    };
    let name = link(main, &fixture.dir.at("link"));
    let out = link(&outside, &format!("{main}/out"));
    let file = link(&format!("{outside}/x"), &format!("{main}/one"));
    let lost = link(&format!("{outside}/lost"), &format!("{main}/lost"));
    let kept = link("sub/lost", &format!("{main}/kept"));
    let back = link(main, &format!("{outside}/back"));
    for (at, (files, expected)) in [
        (vec![], "repo"),
        (vec![format!("{main}/sub/x")], "repo"),
        (vec![format!("{outside}/x")], "mixed"),
        (
            vec![format!("{main}/sub/x"), format!("{outside}/x")],
            "mixed",
        ),
        (vec![format!("{main}2/x")], "mixed"),
        // Outside by a name inside, and the other way round.
        (vec![format!("{out}/x")], "mixed"),
        (vec![file], "mixed"),
        (vec![format!("{name}/sub/x")], "repo"),
        (vec![format!("{back}/sub/x")], "repo"),
        (vec![format!("{name}/out/x")], "mixed"),
        // Files that are gone.
        (vec![format!("{name}/gone/x")], "repo"),
        (vec![format!("{out}/gone/x")], "mixed"),
        (vec![lost], "mixed"),
        (vec![kept], "repo"),
        // From the directory of the session.
        (vec!["sub/x".to_string()], "repo"),
        (vec!["out/x".to_string()], "mixed"),
        (vec!["../outside/x".to_string()], "mixed"),
        (vec!["sub/../sub/x".to_string()], "repo"),
        (vec!["gone/../sub/x".to_string()], "mixed"),
    ]
    .into_iter()
    .enumerate()
    {
        // A session of its own for each, because one that is stored keeps the scope that it has.
        let content = EXAMPLE
            .replace("run_42", &format!("run_{at}"))
            .replace("[\"/work/project/src/a.rs\"]", &format!("{files:?}"))
            .replace("/work/project", main);
        fixture.put_at(content, 1_790_000_000 + at as u64);
        let ran = fixture.run(&["import", "--json", &fixture.transcript()]);
        let json = ran.json();
        let scope = json.get("scope").and_then(Json::as_str);
        assert_eq!(scope, Some(expected), "{files:?}");
    }
}

// REQ-CAPTURE-005, REQ-NFR-008: what a session changed past the limits of the reader is not looked at, so nobody knows that
// it stayed inside.
#[test]
fn a_session_with_more_changes_than_are_read_is_mixed() {
    let fixture = Fixture::with_store("sha1");
    let main = &fixture.code;
    let scope = |content: String| {
        fixture.put(content);
        let ran = fixture.run(&["import", "--json", &fixture.transcript()]);
        let json = ran.json();
        let scope = json.get("scope").and_then(Json::as_str);
        scope.map(str::to_string)
    };
    let of = |number: usize| {
        let files = vec!["a"; number];
        let changed = format!("{{\"kind\":\"tool\",\"files\":{files:?}}}\n");
        EXAMPLE.replace("/work/project", main) + &changed
    };
    // The example has a change of its own.
    assert_eq!(scope(of(99_999)).as_deref(), Some("repo"));
    assert_eq!(scope(of(100_000)).as_deref(), Some("mixed"));

    // Claude Code writes the result of a call in another line, which is looked for only for so many calls.
    let line = |kind: &str, id: usize, content: String| {
        format!(
            "{{\"type\":\"{kind}\",\"uuid\":\"{kind}{id}\",\"sessionId\":\"5b1e6f0a-1c2d-4e3f-8a9b-0c1d2e3f4a5b\",\"cwd\":\"{main}\",\"version\":\"2.1.356\",\"timestamp\":\"2026-09-29T17:38:10Z\",\"message\":{{\"role\":\"{kind}\",\"id\":\"m{id}\",\"content\":{content}}}}}\n"
        )
    };
    let calls = |number: usize| {
        let call = |id: usize| {
            let item = format!(
                "[{{\"type\":\"tool_use\",\"id\":\"{id}\",\"name\":\"Read\",\"input\":{{}}}}]"
            );
            line("assistant", id, item)
        };
        line("user", 0, "\"x\"".to_string()) + &(0..number).map(call).collect::<String>()
    };
    assert_eq!(scope(calls(100_000)).as_deref(), Some("repo"));
    assert_eq!(scope(calls(100_001)).as_deref(), Some("mixed"));
}

// REQ-CAPTURE-005: a transcript without times ends when its file was changed, whatever the clock says.
#[test]
fn a_transcript_without_times_ends_with_its_file() {
    let fixture = Fixture::with_store("sha1");
    fixture.put_at(timeless(1), 1_780_000_001);
    assert_eq!(fixture.import().status, 0);
    let session = fixture.session();
    let body = session
        .manifest(session.snapshots()[0])
        .unwrap()
        .body()
        .clone();
    assert_eq!(
        (body.started(), body.ended().seconds()),
        (None, 1_780_000_001)
    );
    // Only the time of the file changed.
    fixture.put_at(timeless(1), 1_780_000_009);
    assert_eq!(word(&fixture.import().out), "unchanged");
    fs::remove_file(fixture.state_file()).unwrap();
    assert_eq!(word(&fixture.import().out), "unchanged");
}

// REQ-CAPTURE-005: a session that was purged stays away, and one snapshot that was scrubbed too.
#[test]
fn what_was_purged_or_scrubbed_does_not_come_back() {
    let purge = |fixture: &Fixture, snapshot: Option<SnapshotId>| {
        let (mut host, layout) = (real(&fixture.code), fixture.layout());
        let mut store = Store::new(&mut host, &layout, Limits::default());
        let head = store.ledger_head().unwrap();
        let old = store
            .read_session(&key())
            .unwrap()
            .unwrap()
            .commit()
            .clone();
        let tombstone = Tombstone::new(key(), snapshot, make::at(0));
        let record = Record::new(Body::Tombstone(tombstone)).unwrap();
        let mut plan = adding(head, vec![record]);
        plan.delete_session(&key(), old).unwrap();
        store.apply(&plan, Locked::Unsupported).unwrap();
    };
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    purge(&fixture, None);
    let refs = fixture.refs();
    for content in [EXAMPLE.to_string(), EXAMPLE.to_string() + MORE] {
        let out = fixture.imported(&content);
        assert_eq!(out, "purged: not captured  my-agent:run_42\n");
    }
    assert_eq!(fixture.refs(), refs);

    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let id = fixture.state().current()[0].clone();
    purge(&fixture, Some(id));
    let refs = fixture.refs();
    let out = fixture.imported(EXAMPLE);
    assert_eq!(word(&out), "already recorded");
    assert!(out.contains("replaced or scrubbed"));
    assert_eq!(fixture.refs(), refs);
    assert_eq!(
        word(&fixture.imported(&(EXAMPLE.to_string() + MORE))),
        "captured"
    );
}

// REQ-STORE-001, ARCHITECTURE section 4.1: the first `import` creates the store, as `init` would. One that records nothing
// creates nothing.
#[test]
fn the_first_import_creates_the_store() {
    let fixture = Fixture::new("sha256");
    fixture.put("not json");
    assert_eq!(fixture.import().status, 2);
    fixture.configure("register.exclude", "src");
    fixture.put(EXAMPLE.replace("/work/project", &fixture.code));
    assert_eq!(word(&fixture.import().out), "excluded: not captured");
    git(&fixture.code, &["config", "--unset", "register.exclude"]);
    for command in ["status", "doctor"] {
        assert_eq!(fixture.run(&[command]).status, 0);
    }
    assert!(!fs::exists(fixture.register()).unwrap());

    assert_eq!(word(&fixture.import().out), "captured");
    assert_eq!(fixture.transcripts().len(), 1);
    let ran = fixture.run(&["init"]);
    assert!(
        ran.out
            .starts_with("This repository has a register already.")
    );
    let ran = fixture.run(&["doctor", "--json"]);
    assert_eq!(ran.status, 0, "{}", ran.out);
}

// REQ-STORE-001, REQ-STORE-007: several first imports at once make one store, and each session is in it.
#[test]
fn several_first_imports_make_one_store() {
    let fixture = Fixture::new("sha1");
    let files: Vec<String> = (0..4)
        .map(|number| {
            let file = fixture.dir.at(&format!("{number}.jsonl"));
            write(
                &file,
                EXAMPLE
                    .replace("run_42", &format!("run_{number}"))
                    .as_bytes(),
            );
            file
        })
        .collect();
    std::thread::scope(|scope| {
        for file in &files {
            scope.spawn(|| {
                let import = || fixture.run(&["import", file]);
                let ran = in_the_end(Instant::now(), import(), import);
                assert_eq!((ran.status, ran.err.as_str()), (0, ""));
            });
        }
    });
    let json = fixture.run(&["status", "--json"]).json();
    let sessions = json
        .get("recorded")
        .and_then(|recorded| recorded.get("sessions"));
    assert_eq!(sessions.and_then(Json::as_u64), Some(4));
}

/// A machine whose `PATH` has Git alone, so without `zstd`, or with a program in its place.
pub fn without_zstd(fixture: &Fixture, instead: Option<&str>) -> Disturbed {
    let bin = fixture.dir.at("bin");
    fs::create_dir_all(&bin).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let mut gits = std::env::split_paths(&path).map(|dir| dir.join("git"));
    let git = gits.find(|git| git.is_file()).unwrap();
    // A link would not do: Git looks for its other programs beside itself.
    put_program(
        format!("{bin}/git"),
        format!("#!/bin/sh\nexec '{}' \"$@\"\n", git.display()),
        0o755,
    );
    if let Some(body) = instead {
        put_program(format!("{bin}/zstd"), body, 0o755);
    }
    let mut env = plain_env(&crate::home_of(&fixture.code));
    env.push(("PATH".into(), bin.into()));
    let mode = Mode::Foreground;
    Disturbed::on(RealHost::new(
        (&fixture.code).into(),
        env,
        "/bin/sh".into(),
        mode,
    ))
}

/// What `zstd` makes of a text.
pub fn packed(fixture: &Fixture, content: &str) -> Vec<u8> {
    let file = fixture.dir.at("to-pack");
    fs::write(&file, content).unwrap();
    let output = real("/").run("zstd", &["-qc", &file], b"").unwrap();
    assert_eq!(output.status, 0);
    output.stdout
}

// REQ-CAPTURE-007, REQ-CAPTURE-003 (DECISIONS D36): a file that Codex has compressed is imported as the plain one would be, whatever
// its name is. The next import knows it again by its size on the disk.
#[test]
fn a_compressed_file_is_unpacked() {
    for (format, content, session) in [("sha1", CODEX, codex(CODEX_ID)), ("sha256", EXAMPLE, key())]
    {
        let plain = Fixture::with_store(format);
        plain.imported(content);
        let fixture = Fixture::with_store(format);
        let bytes = packed(&fixture, content);
        assert!(bytes.len() < content.len());
        fixture.put(&bytes);
        let ran = fixture.import();
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert_eq!(word(&ran.out), "captured");
        let captured = |fixture: &Fixture| {
            let name = session_ref(session.id().as_str()).unwrap();
            git(fixture.store(), &["ls-tree", "-r", &name])
        };
        let transcripts = |tree: String| {
            let lines = tree.lines().filter(|line| line.contains("transcript"));
            lines.map(str::to_string).collect::<Vec<_>>()
        };
        let found = transcripts(captured(&fixture));
        assert!(!found.is_empty());
        assert_eq!(found, transcripts(captured(&plain)));

        let after = fixture.everything();
        assert_eq!(word(&fixture.import().out), "unchanged");
        assert_eq!(fixture.everything(), after);
        // The plain file is the same session with the same content.
        fixture.put(content);
        assert_eq!(word(&fixture.import().out), "unchanged");
    }
}

// REQ-CAPTURE-007, REQ-STORE-005, REQ-INST-005: each reason why it is not, in words that say what to do, and no change.
#[test]
fn a_compressed_file_that_cannot_be_unpacked_is_refused() {
    let fixture = Fixture::with_store("sha1");
    let path = fixture.transcript();
    let bytes = packed(&fixture, EXAMPLE);
    let refused = |content: &[u8], arguments: &[&str], machine: &mut Disturbed, expected: &str| {
        fixture.put(content);
        let before = fixture.everything();
        let ran = run_on(&[&["import", &path], arguments].concat(), machine);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{expected}");
        assert_eq!(ran.err, format!("gitregister: {expected}\n"));
        assert_eq!(fixture.everything(), before);
    };
    // As Codex leaves its older files (REQ-CAPTURE-002).
    let of_the_adapter = "the file cannot be imported: the file is compressed with zstd, as Codex does with its older files; unpack a copy with `zstd -dc <file> > <another place>.jsonl` and take that.";
    for arguments in [&[][..], &["--format", "codex-jsonl"]] {
        for content in [&bytes[..], b"\x28\xb5\x2f\xfd\x04\x00"] {
            let machine = &mut without_zstd(&fixture, None);
            refused(content, arguments, machine, of_the_adapter);
        }
    }
    let damaged = format!(
        "{path:?} is compressed, and 'zstd' could not unpack it. Check it with 'zstd -t <file>'."
    );
    let machine = || Disturbed::new(&fixture.code);
    refused(b"\x28\xb5\x2f\xfd\x04\x00", &[], &mut machine(), &damaged);
    refused(&bytes[..bytes.len() - 1], &[], &mut machine(), &damaged);
    // What a program says as it fails is not passed on.
    let body = "#!/bin/sh\necho a secret >&2\necho a secret\nexit 1\n";
    refused(
        &bytes,
        &[],
        &mut without_zstd(&fixture, Some(body)),
        &damaged,
    );
    // Something else that was compressed.
    let other = packed(&fixture, "not json");
    let of_other = fixture.dir.at("other");
    fs::write(&of_other, "not json").unwrap();
    let words = fixture.run(&["import", &of_other]).err;
    let words = words.strip_prefix("gitregister: ").unwrap().trim_end();
    refused(&other, &[], &mut machine(), words);

    // The limit is for what is in it: one byte more is too much.
    let limit = |bytes: usize| {
        let bytes = bytes.to_string();
        git(
            &fixture.code,
            &["config", "register.maxTranscriptBytes", &bytes],
        );
    };
    limit(EXAMPLE.len() - 1);
    let too_large = format!(
        "{path:?} is compressed, and what is in it has more bytes than the limit of {}. A transcript is stored whole or not at all. Raise the limit with 'git config register.maxTranscriptBytes <bytes>'.",
        EXAMPLE.len() - 1
    );
    refused(&bytes, &[], &mut machine(), &too_large);
    limit(EXAMPLE.len());
    fixture.put(&bytes);
    assert_eq!(word(&fixture.import().out), "captured");
}

// REQ-INST-005, REQ-CAPTURE-003: what cannot be imported, in words that say what to do, with status 2 and no change.
#[test]
fn what_cannot_be_imported_is_refused_with_advice() {
    let fixture = Fixture::with_store("sha1");
    let path = fixture.transcript();
    let before = fixture.everything();
    let refused_bytes = |content: &[u8], arguments: &[&str], expected: &str| {
        fixture.put(content);
        let ran = fixture.run(&[&["import", &path], arguments].concat());
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{expected}");
        assert!(ran.err.starts_with("gitregister: "));
        assert!(ran.err.contains(expected), "{}", ran.err);
        assert!(ran.err.ends_with(".\n"), "{}", ran.err);
    };
    let refused = |content: &str, arguments: &[&str], expected: &str| {
        refused_bytes(content.as_bytes(), arguments, expected);
    };
    refused("", &[], "the transcript is empty");
    refused("{\"type\":\"user\"}\n", &[], "line 1 must be the header");
    refused("not json", &[], "line 1 must be the header");
    refused(
        &EXAMPLE.replace("\"v\":1", "\"v\":2"),
        &[],
        "update gitregister",
    );
    refused(
        EXAMPLE,
        &["--format", "gemini-jsonl"],
        "it reads: generic-jsonl",
    );
    refused(
        EXAMPLE,
        &["--provider", "other\u{1b}[2J"],
        "--provider says 'other\\u{1b}[2J', and the file says 'my-agent'",
    );
    let token = concat!("ghp", "_0123456789abcdefghijklmnopqrstuvwxyz");
    refused(
        &EXAMPLE.replace("run_42", token),
        &[],
        "session ID or the provider holds a secret",
    );
    let missing = fixture.run(&["import", "/no/such/file"]);
    assert_eq!(missing.status, 2);
    assert!(
        missing
            .err
            .contains("\"/no/such/file\" is not there. Check the path.")
    );
    let directory = fixture.run(&["import", &fixture.code]);
    assert!(directory.err.contains("is not a regular file"));
    assert_eq!(fixture.everything(), before);

    fixture.put(EXAMPLE);
    for arguments in [
        &["--provider", "my-agent"][..],
        &["--format", "generic-jsonl"],
    ] {
        let ran = fixture.run(&[&["import", &path], arguments].concat());
        assert_eq!(ran.status, 0, "{}", ran.err);
    }
    // Also when the file is known to be unchanged.
    refused(EXAMPLE, &["--provider", "other"], "says 'other'");

    let without = Fixture::new("sha1");
    without.put(EXAMPLE);
    git(&without.code, &["config", "core.bare", "true"]);
    let bare = without.import();
    assert!(bare.err.contains("a bare repository takes no captures"));
}

// REQ-STORE-005: over the limit nothing is stored, whether the source or what redaction makes of it.
#[test]
fn a_file_over_the_limit_is_refused_whole() {
    let fixture = Fixture::with_store("sha1");
    let bytes = EXAMPLE.len();
    fixture.configure("register.redact.literal", "Done");
    fixture.put(EXAMPLE);
    let refs = fixture.refs();
    let too_large = format!("has {bytes} bytes, and the limit is {}", bytes - 1);
    for (limit, words) in [
        (bytes - 1, too_large.as_str()),
        (bytes, "the redacted transcript is over the size limit"),
        (bytes + 13, "the redacted transcript is over the size limit"),
    ] {
        fixture.configure("register.maxTranscriptBytes", &limit.to_string());
        let ran = fixture.import();
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        assert!(ran.err.contains(words), "{}", ran.err);
        assert!(ran.err.contains("register.maxTranscriptBytes"));
        assert_eq!(fixture.refs(), refs);
    }
    fixture.configure("register.maxTranscriptBytes", &(bytes + 14).to_string());
    assert_eq!(fixture.import().status, 0);
    // A lower limit later is for new transcripts. What is stored stays, and is compared with.
    fixture.configure("register.maxTranscriptBytes", "600");
    let first: String = EXAMPLE.split_inclusive('\n').take(2).collect();
    assert_eq!(word(&fixture.imported(&first)), "unchanged");
    assert_eq!(fixture.transcripts().len(), 1);
}

// REQ-REDACT-003, REQ-STORE-005, REQ-PRIV-004: a key that cannot be used stops the command before anything is written.
#[test]
fn a_configuration_that_cannot_be_used_is_named() {
    for (key, value) in [
        ("register.maxTranscriptBytes", "plenty"),
        ("register.redact.literal", "qqq"),
        ("register.redact.env", "qqq=1"),
        ("register.exclude", ":!qqq"),
    ] {
        let fixture = Fixture::with_store("sha1");
        fixture.configure(key, value);
        fixture.put(EXAMPLE);
        let before = fixture.everything();
        for command in [&["import"][..], &["redact", "--check"]] {
            let ran = fixture.run(&[command, &[&fixture.transcript()]].concat());
            assert_eq!((ran.status, ran.out.as_str()), (2, ""));
            assert!(ran.err.contains(key), "{}", ran.err);
            assert!(ran.err.contains("git config --show-origin --get-all"));
            assert!(!ran.err.contains(value), "{}", ran.err);
        }
        assert_eq!(fixture.everything(), before);
    }
}

// REQ-STORE-007, REQ-CAPTURE-005: another command holds the lock, for a while or for too long.
#[test]
fn a_busy_lock_is_waited_for_and_not_for_ever() {
    let fixture = Fixture::with_store("sha1");
    fixture.put(EXAMPLE);
    let mut machine = Disturbed::new(&fixture.code);
    machine.busy = usize::MAX;
    let before = fixture.everything();
    let ran = fixture.import_with(&mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(
        ran.err
            .contains("another gitregister command is running; try again.")
    );
    assert_eq!(machine.pauses, 199);
    assert_eq!(fixture.everything(), fixture.and_the_sign(&before));

    let mut machine = Disturbed::new(&fixture.code);
    machine.busy = 3;
    assert_eq!(fixture.import_with(&mut machine).status, 0);
    assert_eq!(machine.pauses, 3);
    // The lock is free again.
    let lock = format!("{}/lock", fixture.register());
    take(&mut real(&fixture.code), &lock);
}

// REQ-STORE-007, REQ-CAPTURE-005: without locks another writer can come between. The capture is then decided again on
// what that one wrote, three times at most.
#[test]
fn a_store_that_moves_is_read_again() {
    let fixture = Fixture::with_store("sha1");
    fixture.put(EXAMPLE);
    let (code, layout) = (fixture.code.clone(), fixture.layout());
    // Another writer that adds one link after the other, up to `last`.
    let writer = |last: u64| {
        let (code, layout) = (code.clone(), layout.clone());
        move || {
            let mut host = real(&code);
            let mut store = Store::new(&mut host, &layout, Limits::default());
            let head = store.ledger_head().unwrap();
            let number = match &head {
                Some(head) => store.read_ledger(head).unwrap().len() as u64,
                None => 0,
            };
            if number < last {
                let plan = adding(head, vec![make::link(number, 1, number)]);
                store.apply(&plan, Locked::Unsupported).unwrap();
            }
        }
    };
    // The first one writes each time, and the second one twice.
    for (last, status) in [(99, 2), (5, 0)] {
        let mut machine = Disturbed::new(&fixture.code);
        machine.without_locks = true;
        machine.meanwhile = Some(Box::new(writer(last)));
        let ran = fixture.import_with(&mut machine);
        assert_eq!(ran.status, status, "{}", ran.err);
        if status == 2 {
            assert!(ran.err.contains("changed 3 times by others"), "{}", ran.err);
            assert_eq!(fixture.ledger().len(), 3);
        } else {
            assert_eq!(word(&ran.out), "captured");
            assert_eq!(fixture.ledger().len(), 5 + 1);
        }
    }
    assert_eq!(fixture.transcripts(), [EXAMPLE]);
}

// REQ-CAPTURE-005, FORMATS section 4 ("Invalid trees" and "Newer formats"): a session ref that holds nothing of use is
// replaced, and one of a newer version is left alone.
#[test]
fn a_damaged_session_is_replaced_and_a_newer_one_is_not() {
    let name = session_ref(key().id().as_str()).unwrap();
    let of = |files: &[plant::File]| {
        let fixture = Fixture::with_store("sha1");
        let commit = plant::commit(&fixture.store(), files);
        plant::point(&fixture.store(), &name, commit.as_str());
        fixture
    };
    for files in [
        &[session_format(), file("other", "x")][..],
        // A good tree, which cannot be empty, in a commit that is not that of the format.
        &[session_format()],
    ] {
        let fixture = of(files);
        assert_eq!(word(&fixture.imported(EXAMPLE)), "captured");
        assert_eq!(fixture.transcripts(), [EXAMPLE]);
    }

    let fixture = of(&[file("format", "gitregister-session 2\n")]);
    fixture.put(EXAMPLE);
    let refs = fixture.refs();
    let ran = fixture.import();
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains("update gitregister"), "{}", ran.err);
    assert_eq!(fixture.refs(), refs);
}

// REQ-CAPTURE-005: a stored transcript that is not the one of its manifest is found when it is compared with, and the
// tree is then written anew.
#[test]
fn a_damaged_transcript_is_not_taken_for_the_file() {
    let fixture = Fixture::with_store("sha1");
    let grown = [EXAMPLE, MORE].concat();
    fixture.imported(&grown);
    let store = fixture.store();
    let session = fixture.session();
    let id = session.snapshots()[0].clone();
    let manifest = session.manifest(&id).unwrap();
    // The same size, and it still starts with the shorter file.
    let false_one = grown.replace("And 2.", "And 3.");
    let below = |what: &str| format!("snapshots/{}/{what}", id.as_str());
    let files = [
        session_format(),
        file(below("manifest"), manifest.encode()),
        file(below("transcript"), &false_one),
    ];
    let message = format!("session {}\n", key().id().as_str());
    let seconds = manifest.body().ended().seconds();
    let commit = plant::commit_at(&store, seconds, &message, None, &files);
    // fast-import wrote the time and the name that the format asks for.
    plant::point(
        &store,
        &session_ref(key().id().as_str()).unwrap(),
        commit.as_str(),
    );
    let out = fixture.imported(EXAMPLE);
    assert_eq!(word(&out), "captured", "{out}");
    assert_eq!(fixture.transcripts(), [EXAMPLE]);
}

// REQ-CAPTURE-005: the ledger says something false of a snapshot whose content is here. The content still counts: the
// file is unchanged, and another capture does not throw it away.
#[test]
fn content_with_a_false_entry_is_kept() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let session = fixture.session();
    let id = session.snapshots()[0].clone();
    let body = session.manifest(&id).unwrap().body().clone();
    let false_body = SessionBody::new(SessionParts {
        session: key(),
        parent: None,
        provider: body.provider().clone(),
        started: None,
        ended: make::at(0),
        stats: body.stats().clone(),
        transcript: body.transcript().clone(),
        replaces: vec![],
        scope: body.scope(),
    });
    let entry = SessionEntry::new(id, false_body.unwrap()).unwrap();
    let record = Record::new(Body::Session(entry)).unwrap();
    let files = [plant::ledger_format(), file(record.path(), record.encode())];
    let commit = plant::commit(&fixture.store(), &files);
    plant::point(&fixture.store(), LEDGER_REF, commit.as_str());

    fs::remove_file(fixture.state_file()).unwrap();
    let refs = fixture.refs();
    assert_eq!(word(&fixture.imported(EXAMPLE)), "unchanged");
    assert_eq!(fixture.refs(), refs);
    let rewritten = EXAMPLE.replace("Pick up", "Leave");
    assert_eq!(word(&fixture.imported(&rewritten)), "captured");
    assert_eq!(fixture.transcripts().len(), 2);
}

// REQ-CAPTURE-005: directories that the reader has no room for can be anywhere, so the scope is `mixed`.
#[test]
fn a_session_in_more_directories_than_are_listed_is_mixed() {
    let fixture = Fixture::with_store("sha1");
    let limit = register_adapters::Limits::TRANSCRIPT.directories;
    for (directories, scope) in [(limit, "repo"), (limit + 1, "mixed")] {
        let mut text = String::from(
            "{\"gitregister\":\"transcript\",\"v\":1,\"provider\":\"my-agent\",\"session\":\"run_42\"}\n",
        );
        for number in 0..directories {
            text += &format!(
                "{{\"kind\":\"prompt\",\"cwd\":\"{}/{number}\"}}\n",
                fixture.code
            );
        }
        fixture.put(&text);
        let json = fixture
            .run(&["import", "--json", &fixture.transcript()])
            .json();
        assert_eq!(json.get("scope").unwrap().as_str(), Some(scope));
    }
}

// REQ-NFR-007: records of a newer format may say something about the session, and the answer says so.
#[test]
fn records_of_a_newer_format_are_mentioned() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let id = key().id().as_str().to_string();
    let newer = format!(
        "{{\"session\":\"{}\",\"t\":\"session\",\"v\":9}}",
        key().as_str()
    );
    let files = [
        plant::ledger_format(),
        file(
            plant::record_path("sessions", &id, newer.as_bytes()),
            &newer,
        ),
    ];
    let commit = plant::commit(&store, &files);
    plant::point(&store, LEDGER_REF, commit.as_str());
    let out = fixture.imported(EXAMPLE);
    assert_eq!(word(&out), "captured");
    assert!(out.contains("records of a newer format"), "{out}");
    assert_eq!(fixture.ledger().unknown_format(), 1);
}

// REQ-STORE-007: a lock that somebody really has is waited for in real time.
#[test]
fn a_lock_that_is_held_for_a_moment_is_waited_for() {
    let fixture = Fixture::with_store("sha1");
    fixture.put(EXAMPLE);
    let lock = format!("{}/lock", fixture.register());
    let mut other = real(&fixture.code);
    take(&mut other, &lock);
    std::thread::scope(|scope| {
        scope.spawn(move || {
            // Long enough for the command to come as far as the lock.
            std::thread::sleep(Duration::from_secs(2));
            other.unlock(&lock).unwrap();
        });
        let import = ["import", &fixture.transcript()];
        let ran = run_on(&import, real(&fixture.code));
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    });
}

// REQ-STORE-007: the transcript is stored and the state file cannot be written. The command says both, and the next one
// is as good as any.
#[test]
fn a_state_that_cannot_be_written_does_not_undo_the_capture() {
    let fixture = Fixture::with_store("sha1");
    fixture.put(EXAMPLE);
    let state = format!("{}/state", fixture.register());
    fs::create_dir_all(&state).unwrap();
    let allow = |mode| fs::set_permissions(&state, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    let ran = fixture.import();
    allow(0o700);
    assert_eq!((ran.status, word(&ran.out)), (2, "captured"));
    assert!(ran.err.contains("the transcript is stored"), "{}", ran.err);
    assert_eq!(word(&fixture.imported(EXAMPLE)), "unchanged");
    assert!(fs::exists(fixture.state_file()).unwrap());
}

// REQ-CAPTURE-005: the scope follows from the worktrees, also from those that the command does not run in.
#[test]
fn a_session_in_any_worktree_is_of_the_repository() {
    let fixture = Fixture::with_store("sha1");
    let side = fixture.dir.at("side");
    git(&fixture.code, &["worktree", "add", "-q", &side, "side"]);
    let scope = |cwd: &str, directory: &str| {
        fixture.put(EXAMPLE.replace("/work/project", directory));
        let ran = run_on(&["import", "--json", &fixture.transcript()], real(cwd));
        ran.json()
            .get("scope")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string()
    };
    let main = fixture.code.clone();
    let out = fixture.imported(&EXAMPLE.replace("/work/project", &main));
    assert!(out.ends_with(", nothing redacted\n"), "{out}");
    for cwd in [&main, &side] {
        for (directory, expected) in [
            (main.clone(), "repo"),
            (format!("{main}/sub"), "repo"),
            (format!("{side}/sub"), "repo"),
            (format!("{main}2"), "mixed"),
            (fixture.dir.at(""), "mixed"),
        ] {
            assert_eq!(scope(cwd, &directory), expected, "{directory}");
        }
    }
}

// REQ-CAPTURE-005: a file that is written while it is read is read again, and refused when that does not end.
#[test]
fn a_file_that_changes_while_it_is_read() {
    for (changes, status) in [(1, 0), (2, 0), (3, 2)] {
        let fixture = Fixture::with_store("sha1");
        fixture.put_at(EXAMPLE, 1_000);
        let path = fixture.transcript();
        let mut left = changes;
        let mut machine = Disturbed::new(&fixture.code);
        let file = path.clone();
        machine.after_read = Some(Box::new(move |read| {
            if read == file && left > 0 {
                left -= 1;
                let mut file = File::options().append(true).open(read).unwrap();
                file.write_all(MORE.as_bytes()).unwrap();
                let time = SystemTime::UNIX_EPOCH + Duration::from_secs(2_000 + left);
                file.set_modified(time).unwrap();
            }
        }));
        let ran = fixture.import_with(&mut machine);
        assert_eq!(ran.status, status, "{changes}: {}", ran.err);
        if status == 2 {
            assert!(
                ran.err
                    .contains("was changed while it was read. Run the command again.")
            );
        } else {
            let whole = EXAMPLE.to_string() + &MORE.repeat(changes as usize);
            assert_eq!(fixture.transcripts(), [whole]);
            // What was read last and its time belong together, so the next import knows the file by it.
            let state = fs::read_to_string(fixture.state_file()).unwrap();
            assert!(state.contains("\"modified\":\"2000000000000\""), "{state}");
        }
    }
}

// REQ-CAPTURE-005, FORMATS section 6: the file of `captured/` only saves work. One of a newer version is neither used nor
// replaced, one that is damaged is replaced, and one that is missing is written.
#[test]
fn a_captured_file_of_a_newer_version_is_left() {
    let newer = "{\"t\":\"captured\",\"v\":2}";
    for (before, stays) in [(Some(newer), true), (Some("x"), false), (None, false)] {
        let fixture = Fixture::with_store("sha1");
        let id = key().id().as_str().to_string();
        let path = format!("{}/state/captured/{id}", fixture.register());
        if let Some(before) = before {
            crate::write(&path, before.as_bytes());
        }
        for expected in ["captured", "unchanged"] {
            assert_eq!(word(&fixture.imported(EXAMPLE)), expected, "{before:?}");
            let after = fs::read_to_string(&path).unwrap();
            assert_eq!(Some(after.as_str()) == before, stays, "{before:?} {after}");
            assert!(stays || after.contains("\"snapshot\""), "{after}");
        }
        assert_eq!(fixture.transcripts(), [EXAMPLE]);
    }
}
