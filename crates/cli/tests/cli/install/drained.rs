//! The hooks that `init` put in place, and the drain that they start: it does its work, it ends, and it is in nobody's way.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{Cursor, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::Stdio;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use register_adapters::Moment;
use register_core::event::EventName;
use register_kernel::names::session_ref;

use super::World;
use super::agents::{commands, files};
use super::machine::hold_git;
use crate::disturbed::Disturbed;
use crate::drain::{CLAUDE, CLAUDE_ID, another_prompt, before_the_calls, claude};
use crate::machines::{With, Writes, watched};
use crate::running::Running;
use crate::{Fixture, PATIENCE, git, run_on};

/// Waits for what a program in the background does.
pub fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < Duration::from_secs(120), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

impl World {
    /// What Claude Code does when a turn of its session ends.
    fn stop(&self) {
        self.says("Stop");
    }

    /// The transcript is there, and the hook for this event of Claude Code is run.
    pub fn says(&self, event: &str) {
        // The last thing that was said comes after every commit so far.
        self.write_transcript(1);
        self.tells(event);
    }

    /// Where the transcript is.
    pub fn transcript(&self) -> String {
        let place = format!("home/.claude/projects/x/{CLAUDE_ID}.jsonl");
        self.dir.at(&place)
    }

    /// Writes a transcript whose last words were said so many seconds from now.
    pub fn write_transcript(&self, seconds: u64) {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let now = Moment::from_seconds(now.unwrap().as_secs() + seconds).unwrap();
        let last =
            another_prompt("Thank you.").replace("2026-11-03T10:00:00.000Z", &now.to_rfc3339());
        self.write_as_transcript(&[CLAUDE, &last].concat());
    }

    /// Writes the lines of the transcript that come before its first tool call.
    pub fn write_transcript_without_calls(&self) {
        self.write_as_transcript(before_the_calls(CLAUDE));
    }

    fn write_as_transcript(&self, text: &str) {
        let text = text.replace("/work/garden", &self.code());
        self.put(&self.transcript(), text.as_bytes(), 0o600);
    }

    /// Runs the hook for this event of Claude Code, whatever is there of the transcript.
    pub fn tells(&self, event: &str) {
        let transcript = self.transcript();
        let input = format!(
            "{{\"session_id\":\"{CLAUDE_ID}\",\"transcript_path\":\"{transcript}\",\"cwd\":\"{}\",\"hook_event_name\":\"{event}\",\"stop_hook_active\":false}}",
            self.code()
        );
        let command = commands(&files(self)[0].1, event).remove(0);
        let mut handler = self.command("/bin/sh", &["-c", &command]);
        let mut child = handler.stdin(Stdio::piped()).spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
    }

    fn has_captured(&self) -> bool {
        let name = session_ref(claude(CLAUDE_ID).id().as_str()).unwrap();
        let store = format!("{}/store.git", self.register());
        !git(store, &["for-each-ref", &name]).is_empty()
    }

    /// How many events are in the queue.
    pub fn waiting(&self) -> usize {
        let entries = fs::read_dir(format!("{}/events", self.register()));
        let names = entries.into_iter().flatten().flatten();
        names
            .filter(|entry| EventName::parse(entry.file_name().to_str().unwrap()).is_some())
            .count()
    }
}

// REQ-INST-001, REQ-INST-002, REQ-CAPTURE-002, REQ-CAPTURE-009: one commit by a person and one by an agent, whose turn
// ends then.
#[test]
fn what_the_hooks_queue_is_done_in_the_background() {
    for way in ["files", "config"] {
        let mut world = World::new();
        world.ok(&["init", "--hooks", way]);
        world.put(&world.dir.at("code/one"), b"1", 0o644);
        world.git(&["add", "one"]);
        world.git(&["commit", "-q", "-m", "by a person"]);
        for (name, value) in [("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", CLAUDE_ID)] {
            world.env.push((name.to_string(), value.to_string()));
        }
        world.put(&world.dir.at("code/two"), b"2", 0o644);
        world.git(&["add", "two"]);
        world.git(&["commit", "-q", "-m", "by an agent"]);
        world.env.clear();
        world.stop();
        wait_until("the session", || world.has_captured());
        // Whoever has the lock has ended when this returns. The marker of the agent's commit names a session whose transcript
        // is written after the commit, so a drain that was quick made the commit wait for it (DECISIONS D42).
        let queue = world.hold_queue();
        assert_eq!(world.take().kinds, [""; 0], "{way}");
        drop(queue);
        assert_eq!(git(world.code(), &["status", "--porcelain"]), "");
        assert!(!fs::exists(format!("{}/log", world.register())).unwrap());
        let status = world.ok(&["status"]);
        assert!(status.contains("on; agent hooks: claude-code, codex\n"));
        assert!(status.contains("recorded      1 session, "), "{status}");
        let link = "1 link of a commit and a session, 0 withdrawn";
        assert!(status.contains(link), "{status}");
        assert!(status.contains("0 events, 0 failed"), "{status}");
    }
}

// REQ-PRIV-004: what waited while it was paused is recorded when the person goes on, and not only at the next hook.
#[test]
fn resume_starts_what_works_on_the_queue() {
    let world = World::new();
    world.ok(&["init"]);
    let queue = world.hold_queue();
    world.stop();
    world.ok(&["pause"]);
    drop(queue);
    // Every drain that finds the pause leaves the event.
    let mut drain = world.command(&world.program(), &["drain"]);
    assert!(drain.status().unwrap().success());
    drop(world.hold_queue());
    assert!(!world.has_captured());
    assert_eq!(world.waiting(), 1);
    let out = world.ok(&["resume"]);
    assert!(
        out.contains("anything that waited is being processed"),
        "{out}"
    );
    wait_until("the session", || world.has_captured());
    wait_until("the end of the event", || world.waiting() == 0);
}

// REQ-INST-004: a drain that waits for the lock does not make a new register where one was deleted.
#[test]
fn a_waiting_drain_does_not_bring_a_deleted_register_back() {
    let world = World::new();
    world.ok(&["init"]);
    let queue = world.hold_queue();
    world.stop();
    let mut drain = Running::start(&mut world.command(&world.program(), &["drain"]));
    std::thread::sleep(Duration::from_millis(500));
    assert!(drain.try_wait().unwrap().is_none(), "it waits");
    // What `uninstall --delete-data` does with the lock.
    crate::real(world.code()).remove_register().unwrap();
    drop(queue);
    assert!(drain.wait().unwrap().success());
    std::thread::sleep(Duration::from_millis(300));
    assert!(!fs::exists(world.register()).unwrap());
}

// REQ-INST-004: right after a commit and the end of a turn, whatever the drains are doing at that moment.
#[test]
fn deleting_the_data_is_final_while_drains_run() {
    let world = World::new();
    for round in 0..6 {
        world.ok(&["init"]);
        world.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
        world.stop();
        std::thread::sleep(Duration::from_millis(round * 30));
        let out = world.ok(&["uninstall", "--agents", "--delete-data"]);
        assert!(out.contains("Deleted "), "{out}");
        // Longer than a drain that waits takes to look again.
        std::thread::sleep(Duration::from_millis(400));
        assert!(!fs::exists(world.register()).unwrap(), "{round}");
        world.ok(&["init"]);
        assert_eq!(world.ok(&["sessions"]).lines().count(), 1, "{round}");
        assert_eq!(world.waiting(), 0);
        let doctor = world.run(&["doctor"]);
        assert_eq!(doctor.status, 0, "{}", doctor.out);
        world.ok(&["uninstall", "--agents", "--delete-data"]);
    }
}

// REQ-INST-004: a drain that is in the middle of its work ends it first.
#[test]
fn deleting_the_data_waits_for_a_drain_at_work() {
    let mut world = World::new();
    world.ok(&["init"]);
    let held = hold_git(&mut world, "$*", "*fast-import*");
    world.stop();
    held.wait("the drain");
    let mut uninstall = world.start(&["uninstall", "--delete-data"]);
    std::thread::sleep(Duration::from_millis(500));
    let is_waiting = uninstall.running.try_wait().unwrap().is_none();
    assert!(is_waiting, "it waits");
    assert!(fs::exists(world.hook("post-commit")).unwrap());
    held.release();
    let ran = uninstall.end();
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    let went = ": 1 session and 0 links went with it.";
    assert!(ran.out.contains(went), "{}", ran.out);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!fs::exists(world.register()).unwrap());
}

// REQ-INST-004: the store went between the last look and the lock. The lock is worth nothing then, and nothing is written.
#[test]
fn a_drain_that_gets_the_lock_of_a_deleted_store_does_nothing() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let (store, moved) = (fixture.store(), fixture.dir.at("moved"));
    let mut machine = Disturbed::new(&fixture.code);
    let from = store.clone();
    machine.before_lock = Some(Box::new(move || fs::rename(&from, &moved).unwrap()));
    let before = fixture.queued();
    fixture.drain_with(&mut machine);
    assert_eq!(machine.locked, 1);
    assert_eq!((fixture.queued(), fixture.log()), (before, String::new()));
    assert!(!fs::exists(store).unwrap());
    assert_eq!(fixture.states(), [""; 0]);
}

// REQ-INST-004: the whole register went between the last look and the lock, after the drain had waited. Asking for the lock
// makes no new register.
#[test]
fn asking_for_the_lock_does_not_bring_a_deleted_register_back() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    machine.busy = 2;
    machine.before_lock = Some(deletion(&fixture));
    fixture.drain_with(&mut machine);
    assert_eq!((machine.locked, machine.pauses), (3, 2));
    assert!(!fs::exists(fixture.register()).unwrap());
}

/// Somebody else deletes the register, if it is there, and a Git that a drain had started makes the directories of its
/// files again.
fn deletion_during_git(fixture: &Fixture) -> Box<dyn FnMut()> {
    let mut delete = deletion(fixture);
    let objects = format!("{}/objects/pack", fixture.store());
    Box::new(move || {
        delete();
        fs::create_dir_all(&objects).unwrap();
    })
}

/// Somebody else deletes the register, if it is there.
fn deletion(fixture: &Fixture) -> Box<dyn FnMut()> {
    let register = fixture.register();
    let mut other = crate::real(&fixture.code);
    Box::new(move || {
        if fs::exists(&register).unwrap() {
            other.remove_register().unwrap();
        }
    })
}

// REQ-INST-004, REQ-STORE-007: the same for every command that asks for the lock, also where the filesystem has none. The
// command says that it did not do its work.
#[test]
fn no_command_brings_a_deleted_register_back_with_its_lock() {
    for without_locks in [false, true] {
        let session = format!("claude-code:{CLAUDE_ID}");
        for (command, status, says) in [
            ("import", 2, "this repository has no register yet"),
            ("link", 2, "this repository has no register yet"),
            ("unlink", 2, "this repository has no register yet"),
            ("repair", 2, "this repository has no register yet"),
            ("init", 2, "somebody deleted the register at this moment"),
            ("uninstall", 0, ""),
            ("pause", 2, "this repository has no register yet"),
            ("resolve", 2, "this repository has no register yet"),
        ] {
            let fixture = Fixture::with_store("sha1");
            let transcript = fixture.place("p/s.jsonl", CLAUDE);
            let arguments = match command {
                "import" => vec![command, transcript.as_str()],
                "link" | "unlink" => vec![command, "HEAD", session.as_str()],
                "init" => vec![command, "--no-agents"],
                "resolve" => vec![command, "HEAD", "--write"],
                _ => vec![command],
            };
            let mut machine = Disturbed::new(&fixture.code);
            machine.without_locks = without_locks;
            machine.before_lock = Some(deletion(&fixture));
            let ran = run_on(&arguments, &mut machine);
            let case = format!("{command} {without_locks} {ran:?}");
            assert!(machine.locked > 0, "{case}");
            assert_eq!(ran.status, status, "{case}");
            assert!(ran.err.contains(says), "{case}");
            assert_eq!(ran.err.is_empty(), says.is_empty(), "{case}");
            assert!(!fs::exists(fixture.register()).unwrap(), "{case}");
        }
    }
}

// REQ-INST-004, REQ-INST-006: `repair` lets go of the lock for the drain in between, and asks for it once more to pack.
#[test]
fn repair_does_not_bring_the_register_back_when_it_asks_again() {
    let fixture = Fixture::with_store("sha1");
    let aside = format!("{}/events/failed", fixture.register());
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let [event] = &fixture.queued()[..] else {
        panic!("one event");
    };
    fs::create_dir_all(&aside).unwrap();
    let queued = format!("{}/events/{event}", fixture.register());
    fs::rename(queued, format!("{aside}/{event}")).unwrap();
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    let (mut delete, mut asked) = (deletion(&fixture), 0);
    machine.before_lock = Some(Box::new(move || {
        asked += 1;
        // The first is for the steps before the drain, the second that of the drain.
        if asked == 3 {
            delete();
        }
    }));
    let ran = run_on(&["repair"], &mut machine);
    assert_eq!((machine.locked, ran.status), (3, 2), "{ran:?}");
    let none = "gitregister: this repository has no register yet. Run 'gitregister init'.\n";
    assert_eq!((&*ran.out, &*ran.err), ("", none));
    assert!(!fs::exists(fixture.register()).unwrap());
}

// REQ-INST-004: there is a directory of the register without a store in it, and it goes before the lock.
#[test]
fn uninstall_finds_no_data_when_a_register_without_a_store_goes() {
    let fixture = Fixture::with_store("sha1");
    fs::remove_dir_all(fixture.store()).unwrap();
    let mut machine = Disturbed::new(&fixture.code);
    let register = fixture.register();
    machine.before_lock = Some(Box::new(move || fs::remove_dir_all(&register).unwrap()));
    let ran = run_on(&["uninstall", "--delete-data"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    let nothing = "There is no recorded data here.\n";
    assert!(ran.out.ends_with(nothing), "{}", ran.out);
    assert_eq!(machine.locked, 1);
    assert!(!fs::exists(fixture.register()).unwrap());
}

// REQ-INST-004: the same for a command of a person, which finds what it finds without a register.
#[test]
fn uninstall_finds_no_data_when_the_register_goes_before_its_lock() {
    let fixture = Fixture::with_store("sha1");
    let mut machine = Disturbed::new(&fixture.code);
    machine.before_lock = Some(deletion(&fixture));
    let ran = run_on(&["uninstall", "--delete-data"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    let nothing = "There is no recorded data here.\n";
    assert!(ran.out.ends_with(nothing), "{}", ran.out);
    assert_eq!(machine.locked, 1);
    assert!(!fs::exists(fixture.register()).unwrap());
}

// REQ-STORE-007: a lock that cannot be had for another reason does not mean that the register went. The log says so.
#[test]
fn a_lock_that_fails_is_a_line_in_the_log() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let lock = format!("{}/lock", fixture.register());
    fs::write(&lock, "").unwrap();
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o000)).unwrap();
    let before = fixture.queued();
    fixture.drain_with(&mut Disturbed::new(&fixture.code));
    assert_eq!(fixture.logged().len(), 1, "{}", fixture.log());
    assert!(
        fixture.log().contains("drain-write io"),
        "{}",
        fixture.log()
    );
    assert_eq!(fixture.queued(), before);
}

// REQ-INST-001, REQ-INST-004, REQ-STORE-007: for the commands that change hooks it does not mean that either. They say why
// and change nothing, also where the register has no store in it.
#[test]
fn a_lock_that_fails_stops_the_commands_for_hooks() {
    for has_store in [true, false] {
        let fixture = Fixture::with_store("sha1");
        if !has_store {
            fs::remove_dir_all(fixture.store()).unwrap();
        }
        let lock = format!("{}/lock", fixture.register());
        fs::write(&lock, "").unwrap();
        let before = fixture.everything();
        let allow = |mode| fs::set_permissions(&lock, fs::Permissions::from_mode(mode)).unwrap();
        allow(0o000);
        let ran = run_on(
            &["uninstall", "--delete-data"],
            &mut Disturbed::new(&fixture.code),
        );
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{ran:?}");
        assert!(ran.err.contains("Cannot lock "), "{ran:?}");
        allow(0o600);
        assert_eq!(fixture.everything(), before);
    }
}

// REQ-INST-004: the register went before a drain that has something to say in the log. There is no log then.
#[test]
fn a_line_in_the_log_does_not_bring_a_deleted_register_back() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    git(
        &fixture.code,
        &["config", "register.maxTranscriptBytes", "x"],
    );
    for is_deleted in [false, true] {
        fixture.stop(1, &claude(CLAUDE_ID), &transcript);
        let mut machine = Disturbed::new(&fixture.code);
        let mut other = crate::real(&fixture.code);
        machine.after_read = Some(Box::new(move |path| {
            if is_deleted && path.contains("/events/") {
                other.remove_register().unwrap();
            }
        }));
        fixture.drain_with(&mut machine);
        assert_eq!(machine.locked, 0);
        // It had something to say.
        assert_eq!(fixture.log().lines().count(), usize::from(!is_deleted));
        assert_eq!(fs::exists(fixture.register()).unwrap(), !is_deleted);
    }
}

// REQ-CAPTURE-008, REQ-INST-004: the register goes after a hook has seen it and before the hook writes its event. The hook
// ends as always, starts no drain, and leaves nothing: no event, no directory for one and no line in a log.
#[test]
fn a_hook_does_not_bring_a_deleted_register_back() {
    let pairs = format!("{} {}\n", "a".repeat(40), "b".repeat(40)).repeat(600);
    for hook in [
        &["post-commit"][..],
        &["post-rewrite", "rebase"],
        &["pre-push", "origin", "x"],
        &["agent", "claude-code"],
        // Two events, which are written together.
        &["agent", "antigravity"],
    ] {
        let fixture = Fixture::with_store("sha1");
        let code = &fixture.code;
        let given = match hook[hook.len() - 1] {
            "antigravity" => format!(
                "{{\"conversationId\":\"{CLAUDE_ID}\",\"transcriptPath\":\"/t.jsonl\",\"workspacePaths\":[\"{code}\",\"{code}/sub\"],\"fullyIdle\":true}}"
            ),
            "claude-code" => format!(
                "{{\"session_id\":\"{CLAUDE_ID}\",\"transcript_path\":\"/t.jsonl\",\"cwd\":\"{code}\",\"hook_event_name\":\"Stop\"}}"
            ),
            _ => pairs.clone(),
        };
        let mut machine = With {
            writes: Writes::Kept,
            before_write: Some(deletion(&fixture)),
            input: Box::new(Cursor::new(given)),
            ..watched(crate::real(code))
        };
        let ran = run_on(&[&["hook"], hook].concat(), &mut machine);
        assert_eq!((ran.status, &*ran.out, &*ran.err), (0, "", ""), "{hook:?}");
        let wrote = |call: &&String| {
            ["create ", "append ", "start "]
                .iter()
                .any(|start| call.starts_with(start))
        };
        let wrote: Vec<_> = machine.calls.iter().filter(wrote).collect();
        assert!(
            wrote.len() == 1
                && wrote[0].matches("/register/events/").count()
                    == if hook[1..] == ["antigravity"] { 2 } else { 1 },
            "{hook:?} {wrote:?}"
        );
        assert!(!fs::exists(fixture.register()).unwrap(), "{hook:?}");
    }
}

// REQ-PRIV-004, REQ-LEDGER-003, REQ-INST-004: the same for the commands that write a small file without the lock. They say
// what they say where there is no register, with the same status.
#[test]
fn a_command_without_the_lock_does_not_bring_a_deleted_register_back() {
    let session = format!("claude-code:{CLAUDE_ID}");
    for (arguments, file) in [
        (&["pause"][..], "/state/paused"),
        (&["private", &session], "/state/sharing/"),
        (&["allow", &session], "/state/sharing/"),
        (&["verify"], "/state/verified"),
        (&["verify", "--full"], "/state/verified"),
    ] {
        let without = Fixture::new("sha1").run(arguments);
        assert_eq!(without.status, 2);
        assert!(without.err.contains("has no register yet"), "{without:?}");
        let fixture = Fixture::with_store("sha1");
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        fixture.ok(&["import", &transcript]);
        let mut machine = Disturbed::new(&fixture.code);
        let mut delete = deletion(&fixture);
        let written = Rc::new(RefCell::new(Vec::new()));
        let paths = Rc::clone(&written);
        machine.before_write = Some(Box::new(move |path| {
            paths.borrow_mut().push(path.to_string());
            delete();
        }));
        let ran = run_on(arguments, &mut machine);
        assert_eq!(ran, without, "{arguments:?}");
        let written = written.borrow();
        assert!(
            written.len() == 1 && written[0].contains(file),
            "{arguments:?} {written:?}"
        );
        assert!(!fs::exists(fixture.register()).unwrap(), "{arguments:?}");
    }
}

// REQ-STORE-007, REQ-INST-004: where the filesystem has no locks a deletion waits for no drain (DECISIONS D41). Whatever
// the drain was about to write, nothing is there again.
#[test]
fn a_drain_without_locks_does_not_bring_a_deleted_register_back() {
    for file in [
        "/state/drains/",
        "/state/sessions/",
        "/state/tried",
        "/state/captured/",
        "/state/facts/",
    ] {
        let fixture = Fixture::with_store("sha1");
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        let commit = fixture.commit(1, &["one"]);
        fixture.stop(1, &claude(CLAUDE_ID), &transcript);
        fixture.queue_commit(2, 1, &commit);
        let mut machine = Disturbed::new(&fixture.code);
        machine.without_locks = true;
        // A try that failed is counted there.
        machine.refuses = (file == "/state/tried").then_some("fast-import");
        let mut delete = deletion(&fixture);
        let is_reached = Rc::new(Cell::new(false));
        let reached = Rc::clone(&is_reached);
        machine.before_write = Some(Box::new(move |path| {
            if path.contains(file) {
                reached.set(true);
                delete();
            }
        }));
        fixture.drain_with(&mut machine);
        assert!(is_reached.get(), "{file}");
        assert!(!fs::exists(fixture.register()).unwrap(), "{file}");
    }
}

// REQ-STORE-007, REQ-INST-004: the same when the Git of that drain is still at work and makes the directory of the register
// again. No file of ours comes into it: not what is known of a session, not a line in the log.
#[test]
fn a_drain_writes_nothing_where_its_git_left_something() {
    for file in [
        "/state/drains/",
        "/state/sessions/",
        "/state/tried",
        "/state/captured/",
        "/state/facts/",
    ] {
        let fixture = Fixture::with_store("sha1");
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        let commit = fixture.commit(1, &["one"]);
        fixture.stop(1, &claude(CLAUDE_ID), &transcript);
        fixture.queue_commit(2, 1, &commit);
        let mut machine = Disturbed::new(&fixture.code);
        machine.without_locks = true;
        machine.refuses = (file == "/state/tried").then_some("fast-import");
        let mut delete = deletion_during_git(&fixture);
        let is_reached = Rc::new(Cell::new(false));
        let reached = Rc::clone(&is_reached);
        machine.before_write = Some(Box::new(move |path| {
            if path.contains(file) && !reached.replace(true) {
                delete();
            }
        }));
        fixture.drain_with(&mut machine);
        assert!(is_reached.get(), "{file}");
        let names = |path: &str| {
            let entries = fs::read_dir(path).unwrap();
            entries.map(|e| e.unwrap().file_name()).collect::<Vec<_>>()
        };
        assert_eq!(names(&fixture.register()), ["store.git"], "{file}");
        assert_eq!(names(&fixture.store()), ["objects"], "{file}");
    }
}

// REQ-STORE-007, REQ-INST-004: a drain waits for the lock while that happens. It asks no more, because asking makes the file.
#[test]
fn a_waiting_drain_makes_no_lock_where_git_left_something() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    machine.busy = 1;
    machine.instead_of_pause = Some(deletion_during_git(&fixture));
    fixture.drain_with(&mut machine);
    assert_eq!((machine.pauses, machine.locked), (1, 1));
    let left = fs::read_dir(fixture.register()).unwrap();
    let left: Vec<_> = left.map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(left, ["store.git"]);
}

/// What a deletion says when there is a register after it.
fn still_there(register: &str) -> String {
    format!(
        "gitregister: {register} is still there: somebody made it again at this moment, or it could not be deleted. 'gitregister status' says what is in it, and 'gitregister uninstall --delete-data' run again deletes it.\n"
    )
}

// REQ-INST-004: what the Git of a drain makes again just then is not called deleted, and the second call takes it away.
#[test]
fn a_deletion_says_when_something_is_there_again() {
    let fixture = Fixture::with_store("sha1");
    let mut machine = Disturbed::new(&fixture.code);
    machine.while_removing = Some(Box::new(|| {}));
    machine.before_removing = Some(deletion_during_git(&fixture));
    let ran = run_on(&["uninstall", "--delete-data"], &mut machine);
    let register = fixture.register();
    assert_eq!((ran.status, ran.err), (2, still_there(&register)));
    assert!(!ran.out.contains("Deleted"), "{}", ran.out);
    let ran = fixture.run(&["uninstall", "--delete-data"]);
    assert_eq!((ran.status, &*ran.err), (0, ""));
    assert!(
        ran.out.contains(&format!("Deleted {register}: ")),
        "{}",
        ran.out
    );
    assert!(!fs::exists(&register).unwrap());
}

// REQ-INST-004, REQ-INST-001: a second deletion waits while the first one ends, and `init` makes a new register before it
// goes on. What it was to delete is gone, so it is done, and the new register stays with its hooks.
#[test]
fn a_deletion_that_waited_leaves_what_init_made_since() {
    for without_locks in [false, true] {
        let fixture = Fixture::with_store("sha1");
        let register = fixture.register();
        let made = Rc::new(RefCell::new(None));
        let (init, code) = (Rc::clone(&made), fixture.code.clone());
        let mut machine = Disturbed::new(&fixture.code);
        machine.without_locks = without_locks;
        machine.while_removing = Some(Box::new(|| {}));
        machine.before_removing = Some(Box::new(move || {
            crate::real(&code).remove_register().unwrap();
            let mut machine = Disturbed::new(&code);
            (machine.without_locks, machine.installs) = (without_locks, true);
            let ran = run_on(&["init", "--no-agents"], &mut machine);
            *init.borrow_mut() = Some((ran, crate::everything(&format!("{code}/.git"))));
        }));
        let ran = run_on(&["uninstall", "--delete-data"], &mut machine);
        assert_eq!((ran.status, ran.err), (2, still_there(&register)));
        assert!(!ran.out.contains("Deleted"), "{}", ran.out);
        let (init, after) = made.take().unwrap();
        assert_eq!((init.status, &*init.err), (0, ""), "{init:?}");
        assert!(crate::everything(&format!("{}/.git", fixture.code)) == after);
        assert!(fs::exists(format!("{register}/store.git/HEAD")).unwrap());
    }
}

// REQ-INST-001, REQ-INST-004: a deletion has removed everything but the directory itself when `init` asks for the lock. It
// gets one, on a new file in the directory that is about to go, and that is worth nothing: no hook is installed.
#[test]
fn a_lock_in_a_directory_that_is_about_to_go_installs_nothing() {
    for without_locks in [false, true] {
        let fixture = Fixture::with_store("sha1");
        let hooks = format!("{}/.git/hooks", fixture.code);
        let before = crate::everything(&hooks);
        let (emptied, is_empty) = mpsc::channel();
        let (go, may_go) = mpsc::channel();
        let (code, register) = (fixture.code.clone(), fixture.register());
        let mut deletion = Some(move || {
            let mut machine = Disturbed::new(&code);
            machine.without_locks = without_locks;
            let mut is_first = true;
            machine.while_removing = Some(Box::new(move || {
                if std::mem::replace(&mut is_first, false) {
                    assert_eq!(fs::read_dir(&register).unwrap().count(), 0);
                    emptied.send(()).unwrap();
                    may_go.recv_timeout(PATIENCE).unwrap();
                }
            }));
            run_on(&["uninstall", "--delete-data"], &mut machine)
        });
        let running = Rc::new(RefCell::new(None));
        let started = Rc::clone(&running);
        let mut machine = Disturbed::new(&fixture.code);
        (machine.without_locks, machine.installs) = (without_locks, true);
        machine.before_lock = Some(Box::new(move || {
            // `init` has seen the store by now.
            if let Some(deletion) = deletion.take() {
                *started.borrow_mut() = Some(std::thread::spawn(deletion));
                is_empty.recv_timeout(PATIENCE).unwrap();
            }
        }));
        let init = run_on(&["init", "--no-agents"], &mut machine);
        go.send(()).unwrap();
        let deleted = running.take().unwrap().join().unwrap();
        assert_eq!((deleted.status, &*deleted.err), (0, ""), "{deleted:?}");
        assert!(!fs::exists(fixture.register()).unwrap());
        assert!(crate::everything(&hooks) == before, "{init:?}");
        assert_eq!(init.status, 2, "{init:?}");
        let says = "somebody deleted the register at this moment, so no hook was installed.";
        assert!(init.err.contains(says), "{init:?}");
    }
}
