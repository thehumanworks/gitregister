//! ARCHITECTURE §5.10: `git register scan` finds the sessions that no hook told of. Which sessions it takes, what it
//! refuses, what it says, and that it writes nothing twice and nothing about another project. The commits are in
//! `scan_commits.rs`.
//!
//! Every session here is invented and lies in the scratch home of its test.

use std::path::Path;

use e2e::json::quote;
use e2e::reading::tombstone;
use e2e::scan::{
    DAY, DAYS, HOUR, assert_nowhere, assert_numbers, in_each_sandbox, leave_edit, pack, past_work,
    sandbox,
};
use e2e::{
    Agent, Format, Json, Program, Repo, Run, Sandbox, fake, next_second, rfc3339, session_id, text,
};

/// The evidence of a commit that a session made with one file that it had edited.
fn made(agent: &Agent) -> String {
    format!("{} agent files:1 scan tool-commit", agent.key())
}

fn registered(sandbox: &Sandbox, name: &str) -> Repo {
    let repo = sandbox.repo(name);
    repo.register(&["init"]).ok();
    repo
}

/// The keys of the sessions in `captured`, in the order of the document.
fn captured(document: &Json) -> Vec<String> {
    let items = document.at("captured").items();
    items
        .iter()
        .map(|s| s.at("key").text().to_string())
        .collect()
}

// ---------------------------------------------------------------------------------------------- the first install

// REQ-CAPTURE-007, REQ-LINK-008, REQ-LINK-007: a person who installs gitregister today would not get the sessions of last
// month, or not with their commits: of Claude Code, and of Codex as a plain file, packed, and archived.
#[test]
fn a_first_install_takes_the_sessions_of_the_past() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        let work = |program, n: u32| {
            let start = DAY + u64::from(n) * DAYS;
            past_work(sandbox, program, &repo, n, start, &format!("part {n}.txt"))
        };
        let (mut claude, by_claude) = work(Program::ClaudeCode, 1);
        // What it left behind is committed by a person later.
        leave_edit(&mut claude, &repo, DAY + DAYS + HOUR, "left.txt");
        let (plain, by_plain) = work(Program::Codex, 2);
        let (packed, by_packed) = work(Program::Codex, 3);
        let (archived, by_archived) = work(Program::Codex, 4);
        let texts: Vec<String> = [&claude, &plain, &packed, &archived]
            .map(|agent| std::fs::read_to_string(&agent.transcript).unwrap())
            .to_vec();
        pack(sandbox, &packed.transcript);
        let archive = sandbox.path("home/.codex/archived_sessions");
        std::fs::create_dir_all(&archive).unwrap();
        let name = archived.transcript.file_name().unwrap();
        std::fs::rename(&archived.transcript, archive.join(name)).unwrap();
        let by_hand = repo.commit_at(DAY + 10 * DAYS, &["left.txt"], "By a person");

        repo.register(&["init"]).ok();
        let nothing = repo.scan(&[]);
        assert_eq!(captured(&nothing), Vec::<String>::new());
        assert_eq!(nothing.at("links").number(), 0);
        assert_eq!(repo.store().ledger_head(), None);

        let found = repo.scan(&["--since", "2026-01-10"]);
        assert_numbers(
            &found,
            &[
                ("sessions.captured", 4),
                ("commits.looked", 5),
                ("links", 5),
            ],
        );
        // Newest first.
        assert_eq!(
            captured(&found),
            [&archived, &packed, &plain, &claude].map(Agent::key)
        );
        for (agent, commit) in [
            (&claude, &by_claude),
            (&plain, &by_plain),
            (&packed, &by_packed),
            (&archived, &by_archived),
        ] {
            assert_eq!(repo.links(commit), [made(agent)]);
        }
        assert_eq!(
            repo.links(&by_hand),
            [format!("{} assisted files:1 scan", claude.key())]
        );
        let store = repo.store();
        for (agent, text) in [&claude, &plain, &packed, &archived].iter().zip(&texts) {
            let snapshot = store.snapshot(&agent.key());
            assert_eq!(&snapshot.text(), text);
            assert_eq!(snapshot.manifest.at("scope").text(), "repo");
        }
        store.assert_sound();
    });
}

// REQ-CAPTURE-007, REQ-STORE-003, REQ-LINK-008: the same in a repository whose objects have SHA-256 names, in a directory and
// with a file whose names have spaces and letters that are not ASCII.
#[test]
fn a_repository_with_long_object_names_and_unusual_file_names() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo_with("größe 東京 (alt)", Format::Sha256);
    let file = "ein ordner/naïve façade 東京.txt";
    let (claude, first) = past_work(&sandbox, Program::ClaudeCode, &repo, 1, DAY, file);
    let (codex, second) = past_work(&sandbox, Program::Codex, &repo, 2, DAY + HOUR, "ü b.txt");
    repo.register(&["init"]).ok();
    let found = repo.scan(&["--since", "2026-01-10"]);
    assert_numbers(
        &found,
        &[
            ("sessions.captured", 2),
            ("commits.looked", 2),
            ("links", 2),
        ],
    );
    assert_eq!(repo.links(&first), [made(&claude)]);
    assert_eq!(repo.links(&second), [made(&codex)]);
    repo.store().assert_sound();
}

// REQ-CAPTURE-007: a scan would touch the code repository, which `import` and every other command leave alone (REQ-STORE-004), or
// the files of the agents.
#[test]
fn a_scan_changes_nothing_but_the_register() {
    let sandbox = sandbox(None);
    let repo = registered(&sandbox, "code");
    let (claude, _) = past_work(&sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
    let (codex, _) = past_work(&sandbox, Program::Codex, &repo, 2, DAY + HOUR, "b.txt");
    repo.make_messy();
    let files = [&claude.transcript, &codex.transcript];
    let state = || {
        files.map(|file| {
            let changed = file.metadata().unwrap().modified().unwrap();
            (changed, std::fs::read(file).unwrap())
        })
    };
    let before = state();
    repo.register_watched(&["scan", "--since", "all"]).ok();
    assert!(state() == before, "a transcript of an agent was changed");
    assert_eq!(repo.session_keys(), [claude.key(), codex.key()]);
}

// REQ-CAPTURE-007: "A session is taken when its first entry is at or after the bound, and a commit when the entry of the reflog
// that names it is": the first second of a day would be left out, or the last one of the day before taken.
#[test]
fn the_bound_is_the_first_second_that_counts() {
    in_each_sandbox(|sandbox| {
        for (n, since, bound) in [
            (1, "2026-01-10", DAY),
            (2, "2026-01-10T00:00:00Z", DAY),
            (3, "2026-01-10T09:00:00+09:00", DAY),
            (4, "2026-01-09T19:30:00-05:00", DAY + 1800),
        ] {
            let repo = sandbox.repo(&format!("code{n}"));
            let mut early = Agent::past(sandbox, Program::ClaudeCode, &repo.dir, 10 * n, bound - 1);
            early.prompt("One second too early");
            // It went on, so its file is opened, and its first entry still counts.
            early.at(bound + 5);
            early.response("Later");
            early.set_modified(bound + 5);
            let start = 10 * n + 1;
            let mut late = Agent::past(sandbox, Program::Codex, &repo.dir, start, bound);
            late.prompt("Just in time");
            late.set_modified(bound);
            repo.write("early.txt", "early\n");
            repo.commit_at(bound - 1, &["early.txt"], "Too early");
            repo.write("late.txt", "late\n");
            repo.commit_at(bound, &["late.txt"], "In time");
            repo.register(&["init"]).ok();
            let found = repo.scan(&["--since", since]);
            assert_eq!(captured(&found), [late.key()], "--since {since}");
            assert_eq!(found.at("commits.looked").number(), 1, "--since {since}");
            assert_eq!(found.at("sessions.before").number(), 1, "--since {since}");
            assert_eq!(
                found.at("since").text(),
                &format!("{}Z", &rfc3339(bound * 1000)[..19]),
                "--since {since}"
            );
            assert_nowhere(&repo, &["One second too early", &early.native]);
        }
    });
}

// REQ-CAPTURE-007: `all` would leave something out, and what it takes would be counted as from before the bound.
#[test]
fn since_all_takes_everything() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    // Years ago, before the first commit of the repository.
    let mut old = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 1, 1_600_000_000);
    old.prompt("Years ago");
    old.set_modified(1_600_000_000);
    let mut codex = Agent::past(&sandbox, Program::Codex, &repo.dir, 2, 1_700_000_000);
    codex.prompt("Some time ago");
    codex.set_modified(1_700_000_000);
    repo.register(&["init"]).ok();
    let found = repo.scan(&["--since", "all"]);
    // The two commits that every repository of the suite begins with.
    assert_numbers(&found, &[("sessions.captured", 2), ("commits.looked", 2)]);
    assert_eq!(found.at("since"), &Json::Null);
    assert_eq!(captured(&found), [codex.key(), old.key()]);
}

// REQ-CAPTURE-007, REQ-INST-005: a mistyped time would be taken for another one, or refused without a word about what is
// possible. ARCHITECTURE §5.10 has three forms.
#[test]
fn a_since_that_is_no_time_is_refused_with_the_three_forms() {
    let sandbox = sandbox(None);
    let repo = registered(&sandbox, "code");
    past_work(&sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
    let before = repo.store().whole_picture();
    for wrong in [
        "yesterday",
        "",
        "2026-13-01",
        "2026-02-30",
        "2026-1-1",
        "2026-01",
        "1768003200",
        "2026-01-10T00:00:00",
        "2026-01-10T25:00:00Z",
        "2026-01-10 ",
        "\u{1b}[31m2026-01-10",
    ] {
        let run = repo.register(&["scan", "--since", wrong]);
        run.refused(2).is_safe_for_a_terminal();
        let said = run.err();
        assert!(
            said.contains("all")
                && said.matches(|c: char| c.is_ascii_digit()).count() >= 8
                && said.contains('T'),
            "a day, a time and `all` are not named\n{}",
            run.describe()
        );
        let json = repo.register(&["scan", "--json", "--since", wrong]);
        assert!(!json.status(2).json().at("error").text().is_empty());
    }
    repo.register(&["scan", "--since"]).refused(2);
    before.assert_same(&repo.store().whole_picture());
}

// REQ-CAPTURE-007, FORMATS §6 (`since`): without the time of `init` a scan would guess a bound, and take what nobody asked for.
#[test]
fn without_the_time_of_init_a_scan_asks_for_since() {
    let sandbox = sandbox(None);
    let repo = registered(&sandbox, "code");
    let (agent, _) = past_work(&sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
    let file = repo.register_dir().join("state/since");
    let written = std::fs::read_to_string(&file).expect("init writes state/since");
    // Neither a second `init` nor a scan writes another time.
    next_second();
    repo.register(&["init"]).ok();
    repo.scan(&[]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);
    for damaged in [
        None,
        Some("not a record"),
        Some(r#"{"at":1768003200,"t":"since","v":2}"#),
    ] {
        match damaged {
            None => std::fs::remove_file(&file).unwrap(),
            Some(content) => std::fs::write(&file, content).unwrap(),
        }
        let run = repo.register(&["scan"]);
        run.refused(2);
        assert!(run.err().contains("--since"), "{}", run.describe());
        assert_eq!(repo.store().ledger_head(), None);
    }
    assert_eq!(captured(&repo.scan(&["--since", "all"])), [agent.key()]);
}

// REQ-CAPTURE-007, REQ-INST-004: a repository that nobody asked to record would get a register from a scan.
#[test]
fn a_repository_without_a_register_gets_none() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    past_work(&sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
    for args in [&["scan"][..], &["scan", "--since", "all"]] {
        let run = repo.register_watched(args);
        run.refused(2);
        assert!(run.err().contains("init"), "{}", run.describe());
        assert!(!repo.register_dir().exists());
    }
}

// ------------------------------------------------------------------------------- what began before the bound

// REQ-CAPTURE-007, packet M3-7b decision 9 and its change: a person who installs gitregister today and types `scan` would see zeros and
// not learn why. The hint names the UTC day of the first entry of the earliest session, wherever the person lives.
#[test]
fn a_scan_says_how_to_get_the_sessions_from_before_the_bound() {
    let sandbox = sandbox(None);
    let repo = registered(&sandbox, "code");
    // 23:30 UTC on 2026-01-09 is the 10th in Tokyo; both files changed after `init`, so both are opened.
    let mut first = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 1, DAY - 1800);
    first.prompt("Late in the evening");
    let mut second = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 2, DAY + 3 * DAYS);
    second.prompt("Three days later");
    // An older one of another project says nothing here.
    let other = sandbox.repo("other");
    let mut foreign = Agent::past(&sandbox, Program::ClaudeCode, &other.dir, 3, DAY - 5 * DAYS);
    foreign.transcript = Agent::claude(&sandbox, &repo.dir, 3).transcript;
    foreign.prompt("Elsewhere");

    assert_numbers(
        &repo.scan(&[]),
        &[("sessions.before", 2), ("sessions.elsewhere", 1)],
    );
    for zone in ["Asia/Tokyo", "America/Los_Angeles", "UTC"] {
        let run = repo
            .env
            .register_with(&repo.dir, &["scan"], &[("TZ", zone)]);
        run.ok();
        for part in ["2 sessions", "--since 2026-01-09", "--since all"] {
            assert!(
                run.out().contains(part),
                "the text does not say {part:?} (TZ={zone})\n{}",
                run.describe()
            );
        }
        assert_eq!(hints(&run).len(), 1, "{}", run.describe());
        run.hides("2026-01-05")
            .hides(&first.native)
            .hides("evening");
    }
    // The day that the hint names takes both.
    let found = repo.scan(&["--since", "2026-01-09"]);
    assert_eq!(captured(&found), [second.key(), first.key()]);
    assert_eq!(found.at("sessions.before").number(), 0);
}

// REQ-CAPTURE-007, packet M3-7b decision 9: "With zero it says nothing about them." A session was found and no
// file was left unopened, so there is no other reason for the hint either.
#[test]
fn a_scan_with_nothing_before_the_bound_does_not_speak_of_it() {
    let sandbox = sandbox(None);
    let repo = registered(&sandbox, "code");
    next_second();
    let mut agent = Agent::claude(&sandbox, &repo.dir, 1);
    agent.prompt("After init");
    repo.register(&["scan"]).ok().hides("--since");
    assert_eq!(repo.session_keys(), [agent.key()]);
}

/// The lines of a scan's text that name `--since`.
fn hints(run: &Run) -> Vec<String> {
    let said = run.ok().out();
    let lines = said.lines().filter(|line| line.contains("--since"));
    lines.map(str::to_string).collect()
}

/// Checks that one line says that older sessions were not looked at, and how to get them. Nobody read them, so it can name no day.
#[track_caller]
fn assert_says_that_older_ones_were_not_looked_at(run: &Run) {
    let hints = hints(run);
    assert!(
        hints.len() == 1
            && hints[0].contains("--since all")
            && hints[0].to_lowercase().contains("older sessions")
            && hints[0].contains("not looked at")
            && !hints[0].contains("--since 2"),
        "the text does not say that older sessions were not looked at\n{}",
        run.describe()
    );
}

// REQ-CAPTURE-007, packet M3-7b decision 9 and the architect's decision of 2026-12-28 on it: the sessions of a first install lie in files
// that nobody has changed since, which a scan does not open. The person must learn of them too: that is the case for which the hint
// was made.
#[test]
fn the_hint_comes_when_older_files_were_not_opened() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    past_work(&sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
    past_work(&sandbox, Program::ClaudeCode, &repo, 2, DAY + DAYS, "b.txt");
    repo.register(&["init"]).ok();
    assert_says_that_older_ones_were_not_looked_at(&repo.register(&["scan"]));
    // The same with a bound that the person gave, and with a session that is taken.
    let run = repo.register(&["scan", "--since", "2026-01-11"]);
    assert_says_that_older_ones_were_not_looked_at(&run);
    assert_eq!(repo.session_keys().len(), 1);
    // What the hint names takes the rest, and then there is nothing older.
    let run = repo.register(&["scan", "--since", "all"]);
    assert_eq!(hints(&run), Vec::<String>::new(), "{}", run.describe());
    assert_eq!(repo.session_keys().len(), 2);
}

// REQ-CAPTURE-007, the same decision: a scan that found no session of this repository, and no older file either, says it as well. After
// `--since all` there is nothing that it could name.
#[test]
fn the_hint_comes_when_no_session_was_found() {
    let sandbox = sandbox(None);
    let repo = registered(&sandbox, "code");
    assert_says_that_older_ones_were_not_looked_at(&repo.register(&["scan"]));
    // A session of another project is none of this one.
    let other = sandbox.repo("other");
    let mut foreign = Agent::codex(&sandbox, &other.dir, 1);
    foreign.prompt("Elsewhere");
    assert_says_that_older_ones_were_not_looked_at(&repo.register(&["scan"]));
    let run = repo.register(&["scan", "--since", "all"]);
    assert_eq!(hints(&run), Vec::<String>::new(), "{}", run.describe());
}

// REQ-CAPTURE-007, REQ-CAPTURE-005, the change of 2026-12-28: a session that the register has would stop growing in it, because it
// began before the bound of a plain `scan`, and the person would be told that it is not taken.
#[test]
fn a_session_that_the_register_has_is_taken_whatever_the_bound_is() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        let (mut known, _) = past_work(sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
        repo.register(&["init"]).ok();
        repo.scan(&["--since", "all"]);
        // One that nobody asked for, whose file changed after `init` as well.
        let mut unknown = Agent::past(sandbox, Program::ClaudeCode, &repo.dir, 2, DAY + DAYS);
        unknown.prompt("Nobody asked for this one");
        next_second();
        let mut now = Agent::claude(sandbox, &repo.dir, 3);
        now.prompt("Time passes");
        known.at(e2e::now_ms() / 1000);
        known.prompt("One more thing");
        known.edit(&repo.dir.join("b.txt"), "by the known session\n");
        repo.git(&["add", "b.txt"]);
        known.git_unseen(&repo, &["commit", "-m", "Add b.txt"]);
        let commit = repo.head();
        let found = repo.scan(&[]);
        assert_numbers(
            &found,
            &[
                ("sessions.captured", 1),
                ("sessions.grown", 1),
                ("sessions.before", 1),
                ("commits.looked", 1),
                ("links", 1),
            ],
        );
        let stored = repo.store().snapshot(&known.key()).text();
        assert!(stored.contains("One more thing"), "{stored}");
        assert_eq!(repo.links(&commit), [made(&known)]);
        assert_nowhere(&repo, &["Nobody asked for this one"]);
        // And when it did not grow, it is one that is as it was, and no hint counts it.
        let again = repo.scan(&[]);
        assert_eq!(again.at("sessions.unchanged").number(), 2);
        assert_eq!(again.at("sessions.before").number(), 1);
        repo.store().assert_sound();
    });
}

// ---------------------------------------------------------------------------------------------- where a session lies

// REQ-CAPTURE-010, REQ-CAPTURE-007, REQ-LINK-008: the work of sub-agents would be in no record, or would be counted as that of the
// session that started them.
#[test]
fn sub_sessions_are_sessions_of_their_own() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("code");
        let mut main = Agent::past(sandbox, Program::ClaudeCode, &repo.dir, 1, DAY);
        main.prompt("Share the work out");
        let mut commits = Vec::new();
        let mut subs = Vec::new();
        for (n, id, folder) in [(1, "a1b2c3", ""), (2, "d4e5f6", "workflows/build")] {
            let mut sub = main.sub_agent(id);
            let name = sub.transcript.file_name().unwrap().to_owned();
            sub.transcript = sub.transcript.with_file_name(folder).join(name);
            let file = format!("part {n}.txt");
            sub.at(DAY + n * 100);
            sub.prompt("Do a part");
            sub.edit(&repo.dir.join(&file), "by a sub-agent\n");
            repo.git(&["add", "--", &file]);
            commits.push(sub.commit(&repo, "Add a part"));
            sub.set_modified(DAY + n * 100 + 10);
            subs.push(sub);
        }
        main.at(DAY + HOUR);
        main.response("All parts are done");
        main.set_modified(DAY + HOUR);

        // Codex says in a thread's first line which thread started it.
        let mut parent = Agent::past(sandbox, Program::Codex, &repo.dir, 3, DAY + 2 * HOUR);
        parent.prompt("Ask somebody else");
        parent.set_modified(DAY + 2 * HOUR);
        let mut child = Agent::past(sandbox, Program::Codex, &repo.dir, 4, DAY + 2 * HOUR + 60);
        let meta = std::fs::read_to_string(&child.transcript).unwrap();
        let named = format!(r#""parent_thread_id":"{}","cwd":"#, parent.native);
        std::fs::write(&child.transcript, meta.replacen(r#""cwd":"#, &named, 1)).unwrap();
        child.prompt("Asked by a thread");
        child.edit(&repo.dir.join("c.txt"), "by the child\n");
        repo.git(&["add", "c.txt"]);
        commits.push(child.commit(&repo, "Add c"));
        child.set_modified(DAY + 3 * HOUR);

        repo.register(&["init"]).ok();
        let found = repo.scan(&["--since", "2026-01-10"]);
        assert_numbers(
            &found,
            &[
                ("sessions.captured", 5),
                ("commits.looked", 3),
                ("links", 3),
            ],
        );
        for ((sub, starter), commit) in [(&subs[0], &main), (&subs[1], &main), (&child, &parent)]
            .iter()
            .zip(&commits)
        {
            assert_eq!(repo.links(commit), [made(sub)]);
            let entries = repo.store().entries(&sub.key());
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].at("parent").text(), starter.native);
            let listed = found.at("captured").items();
            let shown = listed.iter().find(|s| s.at("key").text() == sub.key());
            let shown = shown.expect("the sub-session is listed");
            assert_eq!(shown.at("parent.key").text(), starter.key());
            assert_eq!(shown.at("parent.id").text(), session_id(&starter.key()));
        }
        repo.store().assert_sound();
    });
}

// REQ-CAPTURE-010: the text of a scan would show the session of a sub-agent as if it stood alone.
#[test]
fn the_text_names_the_session_that_started_another() {
    let sandbox = sandbox(None);
    let repo = registered(&sandbox, "code");
    let mut main = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 1, DAY);
    main.prompt("Share the work out");
    let mut sub = main.sub_agent("a1b2c3");
    sub.prompt("Do a part");
    let run = repo.register(&["scan", "--since", "all"]);
    run.ok().says(&format!("started by {}", main.key()));
}

// REQ-CAPTURE-007, REQ-LINK-007, REQ-LINK-008: a session of another worktree would be missed, or its edit of the same relative path
// would be taken for work on a commit of this one.
#[test]
fn every_worktree_is_looked_at_and_none_is_mixed_up_with_another() {
    in_each_sandbox(|sandbox| {
        let main = sandbox.repo("code");
        let side = sandbox.worktree(&main, "side");
        // A worktree inside another one, as agents make them.
        let inner = main.from_dir(".claude/worktrees/inner");
        main.git(&["worktree", "add", "-q", "-b", "inner", text(&inner.dir)]);
        let mut all = Vec::new();
        for (n, repo) in [(1, &main), (2, &side), (3, &inner)] {
            let start = DAY + u64::from(n) * HOUR;
            // The same file in each.
            all.push(past_work(
                sandbox,
                Program::ClaudeCode,
                repo,
                n,
                start,
                "same.txt",
            ));
        }
        // One that was started in a directory below the worktree lies in a folder of its own.
        let below = side.from_dir("src");
        let mut deep = Agent::past(sandbox, Program::ClaudeCode, &below.dir, 4, DAY + 5 * HOUR);
        deep.prompt("Work below");
        deep.set_modified(DAY + 5 * HOUR);

        main.register(&["init"]).ok();
        // Asked from any of them.
        let found = side.scan(&["--since", "2026-01-10"]);
        assert_numbers(
            &found,
            &[
                ("sessions.captured", 4),
                ("commits.looked", 3),
                ("links", 3),
            ],
        );
        for (agent, commit) in &all {
            assert_eq!(main.links(commit), [made(agent)]);
            let snapshot = main.store().snapshot(&agent.key());
            assert_eq!(snapshot.manifest.at("scope").text(), "repo");
        }
        assert!(captured(&found).contains(&deep.key()));
        main.store().assert_sound();
    });
}

// REQ-CAPTURE-007: a thread of Codex that lies in two places, or in several files, would be stored twice or in part.
#[test]
fn a_thread_of_codex_is_one_session_wherever_its_files_lie() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    // Archived, and still in its day directory.
    let (twice, _) = past_work(&sandbox, Program::Codex, &repo, 1, DAY, "a.txt");
    let archive = sandbox.path("home/.codex/archived_sessions");
    std::fs::create_dir_all(&archive).unwrap();
    let name = twice.transcript.file_name().unwrap();
    std::fs::copy(&twice.transcript, archive.join(name)).unwrap();
    // Packed, and the plain file still beside it.
    let (twin, _) = past_work(&sandbox, Program::Codex, &repo, 2, DAY + HOUR, "b.txt");
    let plain = std::fs::read(&twin.transcript).unwrap();
    pack(&sandbox, &twin.transcript);
    std::fs::write(&twin.transcript, &plain).unwrap();
    // In two files: the second begins with a line of its own (FORMATS §5.4).
    let (parted, _) = past_work(&sandbox, Program::Codex, &repo, 3, DAY + 2 * HOUR, "c.txt");
    let whole = std::fs::read_to_string(&parted.transcript).unwrap();
    let mut later = Agent::past(&sandbox, Program::Codex, &repo.dir, 4, DAY + 30 * HOUR);
    later.prompt("Went on the next day");
    let part = std::fs::read_to_string(&later.transcript).unwrap();
    let part = part.replacen(&later.native, &parted.native, 1);
    let name = text(&later.transcript).replace(
        &later.native,
        &format!("{}_{}", parted.native, later.native),
    );
    std::fs::remove_file(&later.transcript).unwrap();
    std::fs::write(&name, &part).unwrap();

    repo.register(&["init"]).ok();
    let found = repo.scan(&["--since", "2026-01-10"]);
    let mut keys = captured(&found);
    keys.sort();
    let mut expected = [twice.key(), twin.key(), parted.key()];
    expected.sort();
    assert_eq!(keys, expected);
    assert_eq!(found.at("sessions.captured").number(), 3);
    let store = repo.store();
    assert_eq!(store.snapshot(&twin.key()).transcript, plain);
    assert_eq!(
        store.snapshot(&parted.key()).text(),
        format!("{whole}{part}")
    );
    store.assert_sound();
}

// ---------------------------------------------------------------------------------------------- another project

// REQ-CAPTURE-007, REQ-NFR-006: private text of another project would come into this register, or onto the screen, because its
// directory begins with the same name, because its file lies in a folder of this project, or because Codex sorts by day only.
#[test]
fn no_byte_of_another_project_is_kept_or_shown() {
    in_each_sandbox(|sandbox| {
        let repo = sandbox.repo("proj");
        let other = sandbox.repo("proj-zebra");
        let words = ["Quagga secrets", "okapi.txt", "Bongo speaks", "proj-zebra"];
        let mut foreign = Vec::new();
        for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
            let start = DAY + u64::from(n) * HOUR;
            let mut agent = Agent::past(sandbox, program, &other.dir, n, start);
            agent.prompt("Quagga secrets");
            agent.edit(&other.dir.join("okapi.txt"), "Bongo speaks\n");
            agent.response("Bongo speaks");
            agent.set_modified(start);
            foreign.push(agent);
        }
        // In the folder that is named after this project, and at work in the other.
        let mut misplaced = Agent::past(sandbox, Program::ClaudeCode, &other.dir, 3, DAY);
        let folder = Agent::claude(sandbox, &repo.dir, 3).transcript;
        misplaced.transcript = folder;
        misplaced.prompt("Quagga secrets");
        misplaced.set_modified(DAY);
        foreign.push(misplaced);
        // One that names no directory at all.
        let nowhere = Agent::claude(sandbox, &repo.dir, 4);
        let line = format!(
            r#"{{"type":"user","uuid":"u1","sessionId":"{}","isSidechain":false,"timestamp":"{}","message":{{"role":"user","content":{}}}}}"#,
            nowhere.native,
            rfc3339(DAY * 1000),
            quote("Quagga secrets")
        );
        std::fs::write(&nowhere.transcript, format!("{line}\n")).unwrap();
        foreign.push(nowhere);
        let (mine, commit) = past_work(sandbox, Program::ClaudeCode, &repo, 5, DAY, "a.txt");

        repo.register(&["init"]).ok();
        let mut runs: Vec<Run> = Vec::new();
        for args in [
            &["scan", "--since", "all", "--dry-run"][..],
            &["scan", "--since", "all", "--dry-run", "--json"],
            &["scan"],
            &["scan", "--since", "all", "--json"],
            &["scan", "--since", "all"],
            &["status"],
        ] {
            runs.push(repo.register(args));
        }
        for run in &runs {
            run.ok();
            for word in words {
                run.hides(word);
            }
            for agent in &foreign {
                run.hides(&agent.native)
                    .hides(&session_id(&agent.key())[..12]);
            }
        }
        let found = runs[3].json();
        assert_numbers(
            &found,
            &[
                ("sessions.captured", 1),
                ("sessions.elsewhere", 4),
                ("commits.looked", 3),
                ("links", 1),
            ],
        );
        assert_nowhere(&repo, &words);
        for agent in &foreign {
            assert_nowhere(&repo, &[&agent.native, &session_id(&agent.key())]);
        }
        assert_eq!(repo.session_keys(), [mine.key()]);
        assert_eq!(repo.links(&commit), [made(&mine)]);
        repo.store().assert_sound();
    });
}

// REQ-CAPTURE-007, REQ-PRIV-004: a session that worked here and in another project would be left out, or be sent to a remote without
// a question.
#[test]
fn a_session_that_worked_in_two_projects_is_mixed_and_not_shared() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let other = sandbox.repo("other");
    let remote = sandbox.bare("remote.git", Format::Sha1);
    repo.git(&["remote", "add", "origin", text(&remote.dir)]);
    let mut keys = Vec::new();
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = Agent::past(&sandbox, program, &repo.dir, n, DAY + u64::from(n));
        agent.prompt("Change both");
        agent.edit(&repo.dir.join("a.txt"), "here\n");
        agent.edit(&other.dir.join("a.txt"), "there\n");
        agent.set_modified(DAY + 60);
        keys.push(agent.key());
    }
    let (pure, _) = past_work(&sandbox, Program::ClaudeCode, &repo, 3, DAY + HOUR, "b.txt");
    // Each session has a commit that is published, so nothing but its scope holds it back.
    repo.commit_at(DAY + 2 * HOUR, &["a.txt"], "Both");
    repo.git(&["push", "-q", "origin", "main"]);
    repo.register(&["init"]).ok();
    let found = repo.scan(&["--since", "2026-01-10"]);
    assert_eq!(found.at("sessions.captured").number(), 3);
    for key in &keys {
        let snapshot = repo.store().snapshot(key);
        assert_eq!(snapshot.manifest.at("scope").text(), "mixed", "{key}");
    }
    repo.register(&["share", "origin", "all"]).ok();
    repo.register(&["sync", "origin"]).ok();
    let refs = remote.refs();
    assert!(refs.contains(&session_id(&pure.key())), "{refs}");
    for key in &keys {
        assert!(!refs.contains(&session_id(key)), "{key} was sent\n{refs}");
    }
}

// ---------------------------------------------------------------------------------------------- what is refused

// REQ-PRIV-004, REQ-CAPTURE-008: a session that touched an excluded path would be recorded, or named by a link; or a strict scan would
// fail for doing as it was told.
#[test]
fn an_excluded_session_is_counted_and_nothing_else() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let (secret, commit) = past_work(
        &sandbox,
        Program::ClaudeCode,
        &repo,
        1,
        DAY,
        "private/plan.txt",
    );
    let (open, _) = past_work(&sandbox, Program::Codex, &repo, 2, DAY + HOUR, "a.txt");
    repo.register(&["init"]).ok();
    repo.git(&["config", "register.exclude", "private/*"]);
    repo.git(&["config", "register.strict", "true"]);
    let found = repo.scan(&["--since", "2026-01-10"]);
    assert_numbers(
        &found,
        &[
            ("files.refused.excluded", 1),
            ("sessions.captured", 1),
            ("commits.looked", 2),
            ("links", 1),
        ],
    );
    assert_eq!(captured(&found), [open.key()]);
    assert_eq!(repo.links(&commit), Vec::<String>::new());
    assert_nowhere(
        &repo,
        &[&secret.native, "plan.txt", &session_id(&secret.key())],
    );
    repo.register(&["scan", "--since", "all"])
        .ok()
        .hides("plan.txt")
        .hides(&secret.native);
}

// REQ-STORE-005, REQ-CAPTURE-008: a transcript over the limit would be stored in part, end the scan before the others are captured, or
// fill the memory when it is a small file that unpacks to a large one.
#[test]
fn a_transcript_over_the_limit_is_refused_and_the_others_are_captured() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let mut large = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 1, DAY);
    large.prompt("Heron begins");
    large.response(&"a word ".repeat(20_000));
    large.set_modified(DAY);
    let mut packed = Agent::past(&sandbox, Program::Codex, &repo.dir, 2, DAY);
    packed.prompt("Heron begins");
    packed.response(&"a word ".repeat(20_000));
    packed.set_modified(DAY);
    pack(&sandbox, &packed.transcript);
    let size = std::fs::metadata(format!("{}.zst", text(&packed.transcript)));
    assert!(size.unwrap().len() < 10_000, "the packed file is small");
    let (small, commit) = past_work(&sandbox, Program::Codex, &repo, 3, DAY + HOUR, "a.txt");
    repo.register(&["init"]).ok();
    repo.git(&["config", "register.maxTranscriptBytes", "50000"]);
    // Its size is no failure, also for a strict scan (ARCHITECTURE §5.10).
    repo.git(&["config", "register.strict", "true"]);
    let found = repo.scan(&["--since", "2026-01-10"]);
    assert_numbers(
        &found,
        &[
            ("files.refused.tooLarge", 2),
            ("sessions.captured", 1),
            ("commits.looked", 1),
            ("links", 1),
        ],
    );
    assert_eq!(repo.links(&commit), [made(&small)]);
    assert_nowhere(&repo, &["Heron begins"]);
    repo.store().assert_sound();
}

// REQ-CAPTURE-007, REQ-STORE-005: a long session would be cut, or be too much for a scan.
#[test]
fn a_transcript_of_ten_megabytes() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let mut claude = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 1, DAY);
    let mut codex = Agent::past(&sandbox, Program::Codex, &repo.dir, 2, DAY);
    for agent in [&mut claude, &mut codex] {
        for n in 0..11 {
            agent.prompt(&format!("Part {n}: {}", fake::letters(n + 1, 1_000_000)));
        }
        agent.set_modified(DAY);
    }
    let texts = [&claude, &codex].map(|agent| std::fs::read(&agent.transcript).unwrap());
    pack(&sandbox, &codex.transcript);
    repo.register(&["init"]).ok();
    let found = repo.scan(&["--since", "2026-01-10"]);
    assert_eq!(found.at("sessions.captured").number(), 2);
    for (agent, text) in [&claude, &codex].iter().zip(texts) {
        let is_whole = repo.store().snapshot(&agent.key()).transcript == text;
        assert!(is_whole, "{} differs from its file", agent.key());
    }
    repo.store().assert_sound();
}

/// The words of `PATH` for a machine that has Git and no zstd.
fn path_without_zstd(sandbox: &Sandbox) -> String {
    let caller = std::env::var_os("PATH").unwrap();
    let git = std::env::split_paths(&caller)
        .map(|dir| dir.join("git"))
        .find(|path| path.is_file())
        .expect("Git is on PATH");
    let dir = sandbox.path("no-zstd");
    let script = format!("#!/bin/sh\nexec '{}' \"$@\"\n", text(&git));
    e2e::put_program(&dir.join("git"), script);
    text(&dir).to_string()
}

// REQ-CAPTURE-007, REQ-CAPTURE-008, DECISIONS D36: without zstd the packed sessions would be left out without a word, or the whole scan
// would fail; and with `register.strict` a script would not learn of it.
#[test]
fn without_zstd_a_packed_file_is_named_as_compressed() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let (packed, _) = past_work(&sandbox, Program::Codex, &repo, 1, DAY, "a.txt");
    pack(&sandbox, &packed.transcript);
    let (plain, _) = past_work(&sandbox, Program::Codex, &repo, 2, DAY + HOUR, "b.txt");
    repo.register(&["init"]).ok();
    let path = path_without_zstd(&sandbox);
    let scan = |args: &[&str]| repo.env.register_with(&repo.dir, args, &[("PATH", &path)]);
    let run = scan(&["scan", "--since", "2026-01-10"]);
    run.ok()
        .says("compressed")
        .says("zstd")
        .hides(&packed.native);
    let json = scan(&["scan", "--since", "2026-01-10", "--json"])
        .ok()
        .json();
    assert_numbers(
        &json,
        &[
            ("files.refused.compressed", 1),
            ("sessions.unchanged", 1),
            ("commits.looked", 2),
        ],
    );
    repo.git(&["config", "register.strict", "true"]);
    let strict = scan(&["scan", "--since", "2026-01-10"]);
    strict.status(2);
    assert!(!strict.err().trim().is_empty(), "{}", strict.describe());
    let strict = scan(&["scan", "--since", "2026-01-10", "--json"]);
    // ARCHITECTURE §7.5: with status 2 the document says what could not be done.
    assert!(!strict.status(2).json().at("error").text().is_empty());
    assert_eq!(repo.session_keys(), [plain.key()]);
    // With the program, the same scan takes it, and a strict one has nothing to say.
    let found = repo.scan(&["--since", "2026-01-10"]);
    assert_eq!(captured(&found), [packed.key()]);
}

// REQ-CAPTURE-007, REQ-CAPTURE-008, ARCHITECTURE §7.2: a file that cannot be read would end the scan, or a link in an agent's folder
// would bring a file from anywhere into the register.
#[test]
fn a_file_that_cannot_be_read_costs_only_itself() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    // No permission. (The suite runs without the right to read everything.)
    let mut closed = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 1, DAY);
    closed.prompt("Ibis one");
    closed.set_modified(DAY);
    std::fs::set_permissions(&closed.transcript, PermissionsExt::from_mode(0o000)).unwrap();
    assert!(
        std::fs::read(&closed.transcript).is_err(),
        "the right to read everything"
    );
    // A link that leads out of the agent's folders.
    let mut outside = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 2, DAY);
    outside.prompt("Ibis two");
    outside.set_modified(DAY);
    let moved = sandbox.path("elsewhere.jsonl");
    std::fs::rename(&outside.transcript, &moved).unwrap();
    symlink(&moved, &outside.transcript).unwrap();
    // A packed file that is cut in the middle.
    let mut torn = Agent::past(&sandbox, Program::Codex, &repo.dir, 3, DAY);
    torn.prompt(&format!("Ibis three {}", fake::letters(1, 50_000)));
    pack(&sandbox, &torn.transcript);
    let packed = format!("{}.zst", text(&torn.transcript));
    let bytes = std::fs::read(&packed).unwrap();
    std::fs::write(&packed, &bytes[..bytes.len() / 2]).unwrap();
    let (good, commit) = past_work(&sandbox, Program::Codex, &repo, 4, DAY + HOUR, "a.txt");

    repo.register(&["init"]).ok();
    let found = repo.scan(&["--since", "2026-01-10"]);
    assert_numbers(
        &found,
        &[
            ("files.refused.unreadable", 3),
            ("sessions.captured", 1),
            ("commits.looked", 1),
            ("links", 1),
        ],
    );
    assert_eq!(repo.links(&commit), [made(&good)]);
    assert_nowhere(&repo, &["Ibis one", "Ibis two", "Ibis three"]);
    repo.git(&["config", "register.strict", "true"]);
    repo.register(&["scan", "--since", "2026-01-10"])
        .status(2)
        .hides("Ibis");
}

// REQ-CAPTURE-007, REQ-REDACT-001, REQ-NFR-006: a scan reads every old transcript at once: a token in one of them would lie in `.git` or
// be printed as a title.
#[test]
fn a_secret_in_an_old_transcript_reaches_nothing() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let fakes = fake::secrets(7);
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = Agent::past(&sandbox, program, &repo.dir, n, DAY);
        for fake in &fakes {
            agent.prompt(&fake.shown);
        }
        let call = agent.open_call(&repo.dir, "env");
        let shown: Vec<&str> = fakes.iter().map(|fake| fake.shown.as_str()).collect();
        agent.close_call(call, &shown.join("\n"));
        if program == Program::Codex {
            pack(&sandbox, &agent.transcript);
        }
    }
    repo.register(&["init"]).ok();
    let runs = [
        repo.register(&["scan", "--since", "all", "--dry-run"]),
        repo.register(&["scan", "--since", "all"]),
        repo.register(&["scan", "--since", "all", "--json"]),
    ];
    assert_eq!(runs[2].json().at("sessions.unchanged").number(), 2);
    for fake in &fakes {
        assert_nowhere(&repo, &[&fake.secret]);
        for run in &runs {
            run.ok().hides(&fake.secret);
        }
    }
}

// ---------------------------------------------------------------------------------------------- pause, purge

// REQ-PRIV-004: a scan would record what a person had stopped recording. Commits are still linked to the sessions that are there (packet
// M3-7b, decision 11).
#[test]
fn a_paused_register_captures_no_session() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let (mut known, _) = past_work(&sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
    leave_edit(&mut known, &repo, DAY + HOUR, "left.txt");
    repo.register(&["init"]).ok();
    repo.scan(&["--since", "2026-01-10"]);
    let by_hand = repo.commit_at(DAY + DAYS, &["left.txt"], "By a person");
    let (new, by_new) = past_work(&sandbox, Program::Codex, &repo, 2, DAY + 2 * DAYS, "b.txt");
    repo.register(&["pause"]).ok();
    let text = repo.register(&["scan", "--since", "2026-01-10"]);
    text.ok().says("paused");
    let found = repo.scan(&["--since", "2026-01-10"]);
    assert_eq!(found.at("sessions.isPaused"), &Json::Bool(true));
    assert_eq!(found.at("sessions.captured").number(), 0);
    assert_eq!(captured(&found), Vec::<String>::new());
    assert_nowhere(&repo, &[&new.native]);
    assert_eq!(
        repo.link_records(&by_hand),
        [format!("{} assisted files:1 scan", known.key())]
    );
    assert_eq!(repo.link_records(&by_new), Vec::<String>::new());
    repo.register(&["resume"]).ok();
    let found = repo.scan(&["--since", "2026-01-10"]);
    assert_eq!(found.at("sessions.isPaused"), &Json::Bool(false));
    assert_eq!(captured(&found), [new.key()]);
    assert_eq!(repo.link_records(&by_new), [made(&new)]);
}

// REQ-CAPTURE-007, REQ-PRIV-002 ("never captures that session again"): the transcript still lies in the agent's folder, and the next
// scan would bring back what a person had deleted. The tombstone is written as FORMATS §3.4 has it, because this version has no
// `purge` yet.
#[test]
fn a_purged_session_is_never_captured_again() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    let mut purged = Agent::past(&sandbox, Program::ClaudeCode, &repo.dir, 1, DAY);
    purged.prompt("Egret leaves");
    purged.set_modified(DAY);
    let (kept, _) = past_work(&sandbox, Program::Codex, &repo, 2, DAY + HOUR, "a.txt");
    repo.register(&["init"]).ok();
    repo.store().add_records(&[tombstone(&purged.key(), None)]);
    for _ in 0..2 {
        let found = repo.scan(&["--since", "all"]);
        assert_eq!(found.at("sessions.purged").number(), 1);
        assert!(!captured(&found).contains(&purged.key()));
    }
    assert_eq!(repo.store().snapshots(&purged.key()).len(), 0);
    assert_nowhere(&repo, &["Egret leaves"]);
    assert_eq!(repo.store().snapshots(&kept.key()).len(), 1);
}

// ---------------------------------------------------------------------------------------------- what it says and leaves

/// A past with something of every kind: sessions here and elsewhere, a refused file, commits of an agent and of a person, and an amend.
fn a_past(sandbox: &Sandbox) -> Repo {
    let repo = sandbox.repo("code");
    let other = sandbox.repo("other");
    let (mut first, _) = past_work(sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
    leave_edit(&mut first, &repo, DAY + 1800, "left.txt");
    past_work(sandbox, Program::Codex, &repo, 2, DAY + HOUR, "b.txt");
    past_work(sandbox, Program::Codex, &other, 3, DAY + 2 * HOUR, "c.txt");
    past_work(
        sandbox,
        Program::ClaudeCode,
        &repo,
        4,
        DAY + 3 * HOUR,
        "private.txt",
    );
    repo.git_dated(
        DAY + 4 * HOUR,
        &["commit", "-q", "--amend", "-m", "Amended"],
    );
    repo.commit_at(DAY + 5 * HOUR, &["left.txt"], "By a person");
    repo.register(&["init"]).ok();
    repo.git(&["config", "register.exclude", "private.txt"]);
    repo
}

// REQ-CAPTURE-007, REQ-CAPTURE-005: the register would grow with every scan.
#[test]
fn a_second_scan_changes_nothing() {
    in_each_sandbox(|sandbox| {
        let repo = a_past(sandbox);
        let first = repo.scan(&["--since", "all"]);
        assert_eq!(first.at("sessions.captured").number(), 2);
        assert_eq!(first.at("links").number(), 3);
        let head = repo.store().ledger_head();
        let before = repo.store().whole_picture();
        let second = repo.scan(&["--since", "all"]);
        assert_eq!(second.at("sessions.captured").number(), 0);
        assert_eq!(second.at("sessions.grown").number(), 0);
        assert_eq!(second.at("sessions.unchanged").number(), 2);
        assert_eq!(second.at("links").number(), 0);
        assert_eq!(second.at("captured").items().len(), 0);
        repo.register(&["scan", "--since", "2026-01-10"]).ok();
        repo.register(&["scan"]).ok();
        assert_eq!(repo.store().ledger_head(), head);
        before.assert_same(&repo.store().whole_picture());
    });
}

// REQ-CAPTURE-007: a person who only asks would find it done, or would be told other numbers than those of the scan that follows.
#[test]
fn a_dry_run_says_what_the_scan_then_does_and_writes_nothing() {
    in_each_sandbox(|sandbox| {
        let repo = a_past(sandbox);
        for since in ["2026-01-10", "all"] {
            let before = repo.store().whole_picture();
            let asked = repo.scan(&["--since", since, "--dry-run"]);
            repo.register_watched(&["scan", "--since", since, "--dry-run"])
                .ok();
            before.assert_same(&repo.store().whole_picture());
            assert_eq!(asked.at("isDryRun"), &Json::Bool(true));
            let done = repo.scan(&["--since", since]);
            assert_eq!(done.at("isDryRun"), &Json::Bool(false));
            for part in ["since", "files", "sessions", "commits", "links"] {
                assert_eq!(asked.at(part), done.at(part), "{part} with --since {since}");
            }
            assert_eq!(captured(&asked), captured(&done));
        }
    });
}

// REQ-CAPTURE-007, REQ-QUERY-006: a program that reads the document would miss a key, or find one that nothing describes (FORMATS §8, and
// `sessions.before` of packet M3-7b, decision 9). `captured` has the sessions "as the elements of `sessions`".
#[test]
fn the_document_has_the_keys_of_the_format() {
    fn sorted(mut keys: Vec<&str>) -> Vec<&str> {
        keys.sort_unstable();
        keys
    }
    let sandbox = sandbox(None);
    let repo = a_past(&sandbox);
    let found = repo.scan(&["--since", "2026-01-10"]);
    for document in [&found, &repo.scan(&[]), &repo.scan(&["--dry-run"])] {
        for (path, keys) in [
            (
                "",
                &[
                    "captured", "commits", "files", "isDryRun", "links", "sessions", "since",
                ][..],
            ),
            ("files", &["notOpened", "opened", "refused"]),
            (
                "files.refused",
                &["compressed", "excluded", "newer", "tooLarge", "unreadable"],
            ),
            (
                "sessions",
                &[
                    "before",
                    "captured",
                    "elsewhere",
                    "grown",
                    "isPaused",
                    "purged",
                    "unchanged",
                ],
            ),
            ("commits", &["looked", "rewritten", "unreachable"]),
        ] {
            let part = if path.is_empty() {
                document
            } else {
                document.at(path)
            };
            assert_eq!(sorted(part.keys()), keys, "the keys of {path:?}");
        }
    }
    assert_eq!(found.at("since").text(), "2026-01-10T00:00:00Z");
    assert_eq!(found.at("files.opened").number(), 4);
    assert_eq!(found.at("files.notOpened").number(), 0);
    let listed = repo.register(&["sessions", "--json"]).ok().json();
    assert_eq!(found.at("captured").items(), listed.at("sessions").items());
}

// REQ-CAPTURE-007: "One line for each session it captured, as `sessions` prints it, and the numbers": a person would have to read JSON.
#[test]
fn the_text_has_a_line_for_each_session_and_the_numbers() {
    let sandbox = sandbox(None);
    let repo = a_past(&sandbox);
    let run = repo.register(&["scan", "--since", "2026-01-10"]);
    run.ok().is_safe_for_a_terminal();
    let said = run.out();
    let listed = repo.register(&["sessions"]).ok().out();
    for (provider, n) in [("claude-code", 1), ("codex", 2)] {
        let title = if n == 1 {
            "Please write a.txt"
        } else {
            "Please write b.txt"
        };
        let line = |text: &str| {
            let mut lines = text.lines().filter(|line| line.contains(title));
            let line = lines.next().map(str::to_string);
            assert!(
                lines.next().is_none(),
                "{title:?} stands in two lines\n{text}"
            );
            line.unwrap_or_else(|| panic!("no line for {provider}\n{text}"))
        };
        assert_eq!(line(&said), line(&listed));
    }
    for word in ["elsewhere", "excluded", "link"] {
        assert!(said.contains(word), "{word:?} is not said\n{said}");
    }
}

// REQ-CAPTURE-007: "A transcript file that was last changed before the bound is not opened": each scan would read the files of years.
#[test]
fn a_file_from_before_the_bound_is_not_opened() {
    let sandbox = sandbox(None);
    let repo = sandbox.repo("code");
    past_work(&sandbox, Program::ClaudeCode, &repo, 1, DAY, "a.txt");
    let (late, _) = past_work(
        &sandbox,
        Program::ClaudeCode,
        &repo,
        2,
        DAY + 5 * DAYS,
        "b.txt",
    );
    repo.register(&["init"]).ok();
    let found = repo.scan(&["--since", "2026-01-12"]);
    assert_eq!(captured(&found), [late.key()]);
    assert_eq!(found.at("files.opened").number(), 1);
    assert_eq!(found.at("files.notOpened").number(), 1);
}

// REQ-CAPTURE-007: with years of sessions a person would sit before a silent program. "With more than 1,000 files to open it says so in
// one line on standard error before it starts."
#[test]
fn many_files_are_announced_in_one_line() {
    let sandbox = sandbox(None);
    let repo = registered(&sandbox, "code");
    let other = sandbox.repo("other");
    let file = |n: u32| {
        let mut agent = Agent::past(&sandbox, Program::Codex, &other.dir, n, DAY + u64::from(n));
        agent.prompt("Elsewhere");
    };
    (0..1000).for_each(file);
    let run = repo.register(&["scan", "--json", "--since", "2026-01-10"]);
    assert_eq!(run.ok().err(), "");
    assert_eq!(run.json().at("sessions.elsewhere").number(), 1000);
    file(1000);
    for args in [
        &["scan", "--since", "2026-01-10"][..],
        &["scan", "--json", "--since", "all"],
    ] {
        let run = repo.register(args);
        assert_eq!(run.ok().err().lines().count(), 1, "{}", run.describe());
        assert!(
            run.err().contains("1,001") || run.err().contains("1001"),
            "{}",
            run.describe()
        );
    }
    assert_eq!(repo.store().ledger_head(), None);
}

// REQ-PRIV-001: a scan would talk to a remote. Every Git that it starts is written down, and none of them is one that can.
#[test]
fn a_scan_uses_no_network() {
    let sandbox = sandbox(None);
    let repo = a_past(&sandbox);
    let missing = sandbox.path("nobody is here.git");
    repo.git(&["remote", "add", "origin", text(&missing)]);
    repo.git(&["config", "register.origin.share", "all"]);
    repo.git(&["config", "register.origin.fetch", "true"]);
    repo.git(&["config", "register.origin.auto", "true"]);
    let caller = std::env::var_os("PATH").unwrap();
    let git = std::env::split_paths(&caller)
        .map(|dir| dir.join("git"))
        .find(|path| path.is_file())
        .unwrap();
    let (dir, log) = (sandbox.path("spy"), sandbox.path("calls"));
    let script = format!(
        "#!/bin/sh\necho \"$*\" >>'{}'\nexec '{}' \"$@\"\n",
        text(&log),
        text(&git)
    );
    e2e::put_program(&dir.join("git"), script);
    let path = format!("{}:{}", text(&dir), caller.to_str().unwrap());
    let run = repo
        .env
        .register_with(&repo.dir, &["scan", "--since", "all"], &[("PATH", &path)]);
    run.ok();
    let calls = std::fs::read_to_string(&log).expect("a scan runs Git");
    for word in [
        "fetch",
        "push",
        "ls-remote",
        "pull",
        "clone",
        "remote-",
        "send-pack",
        "fetch-pack",
    ] {
        let uses = calls
            .lines()
            .filter(|line| {
                line.split(' ')
                    .any(|arg| arg == word || (word == "remote-" && arg.starts_with(word)))
            })
            .collect::<Vec<_>>();
        assert!(uses.is_empty(), "a scan ran {uses:?}");
    }
    assert!(!run.all().contains(text(Path::new(&missing))));
}
