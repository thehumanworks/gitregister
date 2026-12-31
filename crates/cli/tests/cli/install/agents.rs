//! The files of the agents: what `init` adds, what it leaves alone, and what a handler does when the agent runs it.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Stdio;

use register_core::json::{Json, Limits, parse};

use super::{World, lines, read};

const EVENTS: [&str; 4] = ["SessionStart", "Stop", "SubagentStop", "SessionEnd"];

/// The files of the two agents, by the names of the agents.
pub fn files(world: &World) -> [(&'static str, String); 2] {
    [
        ("claude-code", world.dir.at("home/.claude/settings.json")),
        ("codex", world.dir.at("home/.codex/hooks.json")),
    ]
}

fn mode(path: &str) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

/// The commands of the handlers for an event, in their order.
pub fn commands(path: &str, event: &str) -> Vec<String> {
    let json = parse(read(path).as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
    let groups = json.get("hooks").and_then(|hooks| hooks.get(event));
    let groups = groups.and_then(Json::as_array).unwrap_or_default();
    let handlers = groups.iter().flat_map(|group| {
        let handlers = group.get("hooks").and_then(Json::as_array);
        handlers.unwrap_or_default().iter()
    });
    let command = |handler: &Json| {
        handler
            .get("command")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string()
    };
    handlers.map(command).collect()
}

fn is_ours(command: &str, world: &World, agent: &str) -> bool {
    command.contains(&world.program()) && command.contains(&format!("hook agent {agent} "))
}

/// Files that are changed, by what is special about them.
const CHANGED: [&str; 9] = [
    "{}",
    "{}\n",
    "{\n  \"model\": \"x\",\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"matcher\": \"\",\n        \"hooks\": [ { \"type\": \"command\", \"command\": \"theirs\" } ]\n      }\n    ],\n    \"PreToolUse\": []\n  },\n  \"env\": { \"A\": \"\\u00e9 \\/\" }\n}\n",
    "{\n    \"z\": 1.50,\n    \"hooks\": {\n        \"Stop\": [\n            {\n                \"hooks\": [{\"type\": \"command\", \"command\": \"theirs\"}]\n            }\n        ]\n    }\n}",
    "{\n\t\"permissions\": {\n\t\t\"allow\": [\"Bash(ls)\"]\n\t},\n\t\"hooks\": {\n\t\t\"Stop\": [\n\t\t\t{ \"hooks\": [ { \"type\": \"command\", \"command\": \"theirs\", \"timeout\": 5 } ] }\n\t\t]\n\t}\n}\n",
    "{\r\n  \"model\": \"x\",\r\n  \"hooks\": {\r\n    \"Stop\": [\r\n      {\r\n        \"hooks\": [ { \"type\": \"command\", \"command\": \"theirs\" } ]\r\n      }\r\n    ]\r\n  }\r\n}\r\n",
    "{\"hooks\":{\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"theirs\"}]}]}}",
    "{ \"hooks\": {} }",
    "{ \"hooks\": { \"SessionEnd\": [ ] } }",
];

// REQ-INST-002, REQ-INST-004: every byte that was there stays, in its order, and goes back to being all there is.
#[test]
fn a_file_keeps_every_byte_and_gets_them_all_back() {
    for file in CHANGED {
        let world = World::new();
        for (_, path) in files(&world) {
            world.put(&path, file.as_bytes(), 0o640);
        }
        let out = world.ok(&["init"]);
        let paths = files(&world).map(|(_, path)| path);
        assert_eq!(lines(&out, "added to"), paths, "{out}");
        for (agent, path) in files(&world) {
            let new = read(&path);
            // What was there is there, with one insertion or more.
            let mut left = new.chars();
            assert!(file.chars().all(|c| left.any(|other| other == c)), "{new}");
            for event in EVENTS {
                let all = commands(&path, event);
                let has_theirs = event == "Stop" && file.contains("theirs");
                assert_eq!(all.len(), if has_theirs { 2 } else { 1 }, "{new}");
                assert!(is_ours(all.last().unwrap(), &world, agent));
                assert!(!has_theirs || all[0] == "theirs");
            }
            assert_eq!(mode(&path), 0o640);
        }
        let after = world.files();
        let again = world.ok(&["init"]);
        assert_eq!(world.files(), after);
        assert_eq!(lines(&again, "in place")[4..], paths);

        // Without `--agents` they stay, and are named.
        let out = world.ok(&["uninstall"]);
        let left = lines(&out, "left");
        assert!(left.len() == 2 && left[0].starts_with(&paths[0]), "{out}");
        assert!(left[0].contains("--agents"), "{out}");
        assert!(left[1].starts_with(&paths[1]), "{out}");
        let out = world.ok(&["uninstall", "--agents"]);
        assert_eq!(lines(&out, "removed from"), paths);
        for path in &paths {
            assert_eq!(read(path), file);
            assert_eq!(mode(path), 0o640);
        }
        let out = world.ok(&["uninstall", "--agents"]);
        assert!(
            out.contains("No agent has hooks of gitregister.\n"),
            "{out}"
        );
    }
}

// REQ-INST-002: with no file there is a new one, which only its owner can read, and afterwards an empty one.
#[test]
fn a_file_that_is_not_there_is_created() {
    let world = World::new();
    let out = world.ok(&["init"]);
    assert_eq!(
        lines(&out, "created")[4..],
        files(&world).map(|(_, path)| path)
    );
    assert!(
        out.contains("Codex runs these hooks only after you have reviewed them"),
        "{out}"
    );
    for (agent, path) in files(&world) {
        assert_eq!(mode(&path), 0o600);
        for event in EVENTS {
            let [command] = &commands(&path, event)[..] else {
                panic!("{agent} {event}");
            };
            assert!(is_ours(command, &world, agent));
        }
    }
    assert!(
        !world.ok(&["init"]).contains("reviewed"),
        "nothing new to review"
    );
    world.ok(&["uninstall", "--agents"]);
    for (_, path) in files(&world) {
        assert_eq!(read(&path), "{}\n");
    }
}

// REQ-INST-004: what the user wrote into the file since then stays, also in our group.
#[test]
fn uninstall_leaves_the_handlers_of_the_user() {
    let world = World::new();
    world.ok(&["init"]);
    let [(_, path), _] = files(&world);
    let theirs = "{\"type\": \"command\", \"command\": \"theirs\"}";
    let text = read(&path).replacen(
        "{\n            \"type\"",
        &format!("{theirs}, {{\n            \"type\""),
        1,
    );
    let text = text.replacen("{\n", "{\n  \"model\": \"x\",\n", 1);
    world.put(&path, text.as_bytes(), 0o600);
    assert_eq!(commands(&path, "SessionStart").len(), 2, "{text}");
    world.ok(&["uninstall", "--agents"]);
    let left = read(&path);
    assert!(
        left.contains("\"model\": \"x\"") && !left.contains("gitregister"),
        "{left}"
    );
    assert_eq!(commands(&path, "SessionStart"), ["theirs"]);
    assert_eq!(commands(&path, "Stop"), [""; 0]);
}

// REQ-INST-002: a file that is not what it should be is left alone, the person is told what to add, and the rest is done.
#[test]
fn a_file_that_cannot_be_changed_is_left_alone() {
    let link = "a link";
    let cases: [(&str, &str, u32); 8] = [
        ("not JSON", "PLANTED{", 0o600),
        ("comments", "{ // PLANTED\n}", 0o600),
        ("empty", "", 0o600),
        ("a mark", "\u{feff}{}", 0o600),
        (
            "the value of `hooks` is not a JSON object",
            "{\"hooks\": []}",
            0o600,
        ),
        (
            "the same key twice",
            "{\"PLANTED\": 1, \"PLANTED\": 2}",
            0o600,
        ),
        ("it is read-only", "{}", 0o400),
        ("it is a symbolic link", link, 0o600),
    ];
    for (why, file, mode) in cases {
        for at in [0, 1] {
            let world = World::new();
            let (agent, path) = files(&world)[at].clone();
            if file == link {
                world.put(&world.dir.at("dotfiles"), b"{}", mode);
                symlink(world.dir.at("dotfiles"), &path).unwrap();
            } else {
                world.put(&path, file.as_bytes(), mode);
            }
            let before = everything_but_hooks(&world);
            let ran = world.run(&["init"]);
            assert_eq!(
                (ran.status, ran.err.as_str()),
                (1, ""),
                "{why}: {}",
                ran.out
            );
            let [line] = lines(&ran.out, "not possible")[..] else {
                panic!("{}", ran.out);
            };
            assert!(line.starts_with(&format!("{path}: ")), "{line}");
            assert!(!why.starts_with("it is") || line.contains(why), "{line}");
            assert!(!ran.out.contains("PLANTED"), "{}", ran.out);
            // The line to copy is JSON, and its command is ours.
            let group = ran
                .out
                .lines()
                .find_map(|line| line.trim_start().strip_prefix("{\"hooks\""));
            let group = format!("{{\"hooks\"{}", group.unwrap());
            let group = parse(group.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
            let handler = &group.get("hooks").unwrap().as_array().unwrap()[0];
            assert!(is_ours(
                handler.get("command").unwrap().as_str().unwrap(),
                &world,
                agent
            ));
            // The four hooks of Git and the other agent.
            assert_eq!(lines(&ran.out, "created").len(), 5, "{}", ran.out);
            let mut after = everything_but_hooks(&world);
            after.retain(|name, _| *name != std::path::Path::new(&files(&world)[1 - at].1));
            assert_eq!(after, before, "{why}");
            assert_eq!(
                fs::symlink_metadata(&path).unwrap().is_symlink(),
                file == link
            );
            // There is nothing of ours in it, so there is nothing to say about it.
            let ran = world.run(&["uninstall", "--agents"]);
            assert_eq!(ran.status, 0, "{}", ran.out);
        }
    }
}

fn everything_but_hooks(world: &World) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut files = world.files();
    files.retain(|path, _| !path.starts_with(world.dir.at("code/.git/hooks")));
    files
}

// REQ-INST-004: our handlers in a file that can no longer be changed are named, and not passed over.
#[test]
fn uninstall_says_when_it_cannot() {
    let world = World::new();
    world.ok(&["init"]);
    let [(_, claude), (_, codex)] = files(&world);
    let broken = read(&claude) + "}";
    world.put(&claude, broken.as_bytes(), 0o600);
    fs::set_permissions(&codex, fs::Permissions::from_mode(0o400)).unwrap();
    let ran = world.run(&["uninstall", "--agents"]);
    assert_eq!((ran.status, ran.err.as_str()), (1, ""));
    let failed = lines(&ran.out, "not possible");
    assert!(
        failed.len() == 2 && failed[0].starts_with(&claude),
        "{}",
        ran.out
    );
    assert!(failed[1].starts_with(&format!("{codex}: it is read-only")));
    assert_eq!(read(&claude), broken);
}

// REQ-INST-002: an agent is found by its directory; a name takes the place of that, and creates it.
#[test]
fn an_agent_that_is_not_there_gets_nothing_unless_it_is_named() {
    let world = World::new();
    fs::remove_dir(world.dir.at("home/.codex")).unwrap();
    let out = world.ok(&["init"]);
    let left = lines(&out, "left");
    assert!(
        left.len() == 3
            && left[0].contains("init --agent codex")
            && left[1].contains("init --agent antigravity")
            && left[2].contains("init --agent pi"),
        "{out}"
    );
    assert!(!fs::exists(world.dir.at("home/.codex")).unwrap());
    assert!(!out.contains("reviewed"), "{out}");

    let [(_, claude), (_, codex)] = files(&world);
    fs::remove_file(&claude).unwrap();
    for _ in 0..2 {
        let out = world.ok(&["init", "--agent", "codex", "--agent", "codex"]);
        assert!(!out.contains(&claude) && out.contains(&codex), "{out}");
    }
    assert_eq!(mode(&world.dir.at("home/.codex")), 0o700);
    assert_eq!(commands(&codex, "Stop").len(), 1);
    assert!(!fs::exists(&claude).unwrap());

    fs::remove_dir_all(world.dir.at("home/.codex")).unwrap();
    world.ok(&["init", "--no-agents"]);
    assert!(!fs::exists(&claude).unwrap());
    world.ok(&["init", "--agent", "claude-code", "--agent", "codex"]);
    assert!(fs::exists(&claude).unwrap() && fs::exists(&codex).unwrap());
}

// REQ-INST-002: the variables of the agents name other directories, and without any there is nothing to do.
#[test]
fn the_variables_of_the_agents_lead_to_their_files() {
    let mut world = World::new();
    let set = |world: &mut World, name: &str, value: &str| {
        world.env.retain(|(other, _)| other != name);
        world.env.push((name.to_string(), value.to_string()));
    };
    let (claude, codex) = (world.dir.at("c l"), world.dir.at("cx"));
    fs::create_dir(&claude).unwrap();
    fs::create_dir(&codex).unwrap();
    set(&mut world, "CLAUDE_CONFIG_DIR", &claude);
    set(&mut world, "CODEX_HOME", &codex);
    let out = world.ok(&["init"]);
    let expected = [
        format!("{claude}/settings.json"),
        format!("{codex}/hooks.json"),
    ];
    assert_eq!(lines(&out, "created")[4..], expected);
    assert!(
        fs::read_dir(world.dir.at("home/.claude"))
            .unwrap()
            .next()
            .is_none()
    );

    set(&mut world, "CLAUDE_CONFIG_DIR", "relative");
    set(&mut world, "CODEX_HOME", "");
    set(&mut world, "HOME", "");
    let out = world.ok(&["init"]);
    let left = lines(&out, "left");
    assert_eq!(left.len(), 4, "{out}");
    assert!(left[0].starts_with("claude-code: ") && left[1].starts_with("codex: "));
    assert!(left[2].starts_with("antigravity: "));
    assert!(left[3].starts_with("pi: "));
    // The name of an agent does not stand in for a path.
    let ran = world.run(&["init", "--json"]);
    let json = ran.json();
    let agents = json.get("agentHooks").unwrap().as_array().unwrap();
    for (agent, name) in agents
        .iter()
        .zip(["claude-code", "codex", "antigravity", "pi"])
    {
        let member = |key| agent.get(key).and_then(Json::as_str);
        assert_eq!(
            (member("agent"), member("result")),
            (Some(name), Some("left"))
        );
        assert!(agent.get("path").is_none() && member("reason").is_some());
    }
    assert_eq!(agents.len(), 4);
    let ran = world.run(&["init", "--agent", "codex"]);
    assert_eq!(ran.status, 1);
    assert!(
        lines(&ran.out, "not possible")[0].contains("set CODEX_HOME to an absolute path"),
        "{}",
        ran.out
    );
}

// REQ-INST-002, REQ-CAPTURE-008: a handler as the agent runs it, in a repository with a register and elsewhere.
#[test]
fn a_session_hook_leaves_an_event_where_there_is_a_register() {
    let world = World::new();
    world.ok(&["init"]);
    let _queue = world.hold_queue();
    let [(_, claude), (_, codex)] = files(&world);
    let elsewhere = world.dir.at("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    for (path, input) in [
        (claude, "claude-code-stop.json"),
        (codex, "codex-stop.json"),
    ] {
        let command = commands(&path, "Stop").remove(0);
        for (cwd, events) in [
            (world.code(), &["session"][..]),
            (elsewhere.clone(), &[]),
            (world.dir.at("bare"), &[]),
        ] {
            let mut handler = world.command("/bin/sh", &["-c", &command]);
            let handler = handler.current_dir(&cwd).stdin(Stdio::piped());
            let handler = handler.stdout(Stdio::piped()).stderr(Stdio::piped());
            let mut child = handler.spawn().unwrap();
            let input = crate::hook::input(input, &cwd);
            child.stdin.take().unwrap().write_all(&input).unwrap();
            let output = child.wait_with_output().unwrap();
            assert!(output.status.success());
            assert!(
                output.stdout.is_empty() && output.stderr.is_empty(),
                "{output:?}"
            );
            assert_eq!(world.take().kinds, events, "{cwd}");
        }
    }
    assert!(!fs::exists(world.dir.at("bare/register")).unwrap());
}

// REQ-INST-002: a file of some megabytes is changed like any other, and one beyond all measure is left alone.
#[test]
fn a_large_file_is_changed_too() {
    let world = World::new();
    let [(_, path), _] = files(&world);
    for (size, status) in [(3 << 20, 0), (9 << 20, 1)] {
        let text = format!("{{\"note\": \"{}\"}}\n", "x".repeat(size));
        world.put(&path, text.as_bytes(), 0o600);
        assert_eq!(world.run(&["init"]).status, status);
        world.ok(&["uninstall", "--agents"]);
        assert!(read(&path) == text, "{size}");
    }
}

/// Lets the variable of an agent name a directory and gives the path of the file in it.
fn lead(world: &mut World, agent: &str, directory: &str) -> String {
    let (variable, file) = match agent {
        "claude-code" => ("CLAUDE_CONFIG_DIR", "settings.json"),
        _ => ("CODEX_HOME", "hooks.json"),
    };
    world.env.retain(|(name, _)| name != variable);
    let value = directory.to_string();
    world.env.push((variable.to_string(), value));
    format!("{directory}/{file}")
}

// REQ-INST-002, REQ-STORE-004: a settings file in a worktree of the repository would be a change of the working tree.
// `init` and `uninstall` say what to do by hand and leave it, whichever of the worktrees it is in and by whatever name.
#[test]
fn no_settings_file_inside_a_worktree_is_changed() {
    for agent in ["claude-code", "codex"] {
        let mut world = World::new();
        let tree = world.dir.at("tree");
        world.git(&["worktree", "add", "-q", &tree]);
        symlink(world.code(), world.dir.at("alias")).unwrap();
        fs::create_dir(world.dir.at("code/deep")).unwrap();
        symlink(world.dir.at("code/deep"), world.dir.at("deep")).unwrap();
        let places = [
            world.dir.at("code/.agent"),
            format!("{tree}/.agent"),
            world.dir.at("alias/.agent"),
            world.dir.at("deep"),
            world.code(),
        ];
        for directory in &places {
            // With no file there, and with one.
            for text in [None, Some("{}\n")] {
                fs::create_dir_all(directory).unwrap();
                let path = lead(&mut world, agent, directory);
                if let Some(text) = text {
                    world.put(&path, text.as_bytes(), 0o600);
                }
                let before = everything_but_hooks(&world);
                // It is found, and it is named.
                for args in [&["init"][..], &["init", "--agent", agent]] {
                    let ran = world.run(args);
                    assert_eq!((ran.status, ran.err.as_str()), (1, ""), "{}", ran.out);
                    let failed = lines(&ran.out, "not possible");
                    let start = format!("{path}: it is inside a worktree of this repository");
                    assert!(
                        failed.len() == 1 && failed[0].starts_with(&start),
                        "{}",
                        ran.out
                    );
                    assert!(ran.out.contains("    {\"hooks\":[{"), "{}", ran.out);
                    let mut after = everything_but_hooks(&world);
                    let other = world.dir.at("home");
                    after.retain(|name, _| !name.starts_with(&other));
                    let mut before = before.clone();
                    before.retain(|name, _| !name.starts_with(&other));
                    assert_eq!(after, before);
                }
                world.ok(&["uninstall", "--agents"]);
                let _ = fs::remove_file(&path);
            }
        }
    }
}

// REQ-INST-002, REQ-INST-004, REQ-STORE-004: handlers that somebody put there by hand count as installed, and `uninstall`
// says which file they are in and does not take them out.
#[test]
fn handlers_inside_a_worktree_are_removed_by_hand() {
    for agent in ["claude-code", "codex"] {
        let mut world = World::new();
        let (inside, elsewhere) = (world.dir.at("code/.agent"), world.dir.at("outside"));
        let outside = lead(&mut world, agent, &elsewhere);
        world.ok(&["init", "--agent", agent]);
        let path = lead(&mut world, agent, &inside);
        world.put(&path, read(&outside).as_bytes(), 0o600);
        let before = read(&path);
        let out = world.ok(&["init", "--agent", agent]);
        assert!(lines(&out, "in place").contains(&path.as_str()), "{out}");

        let out = world.ok(&["uninstall"]);
        let left = lines(&out, "left");
        assert!(left.len() == 1 && left[0].starts_with(&path), "{out}");
        assert!(!left[0].contains("--agents removes them"), "{out}");
        let ran = world.run(&["uninstall", "--agents"]);
        assert_eq!((ran.status, ran.err.as_str()), (1, ""), "{}", ran.out);
        let failed = lines(&ran.out, "not possible");
        let start = format!("{path}: it is inside a worktree of this repository");
        assert!(
            failed.len() == 1 && failed[0].starts_with(&start),
            "{}",
            ran.out
        );
        assert!(failed[0].contains("by hand"), "{}", ran.out);
        assert_eq!(read(&path), before);
    }
}

// REQ-INST-002: a directory beside a worktree whose name begins like it is outside.
#[test]
fn a_directory_beside_a_worktree_is_outside() {
    let mut world = World::new();
    let directory = world.dir.at("code-agent");
    fs::create_dir(&directory).unwrap();
    let path = lead(&mut world, "codex", &directory);
    let out = world.ok(&["init"]);
    assert!(lines(&out, "created").contains(&path.as_str()), "{out}");
    let out = world.ok(&["uninstall", "--agents"]);
    assert!(
        lines(&out, "removed from").contains(&path.as_str()),
        "{out}"
    );
}

// REQ-INST-002, REQ-STORE-004: from a linked worktree the main one is a worktree too, wherever the configuration says that
// it is, and so is a linked one of a bare repository, in which a named agent gets its hooks.
#[test]
fn every_worktree_counts_from_wherever_the_command_runs() {
    let mut world = World::new();
    let (tree, bare, far) = (
        world.dir.at("tree"),
        world.dir.at("bare"),
        world.dir.at("far"),
    );
    world.git(&["worktree", "add", "-q", &tree]);
    world.git(&["push", "-q", "origin", "main"]);
    let of_bare = world.dir.at("tree-of-bare");
    world.git(&["-C", &bare, "worktree", "add", "-q", &of_bare, "main"]);
    fs::create_dir(&far).unwrap();
    let main = world.code();
    let cases = [
        (&tree, &main, None, true),
        (&bare, &of_bare, None, true),
        (&bare, &bare, None, false),
        (&main, &of_bare, None, false),
        // The files of the main worktree are elsewhere now.
        (&tree, &far, Some(&far), true),
        (&tree, &main, Some(&far), false),
    ];
    for (from, inside, worktree, is_inside) in cases {
        if let Some(worktree) = worktree {
            world.git(&["config", "core.worktree", worktree]);
        }
        let directory = format!("{inside}/.agent");
        fs::create_dir_all(&directory).unwrap();
        let path = lead(&mut world, "codex", &directory);
        let ran = world.run(&["-C", from, "init", "--agent", "codex"]);
        let failed = lines(&ran.out, "not possible");
        let is_refused = failed.iter().any(|line| line.contains("inside a worktree"));
        assert_eq!(
            is_refused, is_inside,
            "{from} {inside}: {}{}",
            ran.out, ran.err
        );
        assert_eq!(fs::exists(&path).unwrap(), !is_inside, "{from} {inside}");
        fs::remove_dir_all(&directory).unwrap();
    }
}

// REQ-INST-002: a directory that is not there and would be inside a worktree is not one that `--agent` could create.
#[test]
fn no_option_is_named_that_would_not_help() {
    let mut world = World::new();
    let (inside, outside) = (world.dir.at("code/agent"), world.dir.at("agent"));
    for (directory, helps) in [(inside, false), (outside, true)] {
        lead(&mut world, "codex", &directory);
        let out = world.ok(&["init"]);
        assert!(out.contains(&format!("{directory} is not there")), "{out}");
        assert_eq!(out.contains("--agent codex' creates it"), helps, "{out}");
        assert!(!fs::exists(&directory).unwrap());
    }
}
