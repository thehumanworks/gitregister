//! What `init` and `uninstall` are asked for and what they answer.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use super::{HOOKS, World, lines};
use crate::import::EXAMPLE;
use crate::{REFUSED, WAITS};
use register_core::json::Json;

fn text<'j>(json: &'j Json, key: &str) -> &'j str {
    json.get(key)
        .unwrap_or_else(|| panic!("{key}"))
        .as_str()
        .unwrap()
}

// REQ-INST-001, REQ-INST-005: words that are no choice are refused before anything is done.
#[test]
fn a_wrong_choice_stops_everything() {
    let world = World::new();
    let before = world.files();
    for (args, said) in [
        (
            &["--hooks", "file"][..],
            "'file' is no way to install Git hooks: files or config.",
        ),
        (
            &["--agent", "gemini"],
            "'gemini' is no agent that hooks are installed for: claude-code, codex, antigravity, pi.",
        ),
        (
            &["--agent", "codex", "--no-agents"],
            "--agent and --no-agents were both given.",
        ),
    ] {
        let ran = world.run(&[&["init"], args].concat());
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        assert_eq!(
            ran.err,
            format!("gitregister: {said} Run 'gitregister help init'.\n")
        );
        assert!(!fs::exists(world.register()).unwrap());
        assert_eq!(world.files(), before);
    }
}

// REQ-INST-002: the data says of each file what became of it.
#[test]
fn the_data_of_init_has_every_step() {
    let world = World::new();
    fs::remove_dir(world.dir.at("home/.codex")).unwrap();
    world.put(&world.hook("pre-push"), b"#!/usr/bin/perl\n", 0o755);
    let ran = world.run(&["init", "--hooks", "files", "--json"]);
    assert_eq!((ran.status, ran.err.as_str()), (1, ""));
    let json = ran.json();
    let Json::Object(members) = &json else {
        panic!()
    };
    let names: Vec<&str> = members.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        ["dryRun", "store", "program", "gitHooks", "agentHooks"]
    );
    assert_eq!(json.get("dryRun"), Some(&Json::Bool(false)));
    assert_eq!(text(&json, "program"), world.program());
    let store = json.get("store").unwrap();
    assert_eq!(
        text(store, "path"),
        format!("{}/store.git", world.register())
    );
    assert_eq!(
        (text(store, "result"), text(store, "objectFormat")),
        ("created", "sha1")
    );

    let hooks = json.get("gitHooks").unwrap();
    assert_eq!(text(hooks, "way"), "lines");
    let hooks = hooks.get("hooks").unwrap().as_array().unwrap();
    for (hook, name) in hooks.iter().zip(HOOKS) {
        assert_eq!(
            (text(hook, "hook"), text(hook, "path")),
            (name, &*world.hook(name))
        );
        let result = if name == "pre-push" {
            "notPossible"
        } else {
            "created"
        };
        assert_eq!(text(hook, "result"), result);
    }
    assert!(text(&hooks[3], "reason").contains("not a script"));
    assert!(text(&hooks[3], "byHand").contains("hook pre-push"));
    let agents = json.get("agentHooks").unwrap().as_array().unwrap();
    assert_eq!(
        (text(&agents[0], "agent"), text(&agents[0], "result")),
        ("claude-code", "created")
    );
    assert_eq!(
        (text(&agents[1], "agent"), text(&agents[1], "result")),
        ("codex", "left")
    );

    let json = world
        .run(&["init", "--hooks", "config", "--no-agents", "--json"])
        .json();
    let hooks = json.get("gitHooks").unwrap();
    assert_eq!(text(hooks, "way"), "config");
    let first = &hooks.get("hooks").unwrap().as_array().unwrap()[0];
    assert_eq!(
        text(first, "setting"),
        "hook.gitregister-prepare-commit-msg"
    );
    assert_eq!(text(first, "path"), world.dir.at("code/.git/config"));
    assert_eq!(text(json.get("store").unwrap(), "result"), "unchanged");
}

// REQ-INST-001: with the configuration a person has to know which clients do not take part.
#[test]
fn the_way_says_what_it_does_not_cover() {
    let world = World::new();
    let sentence = "a Git client older than 2.54 does not run them";
    assert!(!world.ok(&["init"]).contains(sentence));
    assert!(world.ok(&["init", "--hooks", "config"]).contains(sentence));
    assert!(world.run(&["doctor"]).out.contains(sentence));
}

// REQ-INST-004: the recorded data stays unless it was asked for, and then it says how much that was.
#[test]
fn the_data_is_deleted_only_when_asked() {
    let world = World::new();
    world.ok(&["init"]);
    world.put(&world.dir.at("run.jsonl"), EXAMPLE.as_bytes(), 0o600);
    world.ok(&["import", "../run.jsonl"]);
    world.ok(&["link", "HEAD", "my-agent:other"]);
    let register = world.register();
    let out = world.ok(&["uninstall"]);
    assert!(
        out.contains(&format!("The recorded data stays in {register}")),
        "{out}"
    );
    assert!(out.contains("'gitregister pause' stops that"), "{out}");
    // One that was imported, and one that is known by its link.
    assert_eq!(world.ok(&["sessions"]).lines().count(), 2);

    // Somebody is at work with it: nothing changes.
    world.ok(&["init"]);
    let queue = world.hold_queue();
    let before = world.files();
    let mut uninstall = world.command(&world.program(), &["uninstall", "--delete-data"]);
    let output = uninstall.output().unwrap();
    assert_eq!((output.status.code(), output.stdout.len()), (Some(2), 0));
    let said = String::from_utf8(output.stderr).unwrap();
    assert_eq!(said, [WAITS, REFUSED].concat());
    assert_eq!(world.files(), before);
    drop(queue);

    let out = world.ok(&["uninstall", "--delete-data"]);
    let last = format!("Deleted {register}: 1 session and 1 link went with it.\n");
    assert!(out.ends_with(&last), "{out}");
    assert!(!fs::exists(&register).unwrap());
    let out = world.ok(&["uninstall", "--delete-data"]);
    assert!(out.ends_with("There is no recorded data here.\n"), "{out}");
    assert!(!fs::exists(&register).unwrap(), "looking creates nothing");
}

// REQ-INST-004: a store that cannot be read is deleted all the same.
#[test]
fn a_damaged_register_can_be_deleted() {
    let world = World::new();
    world.ok(&["init"]);
    fs::remove_file(format!("{}/store.git/HEAD", world.register())).unwrap();
    let out = world.ok(&["uninstall", "--delete-data"]);
    assert!(out.contains("not counted"), "{out}");
    assert!(!fs::exists(world.register()).unwrap());
}

// REQ-INST-005: outside a repository nothing is touched, the files of the agents too.
#[test]
fn outside_a_repository_nothing_happens() {
    let world = World::new();
    let before = world.files();
    for args in [
        &["init"][..],
        &["uninstall", "--agents", "--delete-data"],
        &["pause"],
    ] {
        let ran = world.run(&[&["-C", ".."], args].concat());
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        assert!(
            ran.err.contains("is not in a Git repository"),
            "{}",
            ran.err
        );
        assert_eq!(world.files(), before);
    }
}

// REQ-INST-002: `init` says which program the hooks run.
#[test]
fn the_program_is_named() {
    let world = World::new();
    let out = world.ok(&["init"]);
    let line = format!(
        "The hooks run {}, or if it is gone the gitregister on PATH.",
        world.program()
    );
    assert!(out.lines().any(|other| other == line), "{out}");
    assert_eq!(lines(&out, "created").len(), 6);
}

// REQ-INST-004: the sentence about sessions that are still noted is only there when it is so.
#[test]
fn uninstall_says_what_still_happens() {
    let world = World::new();
    let still = "Sessions of these agents are still noted";
    world.ok(&["init"]);
    assert!(world.ok(&["uninstall"]).contains(still));
    assert!(!world.ok(&["uninstall", "--agents"]).contains(still));
    assert!(!world.ok(&["uninstall"]).contains(still));
}

// REQ-INST-004: a register in which nothing was ever stored, and one that cannot be deleted.
#[test]
fn deleting_says_what_there_was_and_why_it_failed() {
    let world = World::new();
    let register = world.register();
    fs::create_dir(&register).unwrap();
    let out = world.ok(&["uninstall", "--delete-data"]);
    let last = format!("Deleted {register}: nothing was recorded in it.\n");
    assert!(out.ends_with(&last), "{out}");

    world.ok(&["init"]);
    world.ok(&["link", "HEAD", "my-agent:run"]);
    let mode = |mode| fs::set_permissions(&register, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    if fs::write(format!("{register}/probe"), "").is_ok() {
        // The superuser can delete it.
        return mode(0o700);
    }
    let ran = world.run(&["uninstall", "--delete-data"]);
    mode(0o700);
    assert_eq!(ran.status, 2, "{}", ran.out);
    assert_eq!(ran.err.lines().count(), 1, "{}", ran.err);
    assert!(ran.err.contains("permission denied"), "{}", ran.err);
    assert!(!ran.out.contains("Deleted"), "{}", ran.out);
    assert_eq!(
        world.ok(&["sessions"]).lines().count(),
        1,
        "nothing is lost"
    );
}

// FORMATS section 8: what does not apply is absent, and there is no `null`.
#[test]
fn the_data_of_init_has_no_null() {
    let world = World::new();
    for args in [&["--no-agents"][..], &["--hooks", "config"], &["--dry-run"]] {
        let ran = world.run(&[&["init", "--json"], args].concat());
        assert!(!ran.out.contains("null"), "{}", ran.out);
        let has_agents = ran.json().get("agentHooks").is_some();
        assert_eq!(has_agents, args != ["--no-agents"]);
        assert_eq!(
            ran.json().get("program").and_then(Json::as_str),
            Some(&*world.program())
        );
    }
    // A program that the hooks could not name: they run the one on PATH.
    let renamed = world.dir.at("bin/git\nregister");
    fs::rename(world.program(), &renamed).unwrap();
    let ran = world.ran(world.command(&renamed, &["init", "--json"]));
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    assert!(ran.json().get("program").is_none(), "{}", ran.out);
}
