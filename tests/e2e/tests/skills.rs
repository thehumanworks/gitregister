//! Bundled guides as seen by an agent with just the binary (ARCHITECTURE §5.9).

use std::fs;

use e2e::{Sandbox, Started, Transcript, text};

const CLAUDE_SETUP: &[&str] = &[
    "skills",
    "install",
    "gitregister-setup",
    "--agent",
    "claude-code",
];

// REQ-SKILL-001, REQ-INST-005: discovery and both guides are available before any setup.
#[test]
fn list_and_load_need_neither_git_nor_home() {
    let sandbox = Sandbox::new();
    let empty = sandbox.path("tmp");
    let offline = |args: &[&str]| {
        let mut command = sandbox.env.register_command(&empty, args);
        command.env_remove("HOME").env("PATH", &empty);
        let run = Started::new(command, b"").wait();
        assert!(run.ok().stderr.is_empty(), "{}", run.describe());
        String::from_utf8(run.stdout).unwrap()
    };
    let list = offline(&["skills"]);
    assert_eq!(offline(&["skills", "list"]), list);
    for name in ["gitregister", "gitregister-setup"] {
        let described = list.lines().any(|line| {
            let mut words = line.split_whitespace();
            words.next() == Some(name) && words.next().is_some()
        });
        assert!(described, "missing {name} or its purpose in {list}");
        let guide = offline(&["skills", "load", name]);
        let (header, body) = guide
            .strip_prefix("---\n")
            .unwrap()
            .split_once("\n---\n")
            .unwrap();
        assert!(header.lines().any(|line| line == format!("name: {name}")));
        assert!(header.contains("description:"));
        assert!(!body.trim().is_empty() && body.ends_with('\n'));
        if name == "gitregister" {
            assert_eq!(offline(&["skills", "load"]), guide);
        }
        let alias = sandbox.env.git_register(&empty, &["skills", "load", name]);
        assert_eq!(alias.ok().stdout, guide.as_bytes());
    }
    assert_eq!(fs::read_dir(empty).unwrap().count(), 0);
}

// REQ-SKILL-002, REQ-NFR-006: preserve an edited copy even if the entire bundle matches up to its last byte.
#[test]
fn install_keeps_the_users_copy_and_load_ignores_it() {
    let sandbox = Sandbox::new();
    let home = sandbox.env.home();
    let git = |args: &[&str]| sandbox.env.git_register(&home, args);
    let guide = git(&["skills", "load"]).ok().out();
    let file = home.join(".agents/skills/gitregister/SKILL.md");
    git(&["skills", "install"]).ok().says(text(&file));
    assert_eq!(fs::read(&file).unwrap(), guide.as_bytes());
    assert!(!home.join(".claude").exists());
    assert!(!home.join(".agents/skills/gitregister-setup").exists());

    let edited = format!("{guide}private-local-note\n");
    fs::write(&file, &edited).unwrap();
    git(&["skills", "install", "gitregister", "--agent", "codex"])
        .refused(2)
        .says("skills load")
        .hides("private-local-note");
    assert_eq!(git(&["skills", "load"]).ok().out(), guide);
    assert_eq!(fs::read_to_string(file).unwrap(), edited);
}

// REQ-SKILL-002, REQ-NFR-008: the Claude override replaces its base. A repeat must not rewrite the file.
#[test]
fn claude_install_respects_the_users_directory() {
    let sandbox = Sandbox::new();
    let home = sandbox.env.home();
    let base = sandbox.path("Claude privé\nsettings");
    let file = base.join("skills/gitregister-setup/SKILL.md");
    let install = || {
        sandbox
            .env
            .register_with(&home, CLAUDE_SETUP, &[("CLAUDE_CONFIG_DIR", text(&base))])
    };
    let guide = sandbox
        .env
        .register(&home, &["skills", "load", "gitregister-setup"]);
    install()
        .ok()
        .is_safe_for_a_terminal()
        .says("privé\\u{a}settings/skills/gitregister-setup/SKILL.md");
    assert_eq!(fs::read(&file).unwrap(), guide.ok().stdout);
    let handle = fs::File::options().write(true).open(&file).unwrap();
    handle.set_modified(std::time::UNIX_EPOCH).unwrap();
    drop(handle);
    let mut permissions = file.metadata().unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions).unwrap();
    install().ok();
    assert_eq!(
        file.metadata().unwrap().modified().unwrap(),
        std::time::UNIX_EPOCH
    );
    assert_eq!(fs::read(file).unwrap(), guide.stdout);
    assert_eq!(fs::read_dir(home).unwrap().count(), 0);
}

// REQ-SKILL-002, REQ-STORE-004: check the repository's other worktrees, in both directions.
#[test]
fn neither_agent_can_install_into_another_worktree() {
    let sandbox = Sandbox::new();
    let main = sandbox.repo("code");
    let linked = sandbox.worktree(&main, "linked");
    let before = main.picture();
    let other = linked.picture();
    sandbox
        .env
        .register_with(
            &main.dir.join("src"),
            &["skills", "install", "--agent", "claude-code"],
            &[("CLAUDE_CONFIG_DIR", text(&linked.dir.join("new/config")))],
        )
        .refused(2);
    sandbox
        .env
        .register_with(
            &linked.dir,
            &["skills", "install"],
            &[("HOME", text(&main.dir))],
        )
        .refused(2);
    // A valid destination outside both worktrees must still work.
    linked.git_register(&["skills", "install"]).ok();
    before.assert_same(&main.picture());
    other.assert_same(&linked.picture());
    assert!(!main.register_dir().exists());
}

// REQ-SKILL-001, REQ-SKILL-002: follow setup as far as the preview. Only an explicit init may enable capture.
#[test]
fn setup_stops_before_changing_hooks() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    let home = sandbox.env.home();
    let before = repo.picture();
    let setup = repo.git_register(&["skills", "load", "gitregister-setup"]);
    setup
        .ok()
        .says("status")
        .says("doctor")
        .says("init --dry-run");
    let file = home.join(".claude/skills/gitregister-setup/SKILL.md");
    repo.git_register(CLAUDE_SETUP).ok().says(text(&file));
    assert_eq!(fs::read(&file).unwrap(), setup.stdout);
    for args in [&["status"][..], &["doctor"], &["init", "--dry-run"]] {
        repo.git_register(args).ok();
    }
    before.assert_same(&repo.picture());
    assert!(!repo.register_dir().exists());
    assert!(!home.join(".claude/settings.json").exists());
    assert!(!home.join(".codex/hooks.json").exists());

    for args in [&["init"][..], &["uninstall", "--agents"]] {
        repo.git_register(args).ok();
        assert_eq!(fs::read(&file).unwrap(), setup.stdout);
        assert!(!home.join(".agents").exists());
    }
}

// REQ-SKILL-001: use the default guide to distinguish a writing tool from a link alone.
#[test]
fn history_distinguishes_evidence_from_a_guess() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    repo.write(
        "limits.txt",
        "request_timeout_seconds = 30\nretry_attempts = 2\n",
    );
    repo.commit("Bound the wait");
    let file = Transcript::new("my-agent", "timer")
        .cwd(&repo.dir)
        .line(r#"{"kind":"prompt","at":1766361600,"text":"Limit slow requests"}"#)
        .line(r#"{"kind":"tool","at":1766361610,"tool":{"name":"Write","args":{"content":"request_timeout_seconds = 30"},"status":"success"},"files":["limits.txt"]}"#)
        .save(&sandbox.path("timer.jsonl"));
    repo.register(&["import", &file]).ok();
    repo.register(&["link", "HEAD", "my-agent:timer"]).ok();
    let before = repo.store().whole_picture();
    let guide = repo.git_register(&["skills", "load"]);
    guide.ok().says("why").hides("Limit slow requests");
    before.assert_same(&repo.store().whole_picture());

    for (line, evidence) in [
        ("limits.txt:1", "exact"),
        ("limits.txt:2", "candidate"),
        ("readme.txt:1", "unavailable"),
    ] {
        guide.says(evidence);
        let answer = repo.git_register(&["why", "HEAD", line]);
        assert_eq!(answer.ok().out().lines().next(), Some(evidence));
        if evidence == "exact" {
            answer.says("Limit slow requests").says("my-agent:timer");
        }
    }
}
