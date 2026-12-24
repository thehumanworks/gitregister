//! The hooks that `init` put in place, and the drain that they start: it does its work, it ends, and it is in nobody's way.

use std::fs;
use std::io::Write;
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime};

use register_adapters::Moment;
use register_core::event::EventName;
use register_kernel::names::session_ref;

use super::World;
use super::agents::{commands, files};
use super::machine::before_git;
use crate::disturbed::Disturbed;
use crate::drain::{CLAUDE, CLAUDE_ID, another_prompt, claude};
use crate::{Fixture, git, run_on};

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

    fn transcript(&self) -> String {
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
        let (before, _) = CLAUDE.split_once("\"tool_use\"").unwrap();
        let (lines, _) = before.rsplit_once('\n').unwrap();
        self.write_as_transcript(&format!("{lines}\n"));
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
    let mut drain = world.command(&world.program(), &["drain"]).spawn().unwrap();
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
    let (started, go) = (world.dir.at("started"), world.dir.at("go"));
    before_git(
        &mut world,
        &format!(
            "case \"$*\" in *fast-import*) : >'{started}'; while [ ! -e '{go}' ]; do sleep 0.05; done;; esac"
        ),
    );
    world.stop();
    wait_until("the drain", || fs::exists(&started).unwrap());
    let uninstall = ["uninstall", "--delete-data"];
    let program = world.program();
    let mut command = world.command(&program, &uninstall);
    let mut running = command.stdout(Stdio::piped()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(running.try_wait().unwrap().is_none(), "it waits");
    assert!(fs::exists(world.hook("post-commit")).unwrap());
    fs::write(&go, "").unwrap();
    let output = running.wait_with_output().unwrap();
    let out = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success(), "{out}");
    assert!(
        out.contains(": 1 session and 0 links went with it."),
        "{out}"
    );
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

// REQ-INST-004: a hook that ran since before writes its event when the register was just deleted. The person hears of it.
#[test]
fn a_register_that_is_back_at_once_is_said() {
    let fixture = Fixture::with_store("sha1");
    let events = format!("{}/events", fixture.register());
    let mut machine = Disturbed::new(&fixture.code);
    let left = events.clone();
    machine.after_removal = Some(Box::new(move || fs::create_dir_all(&left).unwrap()));
    let ran = run_on(&["uninstall", "--delete-data"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let said = "Something was written there again meanwhile, by a hook or another command that was running; 'gitregister uninstall --delete-data' deletes that too.";
    assert!(ran.out.ends_with(&format!("\n  {said}\n")), "{}", ran.out);
    assert!(fs::exists(&events).unwrap());

    machine.after_removal = Some(Box::new(|| {}));
    let ran = run_on(&["uninstall", "--delete-data"], &mut machine);
    assert_eq!(ran.status, 0);
    assert!(!ran.out.contains("meanwhile"), "{}", ran.out);
}
