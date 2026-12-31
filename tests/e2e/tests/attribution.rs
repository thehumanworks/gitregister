//! ARCHITECTURE §9.1, "Attribution": after `git register init` a person and their agents work as always, and each
//! commit is linked to the sessions that the evidence names (ARCHITECTURE §5.2), to no other, and with nobody typing a
//! command of gitregister.
//!
//! A session is simulated by [`Agent`]. It is always ended before the links are looked at, because a commit waits for
//! a session that is open and has not said anything since (ARCHITECTURE §5.1).

use e2e::{
    Agent, Format, LEDGER, Program, Repo, Sandbox, eventually, fake, next_second, session_id, text,
};

/// The repository of a person who ran `init` once.
fn registered(sandbox: &Sandbox) -> Repo {
    let repo = sandbox.repo("code");
    init(&repo);
    repo
}

/// Runs `init` and checks that it installed the hooks of Git and looked at the file of each agent.
fn init(repo: &Repo) {
    let done = repo.register(&["init", "--json"]).ok().json();
    assert_eq!(done.at("gitHooks.way").text(), "files");
    let mut agents: Vec<_> = done
        .at("agentHooks")
        .items()
        .iter()
        .map(|hook| hook.at("agent").text())
        .collect();
    agents.sort_unstable();
    assert_eq!(agents, ["antigravity", "claude-code", "codex", "pi"]);
}

/// A session that began: its start hook ran and its file has the first prompt. It begins in a second of its own, because
/// records count in seconds: what it edits must be later than the commits before it (ARCHITECTURE §5.2).
fn started(sandbox: &Sandbox, program: Program, cwd: &std::path::Path, n: u32) -> Agent {
    next_second();
    let mut agent = Agent::new(sandbox, program, cwd, n);
    agent.event("SessionStart");
    agent.prompt(&format!("Please do part {n} of the work"));
    agent
}

fn agent_link(agent: &Agent, more: &str) -> String {
    let provider = agent.program.provider();
    format!("{} agent env:{provider}{more}", agent.key())
}

fn assisted(agent: &Agent, files: u32) -> String {
    format!("{} assisted files:{files}", agent.key())
}

// ---- commits of an agent ----

// Scenario 1. REQ-CAPTURE-001, REQ-CAPTURE-002, REQ-CAPTURE-009, REQ-LINK-008: a person who ran `init` and nothing else
// would find the commit of their agent without its session. Only `status`, which does not drain, is asked until the
// background is done, and then the store itself.
#[test]
fn an_agents_commit_is_linked_by_the_hooks_alone() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &repo.dir, n);
        let file = format!("part {n}.txt");
        agent.edit(&repo.dir.join(&file), "new\n");
        repo.git(&["add", "--", &file]);
        let commit = agent.commit(&repo, "Add a part");
        agent.end();
        repo.settle_in_the_background();
        let store = repo.store();
        let recorded = store
            .records("links")
            .iter()
            .filter(|(_, link)| link.at("commit").text() == commit)
            .map(|(_, link)| link.at("session").text().to_string())
            .collect::<Vec<_>>();
        assert!(
            !recorded.is_empty() && recorded.iter().all(|key| *key == agent.key()),
            "the background recorded {recorded:?}\n{}",
            repo.state_of_the_register()
        );
        let captured = store.snapshot(&agent.key());
        assert!(captured.text().contains("Done."), "{}", captured.text());
        repo.assert_links(&commit, &[agent_link(&agent, " files:1 tool-commit")]);
    }
    repo.store().assert_sound();
}

// Scenario 1. REQ-LINK-006, REQ-LINK-008: the evidence must say what was seen, so a commit of files that the session did
// not edit with its tools has no `files`.
#[test]
fn an_agents_commit_of_files_it_did_not_edit() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &repo.dir, n);
        repo.write("readme.txt", &format!("generated {n}\n"));
        repo.git(&["add", "readme.txt"]);
        let commit = agent.commit(&repo, "Generate the readme");
        agent.end();
        repo.assert_links(&commit, &[agent_link(&agent, " tool-commit")]);
    }
}

// Scenario 2. REQ-LINK-008, REQ-CAPTURE-001, REQ-CAPTURE-002: without the agents' hooks (never installed, or never
// trusted as Codex asks) the commit would have no session, although its marker names one (DECISIONS D33).
#[test]
fn a_marker_finds_its_session_without_the_agents_hooks() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    let done = repo
        .register(&["init", "--no-agents", "--json"])
        .ok()
        .json();
    assert!(done.get("agentHooks").is_none(), "{done:?}");
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = Agent::new(&sandbox, program, &repo.dir, n);
        assert!(!agent.settings_file().exists());
        agent.prompt("Change the readme");
        repo.write("readme.txt", &format!("changed {n}\n"));
        repo.git(&["add", "readme.txt"]);
        // No shell call says so in the transcript: the marker is all there is.
        repo.git_as(&agent.variables(), &["commit", "-q", "-m", "A change"])
            .ok();
        let commit = repo.head();
        repo.assert_links_appear(&commit, &[agent_link(&agent, "")]);
        assert!(repo.session_keys().contains(&agent.key()));
        assert!(
            repo.store()
                .snapshot(&agent.key())
                .text()
                .contains("Change the readme")
        );
    }
}

// Scenario 2, DECISIONS D42 and ARCHITECTURE §5.2, "A named session that is not here yet": the commit "waits … until a
// session with that ID is captured". REQ-LINK-008: a quick drain would lose the link for good.
#[test]
fn a_commit_waits_for_the_session_that_its_marker_names() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    let mut agent = Agent::claude(&sandbox, &repo.dir, 1);
    repo.write("readme.txt", "changed\n");
    repo.git(&["add", "readme.txt"]);
    repo.git_as(&agent.variables(), &["commit", "-q", "-m", "A change"])
        .ok();
    let commit = repo.head();
    // The drain has looked at the commit: it waits, or it is gone.
    eventually(
        "the drain looked at the commit",
        || {
            let status = repo.register(&["status", "--json"]).ok().json();
            let waits = status.at("waiting.waitingForTranscript").number() > 0;
            (waits || status.at("waiting.commitEvents").number() == 0).then_some(())
        },
        || repo.state_of_the_register(),
    );
    agent.event("SessionStart");
    agent.prompt("Change the readme");
    agent.end();
    repo.assert_links(&commit, &[agent_link(&agent, "")]);
}

// Scenario 2, ARCHITECTURE §5.1 (step 3) and §5.2, "Decided again": a new snapshot of a session is news for every commit that
// waits for it. REQ-LINK-001, REQ-LINK-008: an agent whose start nobody told commits three times in a row, and the drain of the
// last commit finds its transcript. The stop after that brings nothing new, and the first two would wait for a day.
#[test]
fn three_commits_in_a_row_wait_for_one_transcript() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    let mut agent = Agent::claude(&sandbox, &repo.dir, 1);
    let mut commits = Vec::new();
    for file in ["one.txt", "two.txt"] {
        repo.write(file, "new\n");
        repo.git(&["add", file]);
        repo.git_as(&agent.variables(), &["commit", "-q", "-m", "A change"])
            .ok();
        commits.push(repo.head());
    }
    eventually(
        "both commits wait for the transcript",
        || {
            let status = repo.register(&["status", "--json"]).ok().json();
            let waiting = status.at("waiting.waitingForTranscript").number();
            (waiting == 2).then_some(())
        },
        || repo.state_of_the_register(),
    );
    // The transcript reaches past both, and it is no new file: one that was written to just now is read again each time.
    next_second();
    agent.prompt("Change the readme");
    let transcript = std::fs::File::options().write(true).open(&agent.transcript);
    let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    transcript.unwrap().set_modified(earlier).unwrap();
    repo.write("three.txt", "new\n");
    repo.git(&["add", "three.txt"]);
    repo.git_as(&agent.variables(), &["commit", "-q", "-m", "A change"])
        .ok();
    let expected = [agent_link(&agent, "")];
    repo.assert_links_appear(&repo.head(), &expected);
    agent.event("Stop");
    for commit in commits {
        repo.assert_links_appear(&commit, &expected);
    }
}

/// A session that was started in a directory outside the repository and commits in it with `git -C`.
fn commits_from_elsewhere(program: Program) {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    let elsewhere = sandbox.path("another project");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let mut agent = started(&sandbox, program, &elsewhere, 1);
    repo.write("readme.txt", "changed\n");
    repo.git(&["add", "readme.txt"]);
    let call = agent.open_call(
        &elsewhere,
        &format!("git -C '{}' commit -m 'A change'", text(&repo.dir)),
    );
    let run = repo.git_as(&agent.variables(), &["commit", "-m", "A change"]);
    run.ok();
    agent.close_call(call, &run.out());
    let commit = repo.head();
    agent.end();
    // The call ran in the other directory, so it is no `tool-commit` of this worktree. The marker stands.
    repo.assert_links_appear(&commit, &[agent_link(&agent, "")]);
}

// Scenario 2, DECISIONS D42: "a session that was started in another directory and committed here has its file there".
// REQ-LINK-008.
#[test]
fn a_session_of_claude_code_from_another_directory_commits_here() {
    commits_from_elsewhere(Program::ClaudeCode);
}

// Scenario 2, DECISIONS D33 and D42. REQ-LINK-008: the same for Codex, whose files do not lie by project.
#[test]
fn a_session_of_codex_from_another_directory_commits_here() {
    commits_from_elsewhere(Program::Codex);
}

// ---- commits of a person ----

// Scenario 3. REQ-LINK-007: a person who commits their own work while an agent is open would be shown as assisted by it.
#[test]
fn a_persons_commit_while_a_session_is_open_has_no_link() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &repo.dir, n);
        agent.edit(
            &repo.dir.join("src/agent.txt"),
            &format!("by session {n}\n"),
        );
        repo.write("readme.txt", &format!("by a person {n}\n"));
        let by_hand = repo.commit_by_hand(&["readme.txt"], "My own work");
        assert_eq!(repo.links(&by_hand), Vec::<String>::new());
        next_second();
        // The session goes on and commits its own work: the hooks saw both commits.
        repo.git(&["add", "src/agent.txt"]);
        let by_agent = agent.commit(&repo, "The work of the session");
        agent.end();
        repo.assert_links(&by_agent, &[agent_link(&agent, " files:1 tool-commit")]);
        repo.assert_links(&by_hand, &[]);
    }
}

// Scenario 4. REQ-LINK-007: a person who commits while the agent's tests run would be shown as the agent.
#[test]
fn a_persons_commit_during_a_long_command_has_no_link() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &repo.dir, n);
        let call = agent.open_call(&repo.dir, "make test && ./run-all --slow");
        next_second();
        repo.write("readme.txt", &format!("by a person {n}\n"));
        let by_hand = repo.commit_by_hand(&["readme.txt"], "My own work");
        next_second();
        // Words of hexadecimal digits that are not the commit's ID.
        agent.close_call(
            call,
            "ran 1234567 tests, digest 0123456789abcdef, all passed",
        );
        repo.write("src/main.txt", &format!("generated {n}\n"));
        repo.git(&["add", "src/main.txt"]);
        let by_agent = agent.commit(&repo, "The work of the session");
        agent.end();
        repo.assert_links(&by_agent, &[agent_link(&agent, " tool-commit")]);
        repo.assert_links(&by_hand, &[]);
    }
}

// Beside scenario 4. REQ-LINK-006, REQ-LINK-007: a person who commits in the very second in which the agent's `git commit` runs
// would be shown as the agent, although the call's output names the other commit (ARCHITECTURE §5.2, row `tool-commit`).
#[test]
fn a_persons_commit_in_the_second_of_an_agents_commit_has_no_link() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &repo.dir, n);
        let call = agent.open_call(&repo.dir, "git commit -m 'The work of the session'");
        // The time that the call has for its start, so that it runs at the time of both commits.
        let at = format!("{} +0000", e2e::now_ms() / 1000);
        let commit = |marker: &[(&'static str, String)], file: &str, message: &str| {
            let mut variables = marker.to_vec();
            variables.push(("GIT_COMMITTER_DATE", at.clone()));
            repo.write(file, &format!("new in part {n}\n"));
            repo.git(&["add", file]);
            let run = repo.git_as(&variables, &["commit", "-m", message]);
            run.ok();
            (repo.head(), run.out())
        };
        let (by_hand, _) = commit(&[], "mine.txt", "My own work");
        let (by_agent, output) = commit(
            &agent.variables(),
            "generated.txt",
            "The work of the session",
        );
        agent.close_call(call, &output);
        agent.end();
        repo.assert_links(&by_agent, &[agent_link(&agent, " tool-commit")]);
        repo.assert_links(&by_hand, &[]);
    }
}

// Scenario 5. REQ-LINK-007, REQ-LINK-006: a person who commits what a session wrote would lose where it came from, or be
// told a wrong number of files.
#[test]
fn a_persons_commit_of_files_that_a_session_edited_is_assisted() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &repo.dir, n);
        let names = ["one.txt", "two.txt", "three.txt"].map(|name| format!("{n}/{name}"));
        for name in &names {
            agent.edit(&repo.dir.join(name), "by the session\n");
        }
        agent.end();
        let one = repo.commit_by_hand(&[&names[0]], "One file");
        // Two of the three files of this commit are the session's.
        let mine = format!("{n}/mine.txt");
        repo.write(&mine, "by a person\n");
        let two = repo.commit_by_hand(&[&names[1], &names[2], &mine], "Three files");
        repo.assert_links(&one, &[assisted(&agent, 1)]);
        repo.assert_links(&two, &[assisted(&agent, 2)]);
    }
}

// Scenario 6. REQ-LINK-007: every later commit of a file would be credited to a session that touched it once ("after the
// previous commit that changed the path", ARCHITECTURE §5.2).
#[test]
fn an_edit_counts_until_the_file_is_committed() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &repo.dir, n);
        agent.edit(&repo.dir.join("readme.txt"), &format!("session {n}\n"));
        agent.end();
        let first = repo.commit_by_hand(&["readme.txt"], "What the session wrote");
        next_second();
        repo.write("readme.txt", &format!("person {n}\n"));
        let second = repo.commit_by_hand(&["readme.txt"], "What I wrote");
        repo.assert_links(&first, &[assisted(&agent, 1)]);
        repo.assert_links(&second, &[]);
    }
}

// Scenario 7. REQ-LINK-007, REQ-LINK-008: the same file name in two worktrees would join a session with a commit it had no
// part in.
#[test]
fn the_same_path_in_another_worktree_is_no_evidence() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    let (here, there) = (
        sandbox.worktree(&repo, "tree-a"),
        sandbox.worktree(&repo, "tree-b"),
    );
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &here.dir, n);
        agent.edit(&here.dir.join("src/main.txt"), &format!("session {n}\n"));
        there.write("src/main.txt", &format!("person {n}\n"));
        let in_b = there.commit_by_hand(&["src/main.txt"], "In the other worktree");
        let in_a = here.commit_by_hand(&["src/main.txt"], "In the worktree of the session");
        agent.end();
        here.assert_links(&in_a, &[assisted(&agent, 1)]);
        there.assert_links(&in_b, &[]);
    }
}

// Scenario 8. REQ-LINK-008: with two agents at work each commit would be linked to both, or to the wrong one. The two
// shell calls overlap, so each runs while the other's commit is made.
#[test]
fn two_sessions_at_once_are_told_apart() {
    for (first, second) in [
        (Program::ClaudeCode, Program::ClaudeCode),
        (Program::ClaudeCode, Program::Codex),
        (Program::Codex, Program::Codex),
    ] {
        let sandbox = Sandbox::with_agents();
        let repo = registered(&sandbox);
        let mut one = started(&sandbox, first, &repo.dir, 1);
        let mut two = started(&sandbox, second, &repo.dir, 2);
        let call_one = one.open_call(&repo.dir, "make one && git commit -m One");
        let call_two = two.open_call(&repo.dir, "make two && git commit -m Two");
        let mut commits = Vec::new();
        for (agent, name) in [(&one, "One"), (&two, "Two")] {
            repo.write(&format!("{name}.txt"), "generated\n");
            repo.git(&["add", "-A"]);
            let run = repo.git_as(&agent.variables(), &["commit", "-m", name]);
            run.ok();
            commits.push((repo.head(), run.out()));
        }
        one.close_call(call_one, &commits[0].1);
        two.close_call(call_two, &commits[1].1);
        one.end();
        two.end();
        repo.assert_links(&commits[0].0, &[agent_link(&one, " tool-commit")]);
        repo.assert_links(&commits[1].0, &[agent_link(&two, " tool-commit")]);
    }
}

// Scenario 9. REQ-LINK-008: a marker that names no session would be given to both sessions of the program, or to neither,
// although only one of them ran the commit.
#[test]
fn a_marker_without_a_name_goes_to_the_session_that_ran_the_commit() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    let mut one = started(&sandbox, Program::ClaudeCode, &repo.dir, 1);
    let mut two = started(&sandbox, Program::ClaudeCode, &repo.dir, 2);
    // Both are at work before and after the commit.
    one.edit(&repo.dir.join("one.txt"), "one\n");
    two.edit(&repo.dir.join("two.txt"), "two\n");
    let call = one.open_call(&repo.dir, "git commit -m 'Generated'");
    repo.write("readme.txt", "generated\n");
    repo.git(&["add", "readme.txt"]);
    let marker = [("CLAUDECODE", "1".to_string())];
    let run = repo.git_as(&marker, &["commit", "-m", "Generated"]);
    run.ok();
    let commit = repo.head();
    one.close_call(call, &run.out());
    next_second();
    two.edit(&repo.dir.join("two.txt"), "two again\n");
    one.edit(&repo.dir.join("one.txt"), "one again\n");
    two.end();
    one.end();
    repo.assert_links(&commit, &[agent_link(&one, " tool-commit")]);
}

// Scenario 10. REQ-LINK-007: a person who commits the work of a session in parts would keep the link of the first part
// only.
#[test]
fn each_part_of_a_sessions_work_is_linked() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &repo.dir, n);
        agent.edit(&repo.dir.join("readme.txt"), &format!("session {n}\n"));
        agent.edit(&repo.dir.join("src/main.txt"), &format!("session {n}\n"));
        agent.end();
        let first = repo.commit_by_hand(&["readme.txt"], "The first part");
        next_second();
        let second = repo.commit_by_hand(&["src/main.txt"], "The second part");
        repo.assert_links(&first, &[assisted(&agent, 1)]);
        repo.assert_links(&second, &[assisted(&agent, 1)]);
    }
}

// Scenario 10. REQ-LINK-007: the same with `git add -p`, one of two hunks of a file. The rest of the file is committed
// after "the previous commit that changed the path", so by the table of ARCHITECTURE §5.2 it has no link.
#[test]
fn one_hunk_of_a_file_that_a_session_edited() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    let lines = |first: &str, last: &str| {
        let middle: String = (0..30).map(|n| format!("line {n}\n")).collect();
        format!("{first}\n{middle}{last}\n")
    };
    repo.write("long.txt", &lines("top", "bottom"));
    repo.commit("A long file");
    init(&repo);
    let mut agent = started(&sandbox, Program::ClaudeCode, &repo.dir, 1);
    agent.edit(
        &repo.dir.join("long.txt"),
        &lines("top of the session", "bottom of the session"),
    );
    agent.end();
    repo.git_as_with(&[], &["add", "-p", "long.txt"], b"y\nn\n")
        .ok();
    let staged = repo.git(&["diff", "--cached"]);
    assert!(
        staged.contains("top of the session") && !staged.contains("bottom of the session"),
        "{staged}"
    );
    repo.git_as(&[], &["commit", "-q", "-m", "One hunk"]).ok();
    let first = repo.head();
    next_second();
    let rest = repo.commit_by_hand(&["long.txt"], "The other hunk");
    repo.assert_links(&first, &[assisted(&agent, 1)]);
    repo.assert_links(&rest, &[]);
}

// ---- sub-agents ----

// Scenario 11. REQ-CAPTURE-010, REQ-LINK-008: what a sub-agent wrote would be in no record, or be said of the session that
// started it.
#[test]
fn a_file_that_a_sub_agent_edited() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    let mut main = started(&sandbox, Program::ClaudeCode, &repo.dir, 1);
    let mut sub = main.sub_agent("a1b2c3d4e5f60718");
    sub.prompt("Write the readme");
    sub.edit(&repo.dir.join("readme.txt"), "by the sub-agent\n");
    sub.response("Written.");
    sub.event("SubagentStop");
    main.end();
    let commit = repo.commit_by_hand(&["readme.txt"], "What the sub-agent wrote");
    repo.assert_links(&commit, &[assisted(&sub, 1)]);
    // It is a session of its own that names the one that started it (FORMATS §3.3), and that one is captured too.
    let entries = repo.store().entries(&sub.key());
    assert!(!entries.is_empty());
    for entry in entries {
        assert_eq!(entry.at("parent").text(), main.native);
    }
    assert_eq!(repo.session_keys(), {
        let mut keys = vec![main.key(), sub.key()];
        keys.sort();
        keys
    });
}

// Scenario 11. REQ-CAPTURE-010, REQ-LINK-008: a sub-agent commits. Its transcript has the call, so `tool-commit` is its
// own; the marker names the session that started it, "and no other session of the provider" (ARCHITECTURE §5.2).
#[test]
fn a_commit_of_a_sub_agent() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    let mut main = started(&sandbox, Program::ClaudeCode, &repo.dir, 1);
    let mut sub = main.sub_agent("a1b2c3d4e5f60718");
    sub.prompt("Write the readme and commit it");
    repo.write("readme.txt", "generated by the sub-agent\n");
    repo.git(&["add", "readme.txt"]);
    let commit = sub.commit(&repo, "By the sub-agent");
    sub.response("Committed.");
    sub.event("SubagentStop");
    main.end();
    repo.assert_links(
        &commit,
        &[
            agent_link(&main, ""),
            format!("{} agent tool-commit", sub.key()),
        ],
    );
}

// The output of scenario 11. REQ-CAPTURE-010, REQ-QUERY-001, REQ-QUERY-005, REQ-QUERY-006: "every output that shows one of the
// two shows that they belong together" (FORMATS §8, `parent` and `started`, which only the whole list and the head of a
// transcript have). A person would take the work of two sub-agents for that of three sessions which have nothing to do with
// each other.
#[test]
fn sessions_that_belong_together_are_shown_together() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    let mut main = started(&sandbox, Program::ClaudeCode, &repo.dir, 1);
    main.edit(&repo.dir.join("main.txt"), "by the session\n");
    let subs = ["a1b2c3d4e5f60718", "b1b2c3d4e5f60718"].map(|id| {
        let mut sub = main.sub_agent(id);
        sub.prompt("Write a part");
        sub.edit(&repo.dir.join(format!("{id}.txt")), "by the sub-agent\n");
        sub.response("Written.");
        sub.event("SubagentStop");
        sub
    });
    main.end();
    let commit = repo.commit_by_hand(&["."], "What the three wrote");
    let [one, two] = &subs;
    repo.assert_links(
        &commit,
        &[assisted(&main, 1), assisted(one, 1), assisted(two, 1)],
    );

    let id = session_id(&main.key());
    let by = format!("started by {}", main.key());
    let list = repo.register(&["sessions", "--json"]).ok().json();
    let shown = repo.register(&["show", &commit, "--json"]).ok().json();
    for (sessions, is_whole) in [
        (list.at("sessions"), true),
        (shown.at("commits").items()[0].at("sessions"), false),
    ] {
        assert_eq!(sessions.items().len(), 3);
        for session in sessions.items() {
            let is_main = session.at("key").text() == main.key();
            let started = session.get("started").map(|count| count.number());
            let count = if is_main { 2 } else { 0 };
            assert_eq!(started, is_whole.then_some(count));
            match session.get("parent") {
                None => assert!(is_main),
                Some(parent) => {
                    assert!(!is_main);
                    assert_eq!(parent.at("key").text(), main.key());
                    assert_eq!(parent.at("id").text(), id);
                }
            }
        }
    }
    for (command, is_whole) in [(&["sessions"][..], true), (&["show", &commit], false)] {
        let out = repo.register(command).ok().out();
        let of = |agent: &Agent| {
            let is_its = |line: &&str| line.split_whitespace().next() == Some(&*agent.key());
            out.lines().find(is_its).unwrap().to_string()
        };
        assert_eq!(of(&main).contains("started 2 sessions"), is_whole, "{out}");
        assert!(!of(&main).contains("started by"), "{out}");
        for sub in &subs {
            assert!(of(sub).contains(&by), "{out}");
            assert!(!of(sub).contains("sessions"), "{out}");
        }
    }
    for form in ["text", "markdown", "html"] {
        let of = |agent: &Agent| repo.register(&["transcript", &agent.key(), "--format", form]);
        of(&main)
            .ok()
            .says("started 2 sessions")
            .hides("Started by");
        of(one)
            .ok()
            .says("Started by")
            .says(&main.key())
            .hides("Sub-sessions");
    }
}

// ---- what is stored ----

// Scenario 12. REQ-CAPTURE-001, REQ-CAPTURE-002, REQ-REDACT-001: a secret that a person pasted into a prompt, or that a
// command printed, would be kept in `.git` by a capture that nobody started by hand.
#[test]
fn an_automatic_capture_is_redacted() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let secrets = fake::secrets(u64::from(n));
        let mut agent = started(&sandbox, program, &repo.dir, n);
        for (i, secret) in secrets.iter().enumerate() {
            agent.prompt(&format!("Prompt number {i}\n{}\nthank you", secret.shown));
        }
        let call = agent.open_call(&repo.dir, "cat settings.txt");
        let printed: Vec<&str> = secrets.iter().map(|secret| secret.shown.as_str()).collect();
        agent.close_call(call, &printed.join("\n"));
        repo.write("readme.txt", &format!("generated {n}\n"));
        repo.git(&["add", "readme.txt"]);
        let commit = agent.commit(&repo, "Generated");
        agent.end();
        repo.assert_links(&commit, &[agent_link(&agent, " tool-commit")]);

        let shown = [
            repo.register(&["transcript", &agent.key()]),
            repo.register(&["transcript", &agent.key(), "--json"]),
            repo.register(&["show", &commit]),
            repo.register(&["show", &commit, "--json"]),
            repo.register(&["sessions", "--json"]),
        ];
        let source = std::fs::read_to_string(&agent.transcript).unwrap();
        for (i, secret) in secrets.iter().enumerate() {
            assert!(source.contains(&secret.secret), "{}", secret.kind);
            for run in &shown {
                run.ok().hides(&secret.secret);
            }
            // The prompt is there, with the marker in place of the secret.
            shown[0]
                .says(&format!("Prompt number {i}"))
                .says(&format!("[REDACTED:{}]", secret.kind));
            let places = repo.store().find(&secret.secret);
            assert!(places.is_empty(), "a {} is in {places:?}", secret.kind);
        }
    }
}

// ---- other repositories ----

// REQ-LINK-008, REQ-STORE-003: names with spaces and letters outside ASCII, and object names of 64 digits, on the whole
// way from the agent to the link.
#[test]
fn a_repository_with_sha256_and_unusual_names() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo_with("größe und mehr", Format::Sha256);
    init(&repo);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &repo.dir, n);
        let mine = format!("docs/übersicht der teile {n}.md");
        let yours = format!("docs/日本 \"{n}\".md");
        agent.edit(&repo.dir.join(&mine), "eins\n");
        agent.edit(&repo.dir.join(&yours), "zwei\n");
        repo.git(&["add", "--", &mine]);
        let by_agent = agent.commit(&repo, "Ein Teil");
        agent.end();
        // In the same second the person's commit would fall into the agent's shell call, which names `git commit`.
        next_second();
        let by_hand = repo.commit_by_hand(&[&yours], "Noch ein Teil");
        assert_eq!(by_agent.len(), 64);
        repo.assert_links(&by_agent, &[agent_link(&agent, " files:1 tool-commit")]);
        repo.assert_links(&by_hand, &[assisted(&agent, 1)]);
    }
    repo.store().assert_sound();
}

// ---- footprint ----

// Scenario 19. REQ-STORE-001, REQ-STORE-004, REQ-INST-001: a user would find commits, refs, files or settings that they did
// not make. Sessions, sub-agents, worktrees and a person all commit, and the repository holds their commits only.
#[test]
fn the_repository_holds_only_what_people_and_agents_did() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    let made_before = repo.git(&["rev-list", "--all"]);
    let settings = repo.git(&["config", "--local", "--list"]);
    let git_dir = |repo: &Repo| {
        let mut names: Vec<String> = std::fs::read_dir(repo.common_dir())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    init(&repo);
    let tree = sandbox.worktree(&repo, "tree-a");
    let mut commits: Vec<String> = Vec::new();
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &repo.dir, n);
        agent.edit(&repo.dir.join("one.txt"), &format!("session {n}\n"));
        repo.git(&["add", "one.txt"]);
        commits.push(agent.commit(&repo, "By an agent"));
        next_second();
        agent.edit(&repo.dir.join("two.txt"), &format!("session {n}\n"));
        commits.push(repo.commit_by_hand(&["two.txt"], "By a person"));
        let mut other = started(&sandbox, program, &tree.dir, n + 10);
        other.edit(&tree.dir.join("three.txt"), &format!("session {n}\n"));
        tree.git(&["add", "three.txt"]);
        commits.push(other.commit(&tree, "In a worktree"));
        other.end();
        agent.end();
    }
    repo.settle();
    for commit in &commits {
        let links = repo.links(commit);
        assert_eq!(
            links.len(),
            1,
            "{commit}: {links:#?}\n{}",
            repo.state_of_the_register()
        );
    }

    for repo in [&repo, &tree] {
        assert_eq!(repo.git(&["status", "--porcelain"]), "");
    }
    assert_eq!(
        repo.git(&["for-each-ref", "--format=%(refname) %(objectname)"]),
        format!(
            "refs/heads/main {}\nrefs/heads/tree-a {}",
            commits[4], commits[5]
        )
    );
    let mut all: Vec<&str> = commits.iter().map(String::as_str).collect();
    all.extend(made_before.lines());
    all.sort_unstable();
    let logged = repo.git(&["log", "--all", "--format=%H"]);
    let mut logged: Vec<&str> = logged.lines().collect();
    logged.sort_unstable();
    assert_eq!(logged, all, "`git log --all` shows another commit");
    // Nor does an object lie there that nobody asked for.
    assert_eq!(
        repo.git(&["fsck", "--full", "--unreachable", "--no-progress"]),
        ""
    );
    assert_eq!(repo.git(&["config", "--local", "--list"]), settings);
    let names = git_dir(&repo);
    for ours in names.iter().filter(|name| name.contains("register")) {
        assert_eq!(ours, "register");
    }

    let store = repo.store();
    let refs = store.refs();
    assert!(refs.contains_key(LEDGER));
    for name in refs.keys() {
        assert!(
            name == LEDGER || name.starts_with("refs/register/sessions/"),
            "the store has the ref {name}"
        );
    }
    assert_eq!(refs.len(), 5, "a ledger and four sessions: {refs:?}");
    store.assert_sound();
    // The home has what `init` said, beside what the agents wrote themselves.
    let home: Vec<_> = std::fs::read_dir(sandbox.path("home"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(home.len(), 2, "{home:?}");
    assert_eq!(
        std::fs::read_dir(sandbox.path("tmp")).unwrap().count(),
        0,
        "something was left in the temporary directory"
    );
    assert!(refs.keys().any(|name| name.ends_with(&session_id(&format!(
        "claude-code:5f0c2a9e-7b1d-4c3a-9e2f-{:012}",
        1
    )))));
}

// ---- the trailer ----

// REQ-LINK-005: with `register.trailer` a commit of an agent names its session, and nobody else's commit gets a line that
// its author did not write (ARCHITECTURE §5.2).
#[test]
fn the_trailer_stands_only_where_an_agent_wrote_the_message() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    let message = |repo: &Repo| repo.git(&["log", "-1", "--format=%B"]);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let agent = started(&sandbox, program, &repo.dir, n);
        let marker = agent.variables();
        let trailer = format!("Agent-Session: {}", agent.key());
        let commit = |variables: &[(&'static str, String)], args: &[&str]| {
            let mut all = vec!["commit", "-q", "--allow-empty"];
            all.extend_from_slice(args);
            repo.git_as(variables, &all).ok();
            message(&repo)
        };
        // The default is no trailer: the first session finds the key not set, the second one set to false.
        if n > 1 {
            repo.git(&["config", "register.trailer", "false"]);
        }
        assert_eq!(commit(&marker, &["-m", "Plain"]), "Plain");
        repo.git(&["config", "register.trailer", "true"]);
        assert_eq!(
            commit(&marker, &["-m", "A subject"]),
            format!("A subject\n\n{trailer}")
        );
        assert_eq!(
            commit(
                &marker,
                &["-m", "A subject", "-m", "Text.", "-m", "Refs: #1"]
            ),
            format!("A subject\n\nText.\n\nRefs: #1\n{trailer}")
        );
        let file = sandbox.file("message.txt", "From a file\n");
        assert_eq!(
            commit(&marker, &["-F", &file]),
            format!("From a file\n\n{trailer}")
        );
        // It has the trailer already.
        assert_eq!(
            commit(&marker, &["-m", "Again", "-m", &trailer]),
            format!("Again\n\n{trailer}")
        );
        // An amend that keeps the message, and one with a message of its own.
        assert_eq!(
            commit(&marker, &["--amend", "--no-edit"]),
            format!("Again\n\n{trailer}")
        );
        assert_eq!(commit(&[], &["-m", "By a person"]), "By a person");
        assert_eq!(
            commit(&marker, &["--amend", "--no-edit"]),
            "By a person",
            "an agent's amend that keeps the message"
        );
        assert_eq!(
            commit(&marker, &["--amend", "-m", "The agent's words"]),
            format!("The agent's words\n\n{trailer}")
        );
        // An editor opens.
        let mut with_editor = marker.clone();
        with_editor.push(("GIT_EDITOR", "true".to_string()));
        assert_eq!(
            commit(&with_editor, &["-m", "Edited", "-e"]),
            "Edited",
            "a message that an editor opened"
        );
        // Somebody else's commit that the agent only moves.
        repo.git(&["checkout", "-q", "-b", &format!("side-{n}"), "HEAD~1"]);
        repo.write(&format!("side {n}.txt"), "side\n");
        let picked = repo.commit_by_hand(&[&format!("side {n}.txt")], "By a person, on the side");
        repo.git(&["checkout", "-q", "main"]);
        repo.git_as(&marker, &["cherry-pick", &picked]).ok();
        assert_eq!(message(&repo), "By a person, on the side");
    }
    // A marker that names no session.
    repo.git_as(
        &[("CLAUDECODE", "1".to_string())],
        &["commit", "-q", "--allow-empty", "-m", "No name"],
    )
    .ok();
    assert_eq!(message(&repo), "No name");
}

// REQ-LINK-008, SessionEvidence.OnlyDirectEvidence. All hook events are in the main worktree.
// The commit has no marker and arrives after the session was captured in an earlier drain.
#[test]
fn an_absolute_edit_is_evidence_in_a_second_worktree() {
    let sandbox = Sandbox::with_agents();
    let repo = registered(&sandbox);
    let there = sandbox.worktree(&repo, "other");
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = started(&sandbox, program, &repo.dir, n);
        let path = format!("side-{n}.txt");
        agent.edit(&there.dir.join(&path), "from the main worktree\n");
        agent.end();
        repo.register(&["drain"]).ok();
        let commit = there.commit_by_hand(&[&path], "In the other worktree");
        there.assert_links(&commit, &[assisted(&agent, 1)]);
    }
}
