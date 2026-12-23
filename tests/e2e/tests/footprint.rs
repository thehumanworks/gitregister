//! ARCHITECTURE §9.1, "Footprint": whatever gitregister does, the user's repository stays as it was, and nothing of
//! the register is seen or sent by ordinary Git commands.

use e2e::{Format, Repo, Sandbox, Transcript, fake, text};

/// What a person sees of the repository through ordinary Git commands.
fn seen_by_git(repo: &Repo) -> String {
    [
        vec!["log", "--all", "--format=%H %D %s"],
        vec!["for-each-ref"],
        vec!["stash", "list"],
        vec!["count-objects", "-v"],
        vec!["fsck", "--full"],
        vec!["config", "--local", "--list"],
    ]
    .iter()
    .map(|args| format!("$ git {}\n{}\n", args.join(" "), repo.git(args)))
    .collect()
}

fn captured(sandbox: &Sandbox, repo: &Repo, session: &str) -> String {
    let file = Transcript::new("my-agent", session)
        .cwd(&repo.dir)
        .prompt("Change the readme")
        .edit(&repo.dir.join("readme.txt"))
        .response("Done")
        .save(&sandbox.path(&format!("{session}.jsonl")));
    repo.register(&["import", &file]).ok();
    file
}

// REQ-STORE-001, REQ-STORE-004: a user would find a file, the index, a ref or the stash changed after a command.
#[test]
fn no_command_changes_the_code_repository() {
    let sandbox = Sandbox::new();
    for format in [Format::Sha1, Format::Sha256] {
        let repo = sandbox.repo_with(format.name(), format);
        repo.make_messy();
        let start = seen_by_git(&repo);
        let transcript = Transcript::new("my-agent", "run_1")
            .cwd(&repo.dir)
            .prompt("Change the readme");
        let path = sandbox.path("t.jsonl");
        let file = transcript.save(&path);
        let broken = sandbox.file("broken.jsonl", "not a transcript\n");
        let commands: [(&[&str], i32); 12] = [
            (&["status"], 0),
            (&["doctor"], 0),
            (&["init"], 0),
            (&["init"], 0),
            (&["import", &file], 0),
            (&["import", &file, "--json"], 0),
            (&["import", &broken], 2),
            (&["status"], 0),
            (&["status", "--json"], 0),
            (&["doctor"], 0),
            (&["doctor", "--json"], 0),
            (&["redact", "--check", &file], 0),
        ];
        for (args, status) in commands {
            repo.register_watched(args).status(status);
        }
        transcript.edit(&repo.dir.join("readme.txt")).save(&path);
        repo.register_watched(&["import", &file]).ok();
        repo.store().assert_sound();
        assert_eq!(
            seen_by_git(&repo),
            start,
            "what Git shows changed ({})",
            format.name()
        );
    }
}

// REQ-STORE-001: a user would find data of gitregister somewhere else than in `.git/register`.
#[test]
fn everything_is_in_the_register_directory() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let word = fake::letters(3, 24);
    let file = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt(&word)
        .save(&sandbox.path("t.jsonl"));
    repo.register_watched(&["import", &file]).ok();
    let store = repo.store();
    assert_eq!(store.path, repo.git_dir().join("register/store.git"));
    assert!(
        !store.find(&word).is_empty(),
        "the store does not hold the transcript"
    );
    assert_eq!(store.git(&["rev-parse", "--is-bare-repository"]), "true");
    // The home directory and the temporary directory of the user are as empty as before.
    for dir in ["home", "tmp"] {
        let left: Vec<_> = std::fs::read_dir(sandbox.path(dir)).unwrap().collect();
        assert!(left.is_empty(), "{dir} holds {left:?}");
    }
}

// REQ-STORE-001: a user who imports a transcript first would be sent to another command, although the store is made
// "by `git register init` or by the first command that needs it" (ARCHITECTURE §4.1).
#[test]
fn the_first_command_that_needs_the_store_makes_it() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    let file = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Hello")
        .save(&sandbox.path("t.jsonl"));
    repo.register_watched(&["import", &file]).ok();
    repo.store().assert_sound();
    assert_eq!(repo.recorded_sessions(), 1);
}

// REQ-STORE-001, REQ-STORE-004: a user who only looks would find a register that they did not ask for.
#[test]
fn commands_that_only_look_create_nothing() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    let file = Transcript::new("my-agent", "run_1")
        .prompt("Hello")
        .save(&sandbox.path("t.jsonl"));
    for args in [
        &["status"][..],
        &["status", "--json"],
        &["doctor"],
        &["doctor", "--json"],
        &["redact", "--check", &file],
        &["--help"],
        &["--version"],
    ] {
        repo.register_watched(args).ok();
        assert!(
            !repo.register_dir().exists(),
            "{args:?} made {}",
            repo.register_dir().display()
        );
    }
}

// REQ-STORE-001: records would leave the machine with an ordinary clone, fetch or push.
#[test]
fn a_clone_a_fetch_and_a_mirror_push_carry_nothing_of_the_register() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let early = sandbox.clone_of(&repo, "early", &[]);
    captured(&sandbox, &repo, "run_1");
    repo.write("later.txt", "later\n");
    repo.commit("After the import");

    let plain = sandbox.clone_of(&repo, "plain", &[]);
    let mirror = sandbox.clone_of(&repo, "mirror", &["--mirror"]);
    early.git(&["fetch", "-q", "origin", "+refs/*:refs/all/*"]);
    let pushed = sandbox.bare("pushed", Format::Sha1);
    repo.git(&["push", "-q", "--mirror", text(&pushed.dir)]);
    let pulled = sandbox.clone_of(&repo, "pulled", &["--depth=1"]);
    pulled.git(&["pull", "-q", "--unshallow"]);

    let ours = repo.store().objects();
    assert!(ours.len() >= 6, "the store has only {} objects", ours.len());
    for other in [&plain, &mirror, &early, &pushed, &pulled] {
        let name = other.dir.display();
        assert!(
            !other.refs().contains("register"),
            "{name} has {}",
            other.refs()
        );
        assert!(!other.register_dir().exists(), "{name} has a register");
        for (id, _) in &ours {
            assert_ne!(
                other.git_run(&["cat-file", "-e", id]).status,
                Some(0),
                "{name} has the object {id}"
            );
        }
    }
}

// REQ-STORE-001: a user's `git gc` would remove what was recorded, or `git register` would lose it with a pruning.
#[test]
fn cleaning_the_code_repository_leaves_the_register_whole() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    captured(&sandbox, &repo, "run_1");
    let before = repo.store().picture();
    repo.git(&["reflog", "expire", "--expire=now", "--all"]);
    repo.git(&["gc", "-q", "--prune=now"]);
    repo.git(&["clean", "-q", "-ffdx"]);
    before.assert_same(&repo.store().picture());
    repo.store().assert_sound();
}

// REQ-STORE-004: a command run by a Git hook would write into the commit that is being made.
#[test]
fn a_command_inside_a_git_hook_leaves_the_commit_alone() {
    let sandbox = Sandbox::new();
    // Two equal repositories; in one of them the hooks run gitregister.
    let plain = sandbox.repo("plain");
    let repo = sandbox.registered("code");
    let file = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Hello")
        .save(&sandbox.path("t.jsonl"));
    let hooks = repo.git_dir().join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    for hook in ["pre-commit", "post-commit"] {
        let script = format!(
            "#!/bin/sh\n'{}' import '{file}' >>'{}' 2>&1\n",
            text(&e2e::binary()),
            text(&sandbox.path("hook.log"))
        );
        let path = hooks.join(hook);
        std::fs::write(&path, script).unwrap();
        make_executable(&path);
    }
    for repo in [&plain, &repo] {
        repo.write("a file.txt", "new\n");
        repo.write("not in the commit.txt", "other\n");
        repo.git(&["add", "a file.txt"]);
        repo.git(&["commit", "-q", "-m", "Third commit", "--", "a file.txt"]);
    }
    let log = std::fs::read_to_string(sandbox.path("hook.log")).expect("the hooks ran");
    assert_eq!(repo.head(), plain.head(), "another commit was made\n{log}");
    assert_eq!(
        repo.git(&["status", "--porcelain"]),
        "?? \"not in the commit.txt\"",
        "{log}"
    );
    assert_eq!(repo.refs(), plain.refs());
    assert_eq!(
        repo.git(&["count-objects"]),
        plain.git(&["count-objects"]),
        "{log}"
    );
    assert_eq!(repo.store().entries("my-agent:run_1").len(), 1, "{log}");
    repo.store().assert_sound();
}

#[cfg(unix)]
fn make_executable(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

// REQ-STORE-001, REQ-STORE-004: a user's own Git settings or a variable that Git sets for hooks would redirect what is
// written, or run a program of the user inside the store.
#[test]
fn the_callers_git_settings_do_not_reach_the_store() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let file = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Hello")
        .save(&sandbox.path("t.jsonl"));
    let hooks = sandbox.path("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let ran = sandbox.path("a-hook-ran");
    for hook in ["reference-transaction", "post-commit", "pre-auto-gc"] {
        std::fs::write(
            hooks.join(hook),
            format!("#!/bin/sh\necho {hook} >>'{}'\n", text(&ran)),
        )
        .unwrap();
        make_executable(&hooks.join(hook));
    }
    let config = sandbox.file(
        "gitconfig",
        format!(
            "[core]\n\thooksPath = {}\n[commit]\n\tgpgSign = true\n[gc]\n\tauto = 1\n[init]\n\tdefaultRefFormat = reftable\n",
            text(&hooks)
        ),
    );
    let elsewhere = sandbox.path("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let index = sandbox.path("other-index");
    let before = repo.picture();
    repo.env
        .register_with(
            &repo.dir,
            &["import", &file],
            &[
                ("GIT_CONFIG_GLOBAL", &config),
                ("GIT_OBJECT_DIRECTORY", text(&elsewhere)),
                ("GIT_INDEX_FILE", text(&index)),
                ("GIT_DEFAULT_REF_FORMAT", "reftable"),
                ("GIT_DEFAULT_HASH", "sha256"),
            ],
        )
        .ok();
    before.assert_same(&repo.picture());
    assert!(
        !ran.exists(),
        "ran: {}",
        std::fs::read_to_string(&ran).unwrap_or_default()
    );
    assert!(!index.exists(), "another index was written");
    assert_eq!(
        std::fs::read_dir(&elsewhere).unwrap().count(),
        0,
        "objects went elsewhere"
    );
    assert_eq!(
        repo.store().git(&["rev-parse", "--show-object-format"]),
        "sha1"
    );
    repo.store().assert_sound();
    assert_eq!(
        repo.store()
            .snapshot("my-agent:run_1")
            .manifest
            .at("title")
            .text(),
        "Hello"
    );
}

// REQ-STORE-001: another user of the machine could read what the sessions hold.
#[cfg(unix)]
#[test]
fn only_the_owner_can_read_the_register() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    captured(&sandbox, &repo, "run_1");
    let mode = std::fs::metadata(repo.register_dir())
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o700, "the register's directory has mode {mode:o}");
}
