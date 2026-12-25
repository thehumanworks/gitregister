//! ARCHITECTURE §9.1, "Concurrency and crashes", the local half: several writers at once, and writers that are killed.
//!
//! **Timing.** No test here depends on how fast the machine is. Every wait is for a condition (a program has ended),
//! with the bound of the harness (two minutes for one command) against a program that hangs. A writer that gives up on
//! the lock because the machine is slow says so and is run again (`Repo::finish_all`). The one place where a time is
//! chosen is the moment at which a writer is killed: any moment is a valid one, a slow machine only means
//! that it falls into another step.

use std::fs::File;
use std::path::Path;
use std::time::{Duration, Instant};

use e2e::{Json, Repo, Sandbox, Started, Store, Transcript, session_id, text};

fn transcript(repo: &Repo, session: &str) -> Transcript {
    Transcript::new("my-agent", session)
        .cwd(&repo.dir)
        .prompt("Hello")
        .response("Hi")
}

/// Checks that a session is recorded exactly once, with the content of `transcript`.
#[track_caller]
fn assert_recorded_once(store: &Store, transcript: &Transcript) {
    let key = transcript.key();
    assert_eq!(store.snapshot(&key).text(), transcript.text(), "{key}");
    assert_eq!(
        store.entries(&key).len(),
        1,
        "{key} is in the ledger more than once"
    );
}

/// Starts an import, and gives its arguments with it for `Repo::finish_all`.
fn start_import(repo: &Repo, file: &str) -> (Started, Vec<String>) {
    let args = ["import", file];
    (repo.start(&args), args.map(str::to_string).to_vec())
}

/// Imports a session that is new, and then checks the whole store, with nothing left behind.
///
/// ARCHITECTURE §5.1 gives the removal of leftovers to "a writer that holds `lock`". An import that finds its session
/// recorded already writes nothing and need not take the lock, so after such an import they may still be there.
#[track_caller]
fn assert_sound_after_a_write(sandbox: &Sandbox, repo: &Repo, name: &str) {
    let transcript = transcript(repo, name);
    let file = transcript.save(&sandbox.path("after.jsonl"));
    repo.register(&["import", &file]).ok();
    assert_recorded_once(&repo.store(), &transcript);
    repo.store().assert_sound();
}

// ------------------------------------------------------------------------------------------------- several writers

// REQ-STORE-007: two agents that end at the same moment would lose one of the two sessions, or one of the commands would
// fail. A person who asks for the status in between would see a damaged register.
#[test]
fn eight_imports_at_the_same_moment() {
    let sandbox = Sandbox::new();
    let main = sandbox.registered("code");
    let linked = sandbox.worktree(&main, "topic");
    for round in 0..3 {
        let before = main.picture();
        let transcripts: Vec<Transcript> = (0..8)
            .map(|n| transcript(&main, &format!("run_{round}_{n}")))
            .collect();
        let files: Vec<String> = transcripts
            .iter()
            .map(|transcript| {
                transcript.save(&sandbox.path(&format!("{}.jsonl", session_id(&transcript.key()))))
            })
            .collect();
        // From both worktrees, which share the store.
        let mut started: Vec<(Started, Vec<String>)> = files
            .iter()
            .enumerate()
            .map(|(n, file)| {
                let repo = if n % 2 == 0 { &main } else { &linked };
                start_import(repo, file)
            })
            .collect();
        while !started.iter_mut().all(|(program, _)| program.has_ended()) {
            main.register(&["status"]).ok();
            main.store().assert_readable();
        }
        main.finish_all(started);
        let store = main.store();
        for transcript in &transcripts {
            assert_recorded_once(&store, transcript);
        }
        store.assert_sound();
        assert_eq!(main.recorded_sessions(), 8 * (round + 1));
        before.assert_same(&main.picture());
    }
}

// REQ-STORE-007, REQ-CAPTURE-005: a session that two hooks capture at once would be stored twice.
#[test]
fn one_session_imported_by_four_at_once() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    for round in 0..5 {
        let transcript = transcript(&repo, &format!("run_{round}"));
        let file = transcript.save(&sandbox.path("t.jsonl"));
        repo.finish_all((0..4).map(|_| start_import(&repo, &file)).collect());
        assert_recorded_once(&repo.store(), &transcript);
        repo.store().assert_sound();
    }
}

// REQ-STORE-007, REQ-CAPTURE-005: when captures of a growing session overlap, an earlier state would win over the last one.
#[test]
fn four_states_of_one_session_at_once_end_with_the_longest() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    for round in 0..5 {
        let mut state = transcript(&repo, &format!("run_{round}"));
        let mut files = Vec::new();
        for n in 0..4 {
            state = state.response(&format!("Answer {n}"));
            files.push(state.save(&sandbox.path(&format!("state_{n}.jsonl"))));
        }
        // In another order in each round.
        files.rotate_left(round % 4);
        repo.finish_all(files.iter().map(|file| start_import(&repo, file)).collect());
        assert_eq!(repo.store().snapshot(&state.key()).text(), state.text());
        repo.store().assert_sound();
    }
}

// REQ-STORE-007: a second writer would not wait for the first one, or a person could not even look while one is at work.
#[test]
fn a_writer_waits_for_the_lock_and_a_reader_does_not() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let first = transcript(&repo, "run_1");
    repo.register(&["import", &first.save(&sandbox.path("1.jsonl"))])
        .ok();
    // The test is the other writer: it holds the lock of ARCHITECTURE §4.1.
    let lock = File::options()
        .write(true)
        .open(repo.register_dir().join("lock"))
        .expect("the lock file");
    lock.lock().expect("the lock is free");
    let second = transcript(&repo, "run_2");
    let file = second.save(&sandbox.path("2.jsonl"));
    let mut writer = Started::new(
        repo.env.register_command(&repo.dir, &["import", &file]),
        b"",
    );
    assert_eq!(repo.recorded_sessions(), 1);
    repo.register(&["doctor"]).ok();
    assert!(!writer.has_ended(), "the writer did not wait for the lock");
    lock.unlock().expect("the lock can be given back");
    writer.wait().ok();
    assert_recorded_once(&repo.store(), &second);
    repo.store().assert_sound();
}

// REQ-STORE-007, REQ-INST-005: a writer that hangs would make every later command hang too (ARCHITECTURE §5.1: "wait a
// bounded time").
#[test]
fn a_lock_that_stays_busy_ends_in_a_message() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    repo.register(&[
        "import",
        &transcript(&repo, "run_1").save(&sandbox.path("1.jsonl")),
    ])
    .ok();
    let before = repo.store().picture();
    let lock = File::options()
        .write(true)
        .open(repo.register_dir().join("lock"))
        .expect("the lock file");
    lock.lock().expect("the lock is free");
    let file = transcript(&repo, "run_2").save(&sandbox.path("2.jsonl"));
    repo.register(&["import", &file]).refused(2);
    before.assert_same(&repo.store().picture());
    drop(lock);
    repo.register(&["import", &file]).ok();
    repo.store().assert_sound();
}

// --------------------------------------------------------------------------------------------------- killed writers

/// Kills a program. With `group` everything that it started dies with it, as when a machine is turned off; without,
/// a Git that it started goes on alone.
fn kill(program: &mut Started, group: bool) {
    if group {
        let target = format!("-{}", program.id());
        // An error only says that the group has ended already.
        let sent = std::process::Command::new("/bin/sh")
            .envs([e2e::ceiling()])
            .args(["-c", "kill -KILL -- \"$1\" 2>/dev/null", "sh", &target])
            .status();
        drop(sent);
    }
    program.kill();
}

/// Starts `gitregister` in a process group of its own.
fn start_in_a_group(repo: &Repo, args: &[&str]) -> Started {
    use std::os::unix::process::CommandExt;
    let mut command = repo.env.register_command(&repo.dir, args);
    command.process_group(0);
    Started::new(command, b"")
}

/// How long one import takes here and now: the shortest of three.
fn time_of_an_import(sandbox: &Sandbox, repo: &Repo) -> Duration {
    (0..3)
        .map(|n| {
            let file = transcript(repo, &format!("timing_{n}")).save(&sandbox.path("timing.jsonl"));
            let start = Instant::now();
            repo.register(&["import", &file]).ok();
            start.elapsed()
        })
        .min()
        .expect("three runs")
}

// REQ-STORE-007: a machine that is turned off, or an agent that is killed, would leave a register that no command can use,
// or a session that is recorded twice or never.
#[test]
fn an_import_killed_at_twenty_moments_is_completed_by_the_next() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let before = repo.picture();
    let whole = time_of_an_import(&sandbox, &repo);
    let store = repo.store();
    let mut killed = 0;
    for n in 0..20u32 {
        let transcript = transcript(&repo, &format!("run_{n}"));
        let file = transcript.save(&sandbox.path("t.jsonl"));
        let mut writer = start_in_a_group(&repo, &["import", &file]);
        // Moments that are spread over the whole run. This chooses the moment of the kill and waits for nothing.
        std::thread::sleep(whole * n / 20);
        kill(&mut writer, n % 2 == 1);
        if writer.wait().status.is_none() {
            killed += 1;
        }
        store.assert_readable();
        repo.register(&["status"]).ok();
        repo.register(&["import", &file]).ok();
        assert_recorded_once(&store, &transcript);
    }
    // Once is enough: what no writer removes is still there now.
    assert_sound_after_a_write(&sandbox, &repo, "after");
    // The first is killed as soon as it is started, so this holds on any machine.
    assert!(killed > 0, "no writer was killed: the test showed nothing");
    before.assert_same(&repo.picture());
}

// REQ-STORE-007, REQ-CAPTURE-005: a kill while a session grows would lose its newest state or bring back an old one.
#[test]
fn a_growing_session_survives_twenty_kills() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let whole = time_of_an_import(&sandbox, &repo);
    let store = repo.store();
    let path = sandbox.path("t.jsonl");
    let mut state = transcript(&repo, "run_1");
    repo.register(&["import", &state.save(&path)]).ok();
    for n in 0..20u32 {
        let earlier = state.text();
        state = state.response(&format!("Answer {n}"));
        let file = state.save(&path);
        let mut writer = start_in_a_group(&repo, &["import", &file]);
        std::thread::sleep(whole * (19 - n) / 20);
        kill(&mut writer, n % 2 == 0);
        writer.wait();
        store.assert_readable();
        // What the session's ref holds at this moment is one of the two states, whole.
        for snapshot in store.snapshots("my-agent:run_1") {
            assert!(
                [&earlier, &state.text()].contains(&&snapshot.text()),
                "a state that never was"
            );
        }
        repo.register(&["import", &file]).ok();
        assert_eq!(store.snapshot("my-agent:run_1").text(), state.text());
        assert_eq!(
            store.entries("my-agent:run_1").len(),
            n as usize + 2,
            "one entry for each state"
        );
    }
    assert_sound_after_a_write(&sandbox, &repo, "after");
}

/// What the stand-in for Git does at the call at which the writer is to die.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// The writer dies, and this Git never runs.
    Before,
    /// The writer dies, and this Git runs all the same, with what it was given so far.
    While,
    /// This Git runs to its end, and then the writer dies.
    After,
}

/// Puts a `git` in front of the real one that kills the program which called it at the call number `at`.
fn killing_git(sandbox: &Sandbox, at: usize, step: Step) -> String {
    let dir = sandbox.path("killing");
    std::fs::create_dir_all(&dir).unwrap();
    let caller = std::env::var_os("PATH").expect("the caller has a PATH");
    let real = std::env::split_paths(&caller)
        .map(|dir| dir.join("git"))
        .find(|path| path.is_file())
        .expect("Git is on PATH");
    let calls = dir.join("calls");
    std::fs::write(&calls, "").unwrap();
    let (real, calls) = (text(&real), text(&calls));
    let at_the_call = match step {
        Step::Before => "kill -KILL $PPID; exit 1".to_string(),
        Step::While => format!("kill -KILL $PPID; exec '{real}' \"$@\""),
        Step::After => format!("'{real}' \"$@\"; kill -KILL $PPID; exit 1"),
    };
    let script = format!(
        "#!/bin/sh\necho x >>'{calls}'\nn=0\nwhile read -r _; do n=$((n+1)); done <'{calls}'\nif [ $n -eq {at} ]; then {at_the_call}; fi\nexec '{real}' \"$@\"\n"
    );
    std::fs::write(dir.join("git"), script).unwrap();
    make_executable(&dir.join("git"));
    let paths = [dir].into_iter().chain(std::env::split_paths(&caller));
    std::env::join_paths(paths).unwrap().into_string().unwrap()
}

fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Kills an import at its first call of Git, then one at its second, and so on until one gets through, and checks
/// after each what is left and that the same command then completes the work.
fn killed_at_each_call_of_git(step: Step) {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let before = repo.picture();
    let store = repo.store();
    let mut state = transcript(&repo, "run_1");
    repo.register(&["import", &state.save(&sandbox.path("t.jsonl"))])
        .ok();
    let mut calls = 0;
    loop {
        calls += 1;
        assert!(calls < 100, "an import calls Git a hundred times");
        state = state.response(&format!("Answer {calls}"));
        let file = state.save(&sandbox.path("t.jsonl"));
        let path = killing_git(&sandbox, calls, step);
        let run = repo
            .env
            .register_with(&repo.dir, &["import", &file], &[("PATH", &path)]);
        run.assert_no_panic();
        store.assert_readable();
        repo.register(&["status"]).ok();
        repo.register(&["import", &file]).ok();
        assert_eq!(
            store.snapshot("my-agent:run_1").text(),
            state.text(),
            "killed at call {calls}"
        );
        assert_eq!(
            store.entries("my-agent:run_1").len(),
            calls + 1,
            "killed at call {calls}"
        );
        assert_sound_after_a_write(&sandbox, &repo, &format!("after_{calls}"));
        if run.status == Some(0) {
            break;
        }
        assert_eq!(
            run.status,
            None,
            "the writer was not killed\n{}",
            run.describe()
        );
    }
    assert!(calls > 3, "an import calls Git only {} times", calls - 1);
    before.assert_same(&repo.picture());
}

// REQ-STORE-007: a writer that dies between two steps would leave work that nobody completes.
#[test]
fn a_writer_that_dies_before_each_step_is_completed() {
    killed_at_each_call_of_git(Step::Before);
}

// REQ-STORE-007: a Git that outlives the program which started it would work against the next writer (DECISIONS D31).
#[test]
fn a_writer_whose_git_goes_on_alone_is_completed() {
    killed_at_each_call_of_git(Step::While);
}

// REQ-STORE-007: a step that was done, and that nobody knows of, would be done twice.
#[test]
fn a_writer_that_dies_after_each_step_is_completed() {
    killed_at_each_call_of_git(Step::After);
}

// REQ-STORE-007, REQ-STORE-001: an `init` that was interrupted would leave a half made store that no command accepts.
#[test]
fn an_init_killed_at_ten_moments_is_completed_by_the_next() {
    let sandbox = Sandbox::new();
    let timing = sandbox.repo("timing");
    let start = Instant::now();
    timing.register(&["init"]).ok();
    let whole = start.elapsed();
    for n in 0..10u32 {
        let repo = sandbox.repo(&format!("code_{n}"));
        let mut writer = start_in_a_group(&repo, &["init"]);
        std::thread::sleep(whole * n / 10);
        kill(&mut writer, true);
        writer.wait();
        repo.register(&["status"]).ok();
        repo.register(&["init"]).ok();
        let transcript = transcript(&repo, "run_1");
        repo.register(&["import", &transcript.save(&sandbox.path("t.jsonl"))])
            .ok();
        assert_recorded_once(&repo.store(), &transcript);
        repo.store().assert_sound();
    }
}

// ------------------------------------------------------------------------------------------------------- leftovers

/// Kills an import right after the call of Git that writes its temporary refs, and returns their names.
fn leave_temporary_refs(sandbox: &Sandbox, repo: &Repo) -> Vec<String> {
    let file = transcript(repo, "run_1")
        .response("More")
        .save(&sandbox.path("killed.jsonl"));
    for call in 1..100 {
        let path = killing_git(sandbox, call, Step::After);
        repo.env
            .register_with(&repo.dir, &["import", &file], &[("PATH", &path)]);
        let names = repo.store().leftovers();
        if !names.is_empty() {
            assert!(
                names
                    .iter()
                    .all(|name| name.starts_with("refs/register/tmp/")),
                "{names:?}"
            );
            return names;
        }
    }
    panic!("no killed import left a temporary ref");
}

/// Plants everything else that ARCHITECTURE §5.1 ("Leftovers") says a killed writer can leave, and returns the names.
fn plant_leftovers(store: &Store) -> Vec<String> {
    let earlier = store.leftovers().len();
    let session = session_id("my-agent:run_1");
    let files = [
        "refs/register/ledger.lock".to_string(),
        format!("refs/register/sessions/{}/{session}.lock", &session[..2]),
        "refs/register/remotes/origin/ledger.lock".to_string(),
        "packed-refs.lock".to_string(),
        "packed-refs.new".to_string(),
        "objects/pack/tmp_pack_AbCdEf".to_string(),
        "objects/pack/tmp_idx_AbCdEf".to_string(),
        "objects/ab/tmp_obj_AbCdEf".to_string(),
        "fast_import_crash_4242".to_string(),
    ];
    for name in &files {
        let path = store.path.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "left behind").unwrap();
    }
    // The content by which a `.keep` file of `git fast-import` is known.
    let keep = format!("objects/pack/pack-{}.keep", "a".repeat(40));
    std::fs::write(store.path.join(&keep), "fast-import").unwrap();
    let names = store.leftovers();
    assert_eq!(names.len(), earlier + files.len() + 1, "{names:?}");
    names
}

// REQ-STORE-007: what a killed writer left would stop every later one ("Unable to create …/ledger.lock"), or fill the disk;
// or a file that a person put there would be removed.
#[test]
fn leftovers_are_gone_after_the_next_write_and_foreign_files_stay() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let store = repo.store();
    repo.register(&[
        "import",
        &transcript(&repo, "run_1").save(&sandbox.path("1.jsonl")),
    ])
    .ok();
    leave_temporary_refs(&sandbox, &repo);
    plant_leftovers(&store);
    let foreign = store
        .path
        .join(format!("objects/pack/pack-{}.keep", "b".repeat(40)));
    std::fs::write(&foreign, "kept by the backup program\n").unwrap();
    // Looking removes nothing.
    let names = store.leftovers();
    repo.register(&["status"]).ok();
    let doctor = repo.register(&["doctor", "--json"]);
    doctor.assert_no_panic();
    assert_eq!(store.leftovers(), names);
    let noticed = doctor.json().at("checks").items().iter().any(|check| {
        check.at("result").text() != "ok"
            && check.get("check") == Some(&Json::Text("leftovers".to_string()))
    });
    assert!(
        noticed,
        "doctor does not speak of them\n{}",
        doctor.describe()
    );

    let second = transcript(&repo, "run_2");
    repo.register(&["import", &second.save(&sandbox.path("2.jsonl"))])
        .ok();
    assert_eq!(store.leftovers(), Vec::<String>::new());
    assert_eq!(
        std::fs::read_to_string(&foreign).unwrap(),
        "kept by the backup program\n"
    );
    assert_recorded_once(&store, &second);
    store.assert_sound();
}

// REQ-STORE-007: half of what a killed Git leaves (one ref moved and the other not, DECISIONS D29) would be taken for done.
#[test]
fn the_missing_half_of_a_capture_is_written_by_the_next() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let store = repo.store();
    let first = transcript(&repo, "run_1");
    let file = first.save(&sandbox.path("t.jsonl"));
    repo.register(&["import", &file]).ok();
    let refs = store.refs();
    let session_ref = refs
        .keys()
        .find(|name| name.contains("/sessions/"))
        .unwrap()
        .clone();
    // The entry without its content.
    store.git(&["update-ref", "-d", &session_ref]);
    repo.register(&["status"]).ok();
    repo.register(&["import", &file]).ok();
    assert_recorded_once(&store, &first);
    store.assert_sound();
    // The content without its entry.
    store.git(&["update-ref", "-d", "refs/register/ledger"]);
    store.assert_readable();
    repo.register(&["status"]).ok();
    repo.register(&["import", &file]).ok();
    assert_recorded_once(&store, &first);
    store.assert_sound();
}
