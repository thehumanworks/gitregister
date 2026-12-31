//! ARCHITECTURE §5.10: which commits `git register scan` links, to which sessions, and beside what the hooks and people did.
//! Which sessions it takes is in `scan.rs`.
//!
//! The two are told apart by the evidence `scan` (ARCHITECTURE §5.2). A commit that no hook saw is made with the hooks
//! switched off.

use std::time::{Duration, Instant};

use e2e::scan::{DAY, DAYS, HOUR, assert_nowhere, in_each_sandbox, leave_edit, past_work, sandbox};
use e2e::{
    Agent, Format, Program, Repo, Run, Sandbox, Started, eventually, next_second, session_id, text,
};

/// The evidence of a commit that a session made with one file that it had edited.
fn made(agent: &Agent) -> String {
    format!("{} agent files:1 scan tool-commit", agent.key())
}

fn assisted(agent: &Agent, files: u32) -> String {
    format!("{} assisted files:{files} scan", agent.key())
}

fn amended(agent: &Agent) -> String {
    format!("{} rewritten rewrite:amend", agent.key())
}

const NONE: [String; 0] = [];

/// Checks the origin of the one `rewritten` link of a commit.
#[track_caller]
fn assert_origin(repo: &Repo, commit: &str, origin: &str) {
    let links = repo.store().records("links");
    let origins: Vec<&str> = links
        .iter()
        .filter(|(_, link)| link.at("commit").text() == commit)
        .filter(|(_, link)| link.at("kind").text() == "rewritten")
        .map(|(_, link)| link.at("origin").text())
        .collect();
    assert_eq!(origins, [origin], "the origins of {commit}");
}

/// A session at the time of the clock that edits a file, begun in a second of its own.
fn at_work(sandbox: &Sandbox, program: Program, repo: &Repo, n: u32, file: &str) -> Agent {
    next_second();
    let mut agent = Agent::new(sandbox, program, &repo.dir, n);
    agent.prompt(&format!("Please write {file}"));
    agent.edit(&repo.dir.join(file), &format!("written by session {n}\n"));
    repo.git(&["add", "--", file]);
    agent
}

/// Holds the lock of the register, as a command at work does, so that no drain can do anything.
fn hold_the_lock(repo: &Repo) -> std::fs::File {
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(repo.register_dir().join("lock"))
        .unwrap();
    lock.lock().unwrap();
    lock
}

/// Loses every event that waits, as a full disk or a cleaned directory does. Nobody may drain meanwhile.
fn lose_the_events(repo: &Repo) -> usize {
    let mut lost = 0;
    for entry in std::fs::read_dir(repo.register_dir().join("events")).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            std::fs::remove_file(path).unwrap();
            lost += 1;
        }
    }
    lost
}

// ---------------------------------------------------------------------------------------------- what the hooks missed

// REQ-CAPTURE-007, REQ-CAPTURE-001, REQ-CAPTURE-002: a session after `init` whose agent had no hooks, and a commit of which nobody
// told, would stay unknown. No `--since` is needed for them.
#[test]
fn a_plain_scan_finds_what_no_hook_told_of() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        repo.register(&["init"]).ok();
        for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
            let mut agent = at_work(sandbox, program, &repo, n, &format!("{n}.txt"));
            agent.git_unseen(&repo, &["commit", "-m", "Add a part"]);
            let commit = repo.head();
            assert_eq!(repo.waiting(), 0);
            next_second();
            agent.edit(&repo.dir.join("left.txt"), &format!("left by {n}\n"));
            next_second();
            repo.git(&["add", "left.txt"]);
            repo.git_as(
                &[],
                &[
                    "-c",
                    "core.hooksPath=/dev/null",
                    "commit",
                    "-q",
                    "-m",
                    "By a person",
                ],
            )
            .ok();
            let by_hand = repo.head();
            let found = repo.scan(&[]);
            assert_eq!(found.at("sessions.captured").number(), 1);
            assert_eq!(found.at("links").number(), 2);
            assert_eq!(repo.link_records(&commit), [made(&agent)]);
            assert_eq!(repo.link_records(&by_hand), [assisted(&agent, 1)]);
        }
        repo.store().assert_sound();
    });
}

// REQ-CAPTURE-007, REQ-CAPTURE-008, REQ-LINEAGE-001: the event of an amend is lost, and the new commit would have lost its session for
// good. ARCHITECTURE §5.10: "its pair is handled as a `rewrite` event with `amend` is".
#[test]
fn an_amend_whose_event_was_lost_gets_its_link_back() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        repo.register(&["init"]).ok();
        let mut agent = at_work(sandbox, Program::ClaudeCode, &repo, 1, "a.txt");
        agent.event("SessionStart");
        let old = agent.commit(&repo, "By the agent");
        agent.end();
        let by_hooks = format!("{} agent env:claude-code files:1 tool-commit", agent.key());
        repo.assert_links(&old, std::slice::from_ref(&by_hooks));

        next_second();
        let lock = hold_the_lock(&repo);
        repo.git_as(&[], &["commit", "-q", "--amend", "-m", "Better words"])
            .ok();
        let new = repo.head();
        assert_eq!(lose_the_events(&repo), 2, "a commit and a rewrite");
        drop(lock);
        assert_eq!(repo.links(&new), NONE);

        let found = repo.scan(&[]);
        assert_eq!(found.at("commits.rewritten").number(), 1);
        assert_eq!(found.at("sessions.unchanged").number(), 1);
        assert_eq!(
            repo.link_records(&new),
            [assisted(&agent, 1), amended(&agent)]
        );
        assert_origin(&repo, &new, &old);
        assert_eq!(repo.link_records(&old), [by_hooks]);
        let head = repo.store().ledger_head();
        assert_eq!(repo.scan(&[]).at("links").number(), 0);
        assert_eq!(repo.store().ledger_head(), head);
        repo.store().assert_sound();
    });
}

// REQ-CAPTURE-007, REQ-LINEAGE-001: the same for the past, where nobody ever told of anything: the commit that was amended has gone, and
// with it the only shell call that names it. Two amends make a chain.
#[test]
fn amends_of_the_past_pass_the_link_on() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        let (agent, _) = past_work(sandbox, Program::Codex, &repo, 1, DAY, "a.txt");
        repo.git_dated(DAY + HOUR, &["commit", "-q", "--amend", "-m", "Second"]);
        let second = repo.head();
        repo.git_dated(DAY + 2 * HOUR, &["commit", "-q", "--amend", "-m", "Third"]);
        let third = repo.head();
        repo.register(&["init"]).ok();
        let found = repo.scan(&["--since", "2026-01-10"]);
        assert_eq!(found.at("commits.rewritten").number(), 2);
        let shown = repo.links(&third);
        assert_eq!(shown, [assisted(&agent, 1), amended(&agent)]);
        assert_origin(&repo, &third, &second);
        repo.store().assert_sound();
    });
}

// REQ-LINK-007, REQ-LINK-008: a cherry-pick or a revert that the agent made is a commit that it made.
#[test]
fn a_pick_and_a_revert_of_the_agent_are_linked() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        repo.git(&["checkout", "-q", "-b", "topic"]);
        repo.write("topic.txt", "by a person\n");
        let source = repo.commit_at(DAY - DAYS, &["topic.txt"], "On a branch");
        repo.git(&["checkout", "-q", "main"]);
        repo.write("main.txt", "main went on\n");
        repo.commit_at(DAY - DAYS, &["main.txt"], "On main");
        let mut agent = Agent::past(sandbox, Program::ClaudeCode, &repo.dir, 1, DAY);
        agent.prompt("Take the commit of the branch, and take it back");
        agent.at(DAY + 100);
        agent.git_unseen(&repo, &["cherry-pick", &source]);
        let picked = repo.head();
        agent.at(DAY + 200);
        agent.git_unseen(&repo, &["revert", "--no-edit", "HEAD"]);
        let reverted = repo.head();
        agent.set_modified(DAY + 202);
        repo.register(&["init"]).ok();
        let found = repo.scan(&["--since", "2026-01-10"]);
        assert_eq!(found.at("commits.looked").number(), 2);
        let expected = [format!("{} agent scan tool-commit", agent.key())];
        assert_eq!(repo.links(&picked), expected);
        assert_eq!(repo.links(&reverted), expected);
        assert_eq!(repo.links(&source), NONE);
    });
}

// REQ-CAPTURE-007, REQ-LINK-007: a rebase puts other commits in the place of those that were made here. The reflog has them as steps of the
// rebase, so a scan does not say who made them, and says how many it could not follow.
#[test]
fn commits_that_a_rebase_replaced_are_counted_as_unreachable() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        repo.git(&["checkout", "-q", "-b", "topic"]);
        let (_, first) = past_work(sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
        let (_, second) = past_work(sandbox, Program::Codex, &repo, 2, DAY + HOUR, "b.txt");
        repo.git(&["checkout", "-q", "main"]);
        repo.write("main.txt", "main went on\n");
        repo.commit_at(DAY + 2 * HOUR, &["main.txt"], "On main");
        repo.git(&["checkout", "-q", "topic"]);
        repo.git_dated(DAY + 3 * HOUR, &["rebase", "-q", "main"]);
        repo.register(&["init"]).ok();
        let found = repo.scan(&["--since", "2026-01-10"]);
        assert_eq!(found.at("sessions.captured").number(), 2);
        assert_eq!(found.at("commits.unreachable").number(), 2);
        assert_eq!(found.at("commits.looked").number(), 1);
        assert_eq!(repo.link_records(&first), NONE);
        assert_eq!(repo.link_records(&second), NONE);
        repo.store().assert_sound();
    });
}

// REQ-LINK-007, REQ-LINK-006: a person squashes the branch of an agent. The one commit has the files of the session, and that is all that
// can be said of it.
#[test]
fn a_squash_merge_is_assisted_by_the_session_of_the_branch() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    repo.git(&["checkout", "-q", "-b", "topic"]);
    let mut agent = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 1, DAY);
    agent.prompt("Write two files");
    for (n, file) in [(1, "a.txt"), (2, "b.txt")] {
        agent.at(DAY + n * 100);
        agent.edit(&repo.dir.join(file), "by the agent\n");
        repo.git(&["add", file]);
        agent.at(DAY + n * 100 + 10);
        agent.git_unseen(&repo, &["commit", "-m", "A part"]);
    }
    agent.set_modified(DAY + 300);
    repo.git(&["checkout", "-q", "main"]);
    repo.git_dated(DAY + HOUR, &["merge", "-q", "--squash", "topic"]);
    repo.git_dated(DAY + HOUR, &["commit", "-q", "-m", "Both parts"]);
    let squash = repo.head();
    repo.register(&["init"]).ok();
    repo.scan(&["--since", "2026-01-10"]);
    assert_eq!(repo.links(&squash), [assisted(&agent, 2)]);
}

// REQ-CAPTURE-007: a repository without a commit has no reflog, and a scan would end with an error of Git.
#[test]
fn a_repository_without_a_commit() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.empty_repo("code", Format::Sha1);
        let mut agent = Agent::past(sandbox, Program::ClaudeCode, &repo.dir, 1, DAY);
        agent.prompt("Begin something new");
        repo.register(&["init"]).ok();
        let found = repo.scan(&["--since", "all"]);
        assert_eq!(found.at("sessions.captured").number(), 1);
        assert_eq!(found.at("commits.looked").number(), 0);
        assert_eq!(repo.session_keys(), [agent.key()]);
    });
}

// ---------------------------------------------------------------------------------------------- only on evidence

// REQ-LINK-007: somebody else's commit would be linked to a session here, because both changed the same file. Also when somebody amends it
// here: then the new commit was made here, and the fetched one still was not.
#[test]
fn a_commit_that_was_fetched_is_never_linked() {
    in_each_sandbox(|sandbox| {
        let remote = sandbox.repo("remote");
        let repo = sandbox.clone_of(&remote, "code", &[]);
        let mut agent = Agent::past(sandbox, Program::ClaudeCode, &repo.dir, 1, DAY);
        agent.prompt("Change the readme");
        leave_edit(&mut agent, &repo, DAY + 10, "readme.txt");
        // The person throws it away and takes what a colleague did.
        repo.git(&["checkout", "-q", "--", "readme.txt"]);
        remote.write("readme.txt", "by a colleague\n");
        let fetched = remote.commit_at(DAY + HOUR, &["readme.txt"], "By a colleague");
        repo.git_dated(DAY + 2 * HOUR, &["pull", "-q", "--ff-only"]);
        assert_eq!(repo.head(), fetched);
        repo.register(&["init"]).ok();
        let found = repo.scan(&["--since", "2026-01-10"]);
        assert_eq!(found.at("sessions.captured").number(), 1);
        assert_eq!(found.at("commits.looked").number(), 0);
        assert_eq!(repo.link_records(&fetched), NONE);

        repo.git_dated(
            DAY + 3 * HOUR,
            &["commit", "-q", "--amend", "-m", "My words"],
        );
        repo.scan(&["--since", "2026-01-10"]);
        assert_eq!(repo.link_records(&fetched), NONE);
    });
}

// REQ-LINK-007: "never linked because an agent session is merely open in the same repository, is running a command that is not a Git
// command while someone else commits".
#[test]
fn a_session_that_did_nothing_for_a_commit_is_not_linked() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = Agent::past(&sandbox, program, &repo.dir, n, DAY);
        agent.prompt("Run the tests");
        let call = agent.open_call(&repo.dir, "make test");
        agent.at(DAY + 2 * HOUR);
        agent.close_call(call, "all is well");
        agent.set_modified(DAY + 2 * HOUR);
    }
    repo.write("a.txt", "by a person\n");
    let commit = repo.commit_at(DAY + HOUR, &["a.txt"], "By a person");
    repo.register(&["init"]).ok();
    let found = repo.scan(&["--since", "2026-01-10"]);
    assert_eq!(found.at("sessions.captured").number(), 2);
    assert_eq!(found.at("commits.looked").number(), 1);
    assert_eq!(repo.links(&commit), NONE);
}

// REQ-LINK-008: "two sessions that run at the same time are told apart": both ran `git commit` in the second of the commit, and only the
// output of one has its ID.
#[test]
fn two_sessions_that_commit_at_once_are_told_apart() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let mut second = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 2, DAY);
    second.prompt("Commit as well");
    second.at(DAY + 15);
    let call = second.open_call(&repo.dir, "git commit -m 'Mine'");
    let (first, commit) = past_work(&sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
    second.at(DAY + 25);
    second.close_call(call, "nothing to commit, working tree clean");
    second.set_modified(DAY + 25);
    repo.register(&["init"]).ok();
    repo.scan(&["--since", "2026-01-10"]);
    assert_eq!(repo.links(&commit), [made(&first)]);
    assert_eq!(repo.session_keys(), [first.key(), second.key()]);
}

// REQ-LINK-007, packet M3-7b decision 6: a session whose last entry is more than 30 days before a commit is no candidate for it.
#[test]
fn a_session_counts_for_thirty_days() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let mut agent = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 1, DAY);
    agent.prompt("Leave two files");
    leave_edit(&mut agent, &repo, DAY, "early.txt");
    leave_edit(&mut agent, &repo, DAY, "late.txt");
    let early = repo.commit_at(DAY + 29 * DAYS, &["early.txt"], "In time");
    let late = repo.commit_at(DAY + 31 * DAYS, &["late.txt"], "Too late");
    repo.register(&["init"]).ok();
    repo.scan(&["--since", "2026-01-10"]);
    assert_eq!(repo.links(&early), [assisted(&agent, 1)]);
    assert_eq!(repo.links(&late), NONE);
}

// ---------------------------------------------------------------------------------------------- beside hooks and people

/// An idle session that worked here before any commit, and then a session without hooks whose commit waits in the queue for
/// the idle one. The hook of the commit ran, and no marker names a session. Returns both sessions and the commit.
fn waiting_commit(sandbox: &Sandbox, repo: &Repo, git: &[&str]) -> (Agent, Agent, String) {
    repo.register(&["init"]).ok();
    let mut idle = Agent::claude(sandbox, &repo.dir, 1);
    idle.prompt("Hold on");
    // It worked here, so it can have made a commit.
    let call = idle.open_call(&repo.dir, "ls");
    idle.close_call(call, "readme.txt");
    idle.event("SessionStart");
    idle.event("Stop");
    repo.settle();

    let mut agent = at_work(sandbox, Program::Codex, repo, 2, "a.txt");
    let call = agent.open_call(&repo.dir, &format!("git {}", git.join(" ")));
    let run = repo.git_as(&[], git);
    run.ok();
    agent.close_call(call, &run.out());
    let commit = repo.head();
    next_second();
    agent.response("Done.");
    repo.register(&["sessions"]).ok();
    assert_eq!(repo.waiting(), 1, "{}", repo.state_of_the_register());
    assert_eq!(repo.link_records(&commit), NONE);
    (idle, agent, commit)
}

/// Checks that one line of a scan's text says that one commit waits, and to scan again.
#[track_caller]
fn assert_says_that_one_waits(repo: &Repo, run: &Run) {
    let said = run.out();
    let lines: Vec<&str> = said.lines().filter(|line| line.contains("wait")).collect();
    assert!(
        lines.len() == 1 && lines[0].contains('1') && said.contains("again"),
        "a commit waits, and no line says so\n{}\n{}",
        run.describe(),
        repo.state_of_the_register()
    );
}

// REQ-CAPTURE-007, REQ-LINK-008, packet M3-7b decisions 4 and 18: the commit of a session without hooks waits in the queue for an idle
// session, and would have no link for a day. The first scan finds it.
#[test]
fn a_commit_that_waits_for_another_session_is_linked_by_the_first_scan() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        let (mut idle, agent, commit) = waiting_commit(sandbox, &repo, &["commit", "-m", "Loud"]);
        let run = repo.register(&["scan"]);
        run.ok();
        let links = repo.link_records(&commit);
        assert_eq!(links, [made(&agent)], "{}", run.describe());
        assert_eq!(repo.waiting(), 1, "the event is the drain's");
        // The idle session ends, and the hooks' own decision takes nothing away and adds no other session.
        idle.end();
        repo.settle();
        assert_eq!(repo.links(&commit), [made(&agent)]);
        repo.register(&["scan"]).ok().hides("wait");
        repo.store().assert_sound();
    });
}

// REQ-CAPTURE-007, packet M3-7b decision 12 and the architect's decision of 2026-12-28 on it: the line counts the commits for which this
// scan held something back. Another scan brings nothing for a commit that got its link, also while its event waits in the queue.
#[test]
fn only_a_commit_without_its_link_is_said_to_wait() {
    in_each_sandbox(|sandbox| {
        for (name, git, is_held_back) in [
            ("quiet", &["commit", "-q", "-m", "Quiet"][..], true),
            ("loud", &["commit", "-m", "Loud"], false),
        ] {
            let repo = sandbox.repo(name);
            let (_, agent, commit) = waiting_commit(sandbox, &repo, git);
            let run = repo.register(&["scan"]);
            run.ok();
            // For the drain both wait.
            assert_eq!(repo.waiting(), 1, "{name}");
            if is_held_back {
                assert_eq!(repo.link_records(&commit), [assisted(&agent, 1)]);
                assert_says_that_one_waits(&repo, &run);
            } else {
                assert_eq!(repo.link_records(&commit), [made(&agent)]);
                run.hides("wait");
            }
        }
    });
}

// REQ-CAPTURE-007, REQ-LINK-008, packet M3-7b decision 12, ARCHITECTURE §5.2 "Decided again": a commit that printed nothing can be that of
// the idle session, whose transcript stops before it. A scan would name the wrong session, or would not say that the answer is to come.
#[test]
fn a_quiet_commit_waits_until_the_other_session_has_spoken() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        let (mut idle, agent, commit) =
            waiting_commit(sandbox, &repo, &["commit", "-q", "-m", "Quiet"]);
        let run = repo.register(&["scan"]);
        assert_says_that_one_waits(&repo, run.ok());
        assert_eq!(repo.link_records(&commit), [assisted(&agent, 1)]);
        // The other one goes on, and it was not the one that committed.
        idle.end();
        repo.settle();
        repo.register(&["scan"]).ok().hides("wait");
        assert_eq!(
            repo.links(&commit),
            [made(&agent), assisted(&agent, 1)],
            "{}",
            repo.state_of_the_register()
        );
    });
}

// REQ-LINK-009: "records a void, which withdraws every link between the two that gitregister observes, now or later": the next scan would
// bring back a link that a person had withdrawn.
#[test]
fn a_link_that_a_person_withdrew_stays_withdrawn() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        let (agent, commit) = past_work(sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
        let (other, by_other) = past_work(sandbox, Program::Codex, &repo, 2, DAY + HOUR, "b.txt");
        repo.git_dated(
            DAY + 2 * HOUR,
            &["commit", "-q", "--amend", "-m", "Amended"],
        );
        let new = repo.head();
        repo.register(&["init"]).ok();
        // One pair is withdrawn before anything was found, one after.
        repo.register(&["unlink", &new, &other.key()]).ok();
        repo.scan(&["--since", "2026-01-10"]);
        assert_eq!(repo.links(&commit), [made(&agent)]);
        repo.register(&["unlink", &commit, &agent.key()]).ok();
        let records = repo.store().records("links").len();
        for _ in 0..2 {
            let found = repo.scan(&["--since", "2026-01-10"]);
            assert_eq!(found.at("links").number(), 0);
        }
        assert_eq!(repo.store().records("links").len(), records);
        assert_eq!(repo.links(&commit), NONE);
        assert_eq!(repo.links(&new), NONE);
        assert_eq!(
            repo.link_records(&new),
            NONE,
            "a copy was written over the withdrawal"
        );
        assert_ne!(by_other, new);
        // The person changes their mind, and a scan leaves that alone too.
        repo.register(&["link", &commit, &agent.key()]).ok();
        let head = repo.store().ledger_head();
        repo.scan(&["--since", "2026-01-10"]);
        assert_eq!(repo.store().ledger_head(), head);
        assert_eq!(repo.links(&commit), [format!("{} manual", agent.key())]);
    });
}

// REQ-CAPTURE-007, REQ-CAPTURE-005, packet M3-7b decision 5: a commit that the hooks linked would get a second row for having been looked at
// again, and a session a second snapshot.
#[test]
fn what_the_hooks_recorded_is_not_written_again() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        repo.register(&["init"]).ok();
        let mut commits = Vec::new();
        for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
            let mut agent = at_work(sandbox, program, &repo, n, &format!("{n}.txt"));
            agent.event("SessionStart");
            commits.push(agent.commit(&repo, "By the agent"));
            next_second();
            agent.edit(&repo.dir.join("left.txt"), &format!("left by {n}\n"));
            agent.end();
            next_second();
            commits.push(repo.commit_by_hand(&["left.txt"], "By a person"));
        }
        next_second();
        repo.git_as(&[], &["commit", "-q", "--amend", "-m", "Amended"])
            .ok();
        commits.push(repo.head());
        repo.settle();
        let records = |repo: &Repo| {
            commits
                .iter()
                .map(|c| repo.link_records(c))
                .collect::<Vec<_>>()
        };
        let before = records(&repo);
        assert!(before.iter().all(|links| !links.is_empty()), "{before:?}");
        let head = repo.store().ledger_head();
        for since in [&[][..], &["--since", "all"]] {
            let found = repo.scan(since);
            assert_eq!(found.at("sessions.unchanged").number(), 2);
            assert_eq!(
                found.at("links").number(),
                0,
                "{:?}\nwas {before:?}",
                records(&repo)
            );
            assert_eq!(repo.store().ledger_head(), head);
        }
    });
}

// REQ-CAPTURE-007, REQ-CAPTURE-008, REQ-STORE-007: a person scans while an agent commits. No commit may fail or wait for the scan, and
// each has its session once, whoever saw it first.
#[test]
fn scans_beside_commits_with_hooks() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        for n in 10..20 {
            let start = DAY + u64::from(n) * HOUR;
            past_work(
                sandbox,
                Program::Codex,
                &repo,
                n,
                start,
                &format!("old {n}.txt"),
            );
        }
        repo.register(&["init"]).ok();
        next_second();
        let mut agent = Agent::claude(sandbox, &repo.dir, 1);
        agent.event("SessionStart");
        agent.prompt("Make many commits");
        let mut commits = Vec::new();
        for n in 0..8 {
            let scan = repo.start(&["scan", "--since", "all", "--json"]);
            let file = format!("{n}.txt");
            agent.edit(&repo.dir.join(&file), "new\n");
            repo.git(&["add", &file]);
            let start = Instant::now();
            commits.push(agent.commit(&repo, "One of many"));
            // Ten seconds is what a command waits for the lock (ARCHITECTURE §5.1); a hook does not wait.
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "{:?}",
                start.elapsed()
            );
            let run = scan.wait();
            run.ok().json();
        }
        agent.end();
        repo.settle();
        repo.scan(&["--since", "all"]);
        for commit in &commits {
            let links = repo.links(commit);
            assert_eq!(links.len(), 1, "{links:?}");
            for part in [
                &agent.key(),
                " agent ",
                "env:claude-code",
                "files:1",
                "tool-commit",
            ] {
                assert!(links[0].contains(part), "{part:?} is not in {links:?}");
            }
            let mut records = repo.link_records(commit);
            let count = records.len();
            records.dedup();
            assert_eq!(
                records.len(),
                count,
                "an observation was written twice: {records:?}"
            );
        }
        assert_eq!(repo.session_keys().len(), 11);
        assert_eq!(repo.store().snapshots(&agent.key()).len(), 1);
        repo.store().assert_sound();
    });
}

// REQ-PRIV-001, REQ-CAPTURE-007, ARCHITECTURE §7.3: in a partial clone a look at an old commit makes Git fetch what it lacks, so a scan
// would talk to the remote without a word. The remote is there, so a fetch would succeed and leave its objects.
#[test]
fn a_scan_of_a_partial_clone_fetches_nothing() {
    in_each_sandbox(|sandbox| {
        let remote = sandbox.repo("remote");
        let repo = sandbox.clone_of(&remote, "code", &["--filter=blob:none"]);
        past_work(sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
        let missing = || {
            repo.git(&["rev-list", "--objects", "--all", "--missing=print"])
                .lines()
                .filter(|line| line.starts_with('?'))
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let before = missing();
        assert!(!before.is_empty(), "the clone lacks nothing");
        repo.register(&["init"]).ok();
        repo.register(&["scan", "--since", "all"]).assert_no_panic();
        assert_eq!(missing(), before, "a scan fetched objects");
        assert_eq!(repo.store().refs().len(), 2, "the ledger and the session");
    });
}

/// Kills a scan with everything that it started, as when a machine is turned off.
fn kill(scan: &mut Started) {
    let target = format!("-{}", scan.id());
    // An error only says that the group has ended already.
    let sent = std::process::Command::new("/bin/sh")
        .envs([e2e::ceiling()])
        .args(["-c", "kill -KILL -- \"$1\" 2>/dev/null", "sh", &target])
        .status();
    drop(sent);
    scan.kill();
}

// REQ-STORE-007, REQ-CAPTURE-007: a scan of years takes a while, and a person stops it. What it had would be lost, or be there twice after
// the next one.
#[test]
fn a_scan_that_was_killed_is_completed_by_the_next() {
    use std::os::unix::process::CommandExt;
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let mut all = Vec::new();
    for n in 1..=6 {
        let program = [Program::ClaudeCode, Program::Codex][n as usize % 2];
        let start = DAY + u64::from(n) * HOUR;
        all.push(past_work(
            &sandbox,
            program,
            &repo,
            n,
            start,
            &format!("{n}.txt"),
        ));
    }
    let args = ["scan", "--since", "2026-01-10"];
    let begin = || {
        if repo.register_dir().exists() {
            std::fs::remove_dir_all(repo.register_dir()).unwrap();
        }
        repo.register(&["init"]).ok();
    };
    begin();
    let start = Instant::now();
    repo.register(&args).ok();
    let whole = start.elapsed();
    let mut killed = 0;
    for n in 0..12u32 {
        begin();
        let mut command = repo.env.register_command(&repo.dir, &args);
        command.process_group(0);
        let mut scan = Started::new(command, b"");
        // Moments that are spread over the whole run. This chooses the moment of the kill and waits for nothing.
        std::thread::sleep(whole * n / 12);
        kill(&mut scan);
        if scan.wait().status.is_none() {
            killed += 1;
        }
        repo.store().assert_readable();
        repo.register(&args).ok();
        for (agent, commit) in &all {
            assert_eq!(repo.link_records(commit), [made(agent)], "killed at {n}/12");
            assert_eq!(repo.store().entries(&agent.key()).len(), 1);
            assert_eq!(repo.store().snapshots(&agent.key()).len(), 1);
        }
        repo.store().assert_sound();
    }
    assert!(killed > 0, "no scan was killed: the test showed nothing");
}

// REQ-CAPTURE-007, REQ-LEDGER-002, REQ-SYNC-003: two people scan their clones and share. Each has the other's links afterwards, with the
// evidence that a scan found them, and no session of the other machine is looked for here.
#[test]
fn two_clones_scan_and_then_sync() {
    in_each_sandbox(|sandbox| {
        let seed = sandbox.repo("seed");
        let remote = sandbox.bare("remote.git", Format::Sha1);
        seed.git(&["push", "-q", text(&remote.dir), "main"]);
        let mut made_by = Vec::new();
        let clones = ["ada", "ben"].map(|name| sandbox.clone_of(&remote, name, &[]));
        for (n, repo) in [1, 2].into_iter().zip(&clones) {
            repo.git(&["checkout", "-q", "-b", &format!("part-{n}")]);
            let file = format!("{n}.txt");
            made_by.push(past_work(sandbox, Program::ClaudeCode, repo, n, DAY, &file));
            repo.git(&["push", "-q", "origin", "HEAD"]);
        }
        for repo in &clones {
            repo.register(&["init"]).ok();
        }
        let scans = clones
            .each_ref()
            .map(|repo| repo.start(&["scan", "--since", "2026-01-10"]));
        for scan in scans {
            scan.wait().ok();
        }
        for repo in [&clones[0], &clones[1], &clones[0]] {
            repo.register(&["share", "origin", "all"]).ok();
            repo.register(&["sync", "origin"]).ok();
        }
        for repo in &clones {
            repo.git(&["fetch", "-q", "origin"]);
            for (agent, commit) in &made_by {
                assert_eq!(repo.links(commit), [made(agent)]);
            }
            repo.store().assert_sound();
        }
        // The same records; the commits that hold them can differ with the order of the merges.
        assert_eq!(clones[0].store().ledger(), clones[1].store().ledger());
        assert!(remote.refs().contains(&session_id(&made_by[0].0.key())));
    });
}

// REQ-CAPTURE-007, REQ-STORE-007: while another command is at work a scan would write beside it, or wait without end and without a word.
#[test]
fn a_scan_does_not_write_while_the_lock_is_held() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let (agent, commit) = past_work(&sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
    repo.register(&["init"]).ok();
    let lock = hold_the_lock(&repo);
    let run = repo.register(&["scan", "--since", "2026-01-10"]);
    run.status(2);
    assert!(!run.err().trim().is_empty(), "{}", run.describe());
    assert_nowhere(&repo, &[&agent.native]);
    drop(lock);
    let mut scan = repo.start(&["scan", "--since", "2026-01-10"]);
    eventually(
        "the scan ends when the lock is free",
        || scan.has_ended().then_some(()),
        String::new,
    );
    scan.wait().ok();
    assert_eq!(repo.links(&commit), [made(&agent)]);
}
