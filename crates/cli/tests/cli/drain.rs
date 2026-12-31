//! `drain`, from the queue to the store: what the sessions of the queue leave there, in the state files and in the queue.

mod antigravity;
pub mod commits;
mod counted;
mod damaged;
pub(crate) mod due;
pub mod ends;
pub mod excluded_since;
mod families;
mod imported;
mod killed;
mod leftovers;
mod measure;
mod named;
mod outside;
pub mod parts;
mod quiet;
mod readers;
mod refused;
pub mod rewrites;
pub mod scenarios;
mod stale;
mod together;
mod turns;
mod unlocked;
pub mod waiting;
mod whole;
mod withheld;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use register_core::event::{AbsolutePath, Body, Event, EventName, Phase, Session};
use register_core::ids::{SessionKey, SnapshotId, Time};
use register_core::json::{Json, Limits, parse};
use register_core::record::Scope;
use register_kernel::names::session_ref;

use crate::binary::{path, shell};
use crate::disturbed::Disturbed;
use crate::{Fixture, git, run_on};

pub const CLAUDE: &str =
    include_str!("../../../adapters/tests/fixtures/claude-code/2.1.356/main.jsonl");
pub const CLAUDE_SUB: &str =
    include_str!("../../../adapters/tests/fixtures/claude-code/2.1.356/sub-agent.jsonl");
pub const CODEX: &str = include_str!("../../../adapters/tests/fixtures/codex/0.179/main.jsonl");
pub const CODEX_SUB: &str =
    include_str!("../../../adapters/tests/fixtures/codex/0.179/sub-agent.jsonl");

pub const CLAUDE_ID: &str = "5b1e6f0a-1c2d-4e3f-8a9b-0c1d2e3f4a5b";
pub const CODEX_ID: &str = "01a1a06c-1400-7c2b-9d3e-4f5a6b7c8d9e";
pub const CODEX_SUB_ID: &str = "01a1a0a3-0280-7d11-8a22-1b2c3d4e5f60";

/// The time of the events: later than anything that a transcript says.
pub const NOW: u64 = 1_795_000_000;

pub fn claude(native: &str) -> SessionKey {
    SessionKey::new(&format!("claude-code:{native}")).unwrap()
}

pub fn codex(native: &str) -> SessionKey {
    SessionKey::new(&format!("codex:{native}")).unwrap()
}

pub fn absolute(path: &str) -> AbsolutePath {
    AbsolutePath::new(path).unwrap()
}

/// What an agent's hook says about a session that works in `/`.
pub fn said(phase: Phase, session: &SessionKey, transcript: &str) -> Body {
    spoke("/", NOW, phase, session, transcript)
}

/// The same at another time and of a session that works in another directory.
pub fn spoke(cwd: &str, at: u64, phase: Phase, session: &SessionKey, transcript: &str) -> Body {
    Body::Session(Session {
        at: Time::new(at).unwrap(),
        session: session.clone(),
        phase,
        transcript: absolute(transcript),
        cwd: absolute(cwd),
        also: Vec::new(),
        is_outside: false,
    })
}

/// A line that Claude Code adds to a session.
pub fn another_prompt(text: &str) -> String {
    format!(
        "{{\"type\":\"user\",\"uuid\":\"u\",\"sessionId\":\"{CLAUDE_ID}\",\"cwd\":\"/work/garden\",\"version\":\"2.1.356\",\"timestamp\":\"2026-11-03T10:00:00.000Z\",\"message\":{{\"role\":\"user\",\"content\":\"{text}\"}}}}\n"
    )
}

/// The lines of a transcript of Claude Code that come before its first tool call.
pub fn before_the_calls(text: &str) -> &str {
    let call = text.find("\"tool_use\"").unwrap();
    &text[..text[..call].rfind('\n').unwrap() + 1]
}

/// The name of the event with this number.
pub fn name(number: u64) -> String {
    EventName::new(number, 1, 0).unwrap().to_string()
}

impl Fixture {
    /// The path of a file of an agent: `p` is the directory of a project of Claude Code, and `c` the folder of Codex. Every
    /// other name is below the directory of the fixture, where no agent keeps transcripts.
    pub fn of_agent(&self, name: &str) -> String {
        for folder in ["home/.claude/projects", "home/.codex/sessions"] {
            fs::create_dir_all(self.dir.at(folder)).unwrap();
        }
        self.dir.at(&match name.split_once('/') {
            Some(("p", _)) => format!("home/.claude/projects/{name}"),
            Some(("c", rest)) => format!("home/.codex/sessions/{rest}"),
            _ => name.to_string(),
        })
    }

    /// Writes a file of [`Fixture::of_agent`] that was changed long ago, and gives its path.
    pub fn place(&self, name: &str, content: impl AsRef<[u8]>) -> String {
        let path = self.of_agent(name);
        crate::write(&path, content.as_ref());
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000);
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(time).unwrap();
        path
    }

    /// Puts an event in the queue.
    pub fn queue(&self, number: u64, body: Body) {
        let event = Event::new(body).unwrap();
        self.queue_bytes(&name(number), event.encode());
    }

    pub fn queue_bytes(&self, name: &str, bytes: &[u8]) {
        crate::write(&format!("{}/events/{name}", self.register()), bytes);
    }

    pub fn stop(&self, number: u64, session: &SessionKey, transcript: &str) {
        self.said_here(number, Phase::Stop, session, transcript);
    }

    /// Puts an event of a session that works in the repository in the queue.
    pub fn said_here(&self, number: u64, phase: Phase, session: &SessionKey, transcript: &str) {
        self.queue(number, spoke(&self.code, NOW, phase, session, transcript));
    }

    /// Runs the program itself, which says nothing whatever happens.
    pub fn drain(&self) {
        let output = shell("\"$1\" drain", &self.code, &path());
        let printed = [output.stdout, output.stderr].concat();
        assert_eq!(String::from_utf8(printed).unwrap(), "");
        assert_eq!(output.status.code(), Some(0));
    }

    /// Runs the command on a machine of the tests.
    pub fn drain_with(&self, machine: &mut Disturbed) {
        machine.drains = true;
        let ran = run_on(&["drain"], &mut *machine);
        // One that finds nothing to do does not ask either whether somebody waits for the lock (REQ-NFR-004).
        assert!(machine.locked > 0 || machine.looked_for_waiting == 0);
        assert_eq!(
            (ran.status, ran.out, ran.err),
            (0, String::new(), String::new())
        );
    }

    /// The names in a directory of the register, sorted. None when it is not there.
    pub fn names(&self, directory: &str) -> Vec<String> {
        let entries = fs::read_dir(format!("{}/{directory}", self.register()));
        let entries = entries.into_iter().flatten();
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// The events that wait.
    pub fn queued(&self) -> Vec<String> {
        let mut names = self.names("events");
        names.retain(|name| name != "failed");
        names
    }

    pub fn log(&self) -> String {
        fs::read_to_string(format!("{}/log", self.register())).unwrap_or_default()
    }

    /// The lines of the log without their times.
    pub fn logged(&self) -> Vec<String> {
        let log = self.log();
        let lines = log.lines().map(|line| line.split_once(' ').unwrap().1);
        lines.map(str::to_string).collect()
    }

    /// The transcripts that the store has of a session.
    pub fn stored(&self, session: &SessionKey) -> Vec<String> {
        let name = session_ref(session.id().as_str()).unwrap();
        let store = self.store();
        if git(&store, &["for-each-ref", &name]).is_empty() {
            return Vec::new();
        }
        let paths = git(&store, &["ls-tree", "-r", "--name-only", &name]);
        let paths = paths.lines().filter(|path| path.ends_with("/transcript"));
        paths
            .map(|path| git(&store, &["cat-file", "blob", &format!("{name}:{path}")]))
            .collect()
    }

    pub fn current(&self, session: &SessionKey) -> Vec<SnapshotId> {
        let state = self.ledger().session(session);
        state.map_or(Vec::new(), |state| state.current().to_vec())
    }

    /// What the ledger says about the one current snapshot of a session: its scope, and the session that started it.
    pub fn stated(&self, session: &SessionKey) -> (Scope, Option<SessionKey>) {
        let state = self.ledger().session(session).unwrap();
        let [current] = state.current() else {
            panic!("{state:?}");
        };
        let [entry] = state.entries(current) else {
            panic!("{state:?}");
        };
        (entry.body().scope(), entry.body().parent().cloned())
    }

    /// The state files that a drain writes, as `<directory>/<session id>`.
    pub fn states(&self) -> Vec<String> {
        let of = |directory: &str| {
            let names = self.names(&format!("state/{directory}")).into_iter();
            names
                .map(|name| format!("{directory}/{name}"))
                .collect::<Vec<_>>()
        };
        ["captured", "facts", "sessions"].map(of).concat()
    }

    /// How many sessions `status` counts.
    fn recorded_sessions(&self) -> String {
        let output = shell("\"$1\" status --json", &self.code, &path());
        let json = String::from_utf8(output.stdout).unwrap();
        let json = parse(json.trim_end().as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        match json.get("recorded").and_then(|of| of.get("sessions")) {
            Some(Json::Number(count)) => count.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// Every file of the register but the events.
    fn everything_but_the_queue(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = self.everything();
        files.retain(|path, _| !path.to_string_lossy().contains("/events/"));
        files
    }
}

/// The names of the state files of a session that was captured.
pub fn all_states(session: &SessionKey) -> [String; 3] {
    let id = session.id();
    ["captured", "facts", "sessions"].map(|directory| format!("{directory}/{}", id.as_str()))
}

// REQ-CAPTURE-001, REQ-CAPTURE-002, REQ-CAPTURE-009: a `stop` in the queue is all it takes, in both object formats.
#[test]
fn a_stopped_session_is_captured() {
    for (format, session, file, text) in [
        ("sha1", claude(CLAUDE_ID), "p/main.jsonl", CLAUDE),
        ("sha256", codex(CODEX_ID), "c/rollout-x.jsonl", CODEX),
    ] {
        let fixture = Fixture::with_store(format);
        let text = text.replace("/work/garden", &fixture.code);
        let transcript = fixture.place(file, &text);
        fixture.stop(1, &session, &transcript);
        fixture.drain();
        assert_eq!(fixture.recorded_sessions(), "1");
        assert_eq!(fixture.current(&session).len(), 1);
        assert_eq!(fixture.stored(&session), [text]);
        assert_eq!(fixture.stated(&session), (Scope::Repo, None));
        assert_eq!(fixture.states(), all_states(&session));
        assert_eq!(fixture.queued(), [""; 0]);
        assert_eq!(fixture.log(), "");
    }
}

// REQ-CAPTURE-005, REQ-NFR-004: one session as it grows. The file is read once for each state that it has.
#[test]
fn a_session_that_grows_has_one_current_snapshot() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/main.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    fixture.drain();
    let first = fixture.current(&session);

    let grown = [CLAUDE, &another_prompt("And the hedge.")].concat();
    fixture.place("p/main.jsonl", &grown);
    fixture.stop(2, &session, &transcript);
    fixture.drain();
    let second = fixture.current(&session);
    assert_eq!((first.len(), second.len()), (1, 1));
    assert_ne!(first, second);
    assert_eq!(fixture.stored(&session), [grown.as_str()]);

    let before = (fixture.refs(), fixture.everything_but_the_queue());
    let mut machine = Disturbed::new(&fixture.code);
    fixture.stop(2, &session, &transcript);
    fixture.drain_with(&mut machine);
    assert_eq!(machine.reads_of(&transcript), 0);
    let writes = ["fast-import", "update-ref", "gc"];
    let is_write = |command: &&String| writes.iter().any(|word| command.contains(word));
    assert_eq!(machine.git.iter().find(is_write), None);
    assert_eq!((fixture.refs(), fixture.everything_but_the_queue()), before);
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-CAPTURE-009: a session that only began has nothing to capture, and it is known from then on.
#[test]
fn a_start_is_remembered_and_nothing_is_captured() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.of_agent("p/yet.jsonl");
    fixture.queue(1, said(Phase::Start, &session, &transcript));
    fixture.drain();
    assert_eq!(fixture.states(), all_states(&session)[2..]);
    assert_eq!((fixture.refs(), fixture.log()), Default::default());
    assert_eq!(fixture.queued(), [""; 0]);
}
