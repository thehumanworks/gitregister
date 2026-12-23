//! ARCHITECTURE §9.1, "Repositories": every kind of repository and every place in it that a user may work from.

use e2e::{Format, Repo, Sandbox, Transcript, text};

/// Runs every command that records or reads a session, and checks what each says and leaves behind. `session` is a new
/// session, `total` the number of sessions that the store then has.
fn works(sandbox: &Sandbox, repo: &Repo, session: &str, total: u64) {
    repo.register_watched(&["init"]).ok();
    let transcript = Transcript::new("my-agent", session)
        .cwd(&repo.dir)
        .prompt("Change the readme")
        .edit(&repo.dir.join("readme.txt"))
        .response("Done");
    let file = transcript.save(&sandbox.path(&format!("{session}.jsonl")));
    repo.register_watched(&["import", &file]).ok();

    let store = repo.store();
    store.assert_sound();
    let format = repo.git(&["rev-parse", "--show-object-format"]);
    assert_eq!(
        store.git(&["rev-parse", "--show-object-format"]),
        format,
        "the store's object format"
    );
    let snapshot = store.snapshot(&transcript.key());
    assert_eq!(snapshot.text(), transcript.text());
    assert_eq!(
        snapshot.manifest.at("scope").text(),
        "repo",
        "the session worked in this repository only"
    );

    assert_eq!(repo.recorded_sessions(), total);
    repo.register_watched(&["status"]).ok();
    let doctor = repo.register_watched(&["doctor", "--json"]);
    doctor.ok();
}

// REQ-STORE-003: a user of an ordinary repository could not record a session.
#[test]
fn a_repository_with_sha1_names() {
    let sandbox = Sandbox::new();
    works(&sandbox, &sandbox.repo("code"), "run_1", 1);
}

// REQ-STORE-003: a user of a repository with SHA-256 names could not record a session.
#[test]
fn a_repository_with_sha256_names() {
    let sandbox = Sandbox::new();
    works(
        &sandbox,
        &sandbox.repo_with("code", Format::Sha256),
        "run_1",
        1,
    );
}

// REQ-STORE-003, REQ-STORE-001: a session recorded in one worktree would be missing in the other.
#[test]
fn linked_worktrees_share_one_store() {
    let sandbox = Sandbox::new();
    let main = sandbox.repo("code");
    let linked = sandbox.worktree(&main, "topic");
    works(&sandbox, &linked, "from_linked", 1);
    works(&sandbox, &main, "from_main", 2);
    assert_eq!(linked.store().path, main.store().path);
    assert_eq!(linked.recorded_sessions(), 2);
    assert!(
        !linked.git_dir().join("register").exists(),
        "the linked worktree has a register of its own"
    );
    // The store stays when the worktree goes.
    main.git(&["worktree", "remove", "--force", text(&linked.dir)]);
    assert_eq!(main.recorded_sessions(), 2);
    main.store().assert_sound();
}

// REQ-STORE-003, REQ-CAPTURE-003: a session that worked in two worktrees of one repository would be called mixed.
#[test]
fn a_session_in_another_worktree_of_the_repository_has_the_scope_repo() {
    let sandbox = Sandbox::new();
    let main = sandbox.registered("code");
    let linked = sandbox.worktree(&main, "topic");
    let file = Transcript::new("my-agent", "run_1")
        .cwd(&main.dir)
        .prompt("Work in both")
        .edit(&main.dir.join("readme.txt"))
        .edit(&linked.dir.join("readme.txt"))
        .save(&sandbox.path("t.jsonl"));
    main.register(&["import", &file]).ok();
    assert_eq!(
        main.store()
            .snapshot("my-agent:run_1")
            .manifest
            .at("scope")
            .text(),
        "repo"
    );
}

// REQ-STORE-003: a server or a script with a bare repository could not ask what is recorded, or would get a store that
// captures (ARCHITECTURE §7.3: "everything except hooks and capture").
#[test]
fn a_bare_repository_can_be_asked_but_captures_nothing() {
    let sandbox = Sandbox::new();
    let source = sandbox.repo("code");
    let bare = sandbox.clone_of(&source, "bare.git", &["--bare"]);
    bare.register_watched(&["status"]).ok();
    bare.register_watched(&["doctor"]).ok();
    bare.register_watched(&["init"]).ok();
    assert_eq!(bare.store().path, bare.dir.join("register/store.git"));
    bare.register_watched(&["status"]).ok();
    bare.register_watched(&["doctor"]).ok();

    let before = bare.store().picture();
    let file = Transcript::new("my-agent", "run_1")
        .prompt("Hello")
        .save(&sandbox.path("t.jsonl"));
    bare.register_watched(&["import", &file])
        .refused(2)
        .says("bare");
    before.assert_same(&bare.store().picture());
    assert_eq!(bare.recorded_sessions(), 0);
}

// REQ-NFR-009, REQ-STORE-003: a user with a shallow clone could not record, or Git would fetch the rest of the history.
#[test]
fn a_shallow_clone() {
    let sandbox = Sandbox::new();
    let source = sandbox.repo("source");
    let repo = sandbox.clone_of(&source, "code", &["--depth=1"]);
    assert_eq!(repo.git(&["rev-parse", "--is-shallow-repository"]), "true");
    std::fs::rename(&source.dir, sandbox.path("gone")).unwrap();
    works(&sandbox, &repo, "run_1", 1);
}

// REQ-NFR-009, REQ-PRIV-001: a command in a partial clone would make Git contact the remote.
#[test]
fn a_partial_clone_is_not_completed_by_a_command() {
    let sandbox = Sandbox::new();
    let source = sandbox.repo("source");
    let repo = sandbox.clone_of(&source, "code", &["--filter=blob:none"]);
    let missing = || {
        repo.git(&["rev-list", "--objects", "--all", "--missing=print"])
            .matches('?')
            .count()
    };
    let before = missing();
    assert!(before > 0, "the clone has every object");
    // The remote is there while the commands run, so that a fetch would work and be seen.
    works(&sandbox, &repo, "run_1", 1);
    assert_eq!(missing(), before, "objects were fetched");
    // And without it nothing fails.
    std::fs::rename(&source.dir, sandbox.path("gone")).unwrap();
    works(&sandbox, &repo, "run_2", 2);
}

// REQ-STORE-003, REQ-STORE-004: a user in the middle of a bisect or a review would be moved off their commit or refused.
#[test]
fn a_detached_head() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    repo.git(&["checkout", "-q", "--detach", "HEAD~1"]);
    works(&sandbox, &repo, "run_1", 1);
}

// REQ-STORE-003: a user could not record the session that makes the first commit.
#[test]
fn a_repository_with_no_commit_yet() {
    let sandbox = Sandbox::new();
    for format in [Format::Sha1, Format::Sha256] {
        works(
            &sandbox,
            &sandbox.empty_repo(format.name(), format),
            format.name(),
            1,
        );
    }
}

// REQ-STORE-001: a command typed in a subdirectory would make a second register or fail.
#[test]
fn a_subdirectory_of_the_working_tree() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    let below = repo.from_dir("src");
    works(&sandbox, &below, "run_1", 1);
    assert_eq!(repo.recorded_sessions(), 1);
    assert!(repo.git_dir().join("register/store.git").is_dir());
}

// REQ-STORE-003: a user whose folders have a space or a letter outside ASCII could not use the tool.
#[test]
fn paths_with_a_space_and_letters_outside_ascii() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("Meine Projekte/größe 東京 'x'");
    repo.write("ein Ordner/naïve datei.txt", "x\n");
    repo.commit("Ein Name mit Leerzeichen");
    let transcript = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Ändere die Datei „naïve datei.txt“")
        .edit(&repo.dir.join("ein Ordner/naïve datei.txt"));
    let file = transcript.save(&sandbox.path("eine Sitzung – ü.jsonl"));
    repo.register_watched(&["import", &file]).ok();
    let snapshot = repo.store().snapshot("my-agent:run_1");
    assert_eq!(snapshot.text(), transcript.text());
    assert_eq!(snapshot.manifest.at("scope").text(), "repo");
    assert_eq!(
        snapshot.manifest.at("title").text(),
        "Ändere die Datei „naïve datei.txt“"
    );
    works(&sandbox, &repo.from_dir("ein Ordner"), "run_2", 2);
}

// REQ-STORE-001: a session recorded in a submodule would land in the outer repository, or change it.
#[test]
fn a_submodule_has_a_register_of_its_own() {
    let sandbox = Sandbox::new();
    let inner = sandbox.repo("inner");
    let outer = sandbox.repo("outer");
    outer.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "--quiet",
        "add",
        text(&inner.dir),
        "part",
    ]);
    outer.commit("Add a submodule");
    let part = outer.from_dir("part");
    works(&sandbox, &part, "run_1", 1);
    assert!(
        outer
            .git_dir()
            .join("modules/part/register/store.git")
            .is_dir()
    );
    assert!(
        !outer.git_dir().join("register").exists(),
        "the outer repository has a register"
    );
}

// REQ-INST-005, REQ-STORE-003: a user outside any repository would get a stack of Git errors, or a register in a place
// where no repository is.
#[test]
fn outside_any_repository() {
    let sandbox = Sandbox::new();
    let file = Transcript::new("my-agent", "run_1")
        .prompt("Hello")
        .save(&sandbox.path("t.jsonl"));
    let dir = sandbox.path("nowhere");
    std::fs::create_dir_all(&dir).unwrap();
    for args in [&["init"][..], &["status"], &["import", &file]] {
        sandbox
            .env
            .register(&dir, args)
            .refused(2)
            .says("repository");
    }
    // `doctor` answers with its checks: one of them fails and has a fix (ARCHITECTURE §7.5).
    let doctor = sandbox
        .env
        .register(&dir, &["doctor", "--json"])
        .status(1)
        .json();
    let failed: Vec<_> = doctor
        .at("checks")
        .items()
        .iter()
        .filter(|check| check.at("result").text() == "fail")
        .collect();
    assert!(!failed.is_empty(), "no check failed: {doctor:?}");
    assert!(
        failed
            .iter()
            .all(|check| !check.at("fix").text().is_empty())
    );
    // Looking for secrets in a file needs no repository.
    sandbox
        .env
        .register(&dir, &["redact", "--check", &file])
        .ok();
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        0,
        "something was made outside a repository"
    );
}
