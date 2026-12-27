//! ARCHITECTURE §5.1, "A drain ends", with real Git, real hooks and the drains that they start in the background.
//!
//! **Timing.** Each command has the bound of the harness, two minutes, and so has each wait for the background. That is a
//! backstop, and says nothing about whether a drain ends: a program from outside cannot count its rounds. The tests that count
//! are in `crates/cli/tests/cli/drain/ends.rs`.

use std::io::Write;

use e2e::{Agent, Repo, Sandbox, eventually, next_second, text};

/// Waits until no drain of the hooks is at work and so many events are left, which wait for a session.
#[track_caller]
fn settled(repo: &Repo, left: u64) {
    let describe = || format!("{} events wait", repo.waiting());
    eventually(
        &format!("only {left} events wait"),
        || (repo.waiting() == left).then_some(()),
        describe,
    );
}

/// The agent says 34 MiB, more than half of what a round has room for.
fn say_much(agent: &Agent, dir: &str) {
    let words = "a word, ".repeat(8000);
    let line = format!(
        r#"{{"type":"user","uuid":"much","sessionId":"{}","cwd":"{dir}","version":"2.1.356","timestamp":"{}","message":{{"role":"user","content":"{words}"}}}}"#,
        agent.native,
        e2e::rfc3339(e2e::now_ms()),
    );
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&agent.transcript)
        .unwrap();
    for _ in 0..34 * 1024 * 1024 / line.len() {
        writeln!(file, "{line}").unwrap();
    }
}

/// Whether the ledger links the commit to the agent's session. It asks no command, because that drains.
fn is_linked(repo: &Repo, commit: &str, agent: &Agent) -> bool {
    let links = repo.store().records("links");
    let of = [commit.to_string(), agent.key()];
    let mut links = links.iter();
    links.any(|(_, link)| ["commit", "session"].map(|key| link.at(key).text()) == of)
}

/// Waits until the drains that are at work have linked the commit, and then until the last of them has given the lock back. No
/// command helps them. The number of events that wait says neither: a commit is counted before it is linked and while it waits
/// for a session.
#[track_caller]
fn linked_in_the_background(repo: &Repo, commit: &str, agent: &Agent) {
    let describe = || format!("{} events wait", repo.waiting());
    eventually(
        "the commit is linked",
        || is_linked(repo, commit, agent).then_some(()),
        describe,
    );
    let lock = std::fs::File::open(repo.register_dir().join("lock")).unwrap();
    let is_free = || lock.try_lock().is_ok().then_some(());
    eventually("the drain ends", is_free, describe);
}

// REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-LINK-008, REQ-NFR-004: nothing fails here, and a commit of an agent in a second
// worktree made the drain of its hook go round without end. It kept the lock, so that `sessions` never answered and no later
// commit was linked.
#[test]
fn a_commit_in_a_second_worktree_is_linked_and_commands_answer() {
    let sandbox = Sandbox::with_agents();
    let main = sandbox.repo("code");
    main.register(&["init"]).ok();
    let side = sandbox.worktree(&main, "side");

    // An idle session, for which the commit of a person will wait, and a large one, which makes a commit.
    let mut idle = Agent::claude(&sandbox, &main.dir, 1);
    idle.prompt("Wait a while");
    idle.event("SessionStart");
    idle.event("Stop");
    let mut large = Agent::claude(&sandbox, &main.dir, 2);
    large.prompt("Begin");
    say_much(&large, text(&main.dir));
    large.event("SessionStart");
    // Nobody drains for the start of a session.
    main.register(&["sessions"]).ok();
    settled(&main, 0);
    next_second();
    main.write("a.txt", "a\n");
    main.git(&["add", "a.txt"]);
    let first = large.commit(&main, "The first of the agent");
    next_second();
    large.prompt("Go on");
    idle.prompt("Still there");
    idle.event("Stop");
    main.register(&["sessions"]).ok();
    settled(&main, 0);
    assert!(is_linked(&main, &first, &large));

    next_second();
    main.write("b.txt", "b\n");
    main.commit_by_hand(&["b.txt"], "By a person");
    settled(&main, 1);

    // Another session begins in the second worktree, and there the large one makes its next commit.
    let mut other = Agent::claude(&sandbox, &side.dir, 3);
    other.prompt("Begin beside it");
    other.event("SessionStart");
    next_second();
    large.prompt("And now beside it");
    side.write("c.txt", "c\n");
    side.git(&["add", "c.txt"]);
    side.git_as(&large.variables(), &["commit", "-q", "-m", "The second"])
        .ok();
    let second = side.head();

    // The hook's drain is at work, and each command waits for it or does the work itself. None waits longer than ten seconds, and
    // an unoptimised build on a busy machine reads the large transcript for longer than all three wait.
    main.register(&["sessions"]).ok();
    for _ in 0..2 {
        main.register(&["drain"]).ok();
    }
    linked_in_the_background(&main, &second, &large);
    main.store().assert_sound();
}
