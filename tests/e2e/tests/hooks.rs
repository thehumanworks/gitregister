//! ARCHITECTURE §9.1, "Hooks": the hooks that `init` installs stand beside everything that was there, do nothing but
//! note what happened, never fail anybody's command, and go away without a trace (ARCHITECTURE §5.9).
//!
//! What must stay the same is measured against a second repository, where the same Git commands run with the same dates
//! and the same hooks of the project, and without gitregister.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use e2e::{
    Agent, Format, Json, Program, Repo, Sandbox, Started, copy_program, eventually, hook_commands,
    kill_group, next_second, put_program, text,
};

/// The hooks that `init` installs (REQ-INST-001).
const HOOKS: [&str; 4] = [
    "prepare-commit-msg",
    "post-commit",
    "post-rewrite",
    "pre-push",
];

/// A way to install the hooks, with where the project keeps its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// Nobody has a hook of the four names; what the project adds, it adds to the files of `init`.
    OwnFiles,
    /// The project's scripts are in the hooks directory, and `init` uses the configuration.
    Configuration,
    /// The same, and `init` adds lines to the scripts.
    Lines,
    /// The project's scripts are in a directory that `core.hooksPath` names, and `init` uses the configuration.
    PathConfiguration,
    /// The same, and `init` was told to add lines there.
    PathLines,
}

const WAYS: [Way; 5] = [
    Way::OwnFiles,
    Way::Configuration,
    Way::Lines,
    Way::PathConfiguration,
    Way::PathLines,
];

impl Way {
    fn init(self) -> &'static [&'static str] {
        match self {
            Way::OwnFiles | Way::Configuration | Way::PathConfiguration => &["init", "--json"],
            Way::Lines => &["init", "--hooks", "files", "--json"],
            Way::PathLines => &["init", "--hooks", "files", "--shared-hooks", "--json"],
        }
    }

    /// The word of FORMATS §8.
    fn name(self) -> &'static str {
        match self {
            Way::OwnFiles => "files",
            Way::Configuration | Way::PathConfiguration => "config",
            Way::Lines | Way::PathLines => "lines",
        }
    }

    fn has_hooks_path(self) -> bool {
        matches!(self, Way::PathConfiguration | Way::PathLines)
    }
}

/// A repository with a remote beside it, and nothing in what Git prints that depends on where it is.
struct Place {
    root: PathBuf,
    repo: Repo,
    remote: Repo,
}

impl Place {
    fn new(sandbox: &Sandbox, name: &str) -> Place {
        let repo = sandbox.repo(&format!("{name}/code"));
        let remote = sandbox.bare(&format!("{name}/remote.git"), Format::Sha1);
        repo.git(&["remote", "add", "origin", "../remote.git"]);
        Place {
            root: sandbox.path(name),
            repo,
            remote,
        }
    }

    /// Where the project keeps its hooks.
    fn hooks_dir(&self, way: Way) -> PathBuf {
        if way.has_hooks_path() {
            self.root.join("the project's hooks")
        } else {
            self.repo.common_dir().join("hooks")
        }
    }

    /// What a hook of the project does: it writes down its arguments and its standard input, says a word, changes the
    /// message when it may, and refuses when it is told to.
    fn script(&self, hook: &str) -> String {
        let root = text(&self.root);
        let change = if hook == "prepare-commit-msg" {
            "printf '\\nChecked-by: a hook\\n' >>\"$1\"\n"
        } else {
            ""
        };
        format!(
            r#"{{
  echo "== $(basename "$0") $#"
  for word in "$@"; do printf '<%s>\n' "$word"; done
  echo "-- input"
  cat
  echo "-- end"
}} >>'{root}/hooks.log'
echo "{hook} speaks"
{change}if [ -e '{root}/refuse-{hook}' ]; then exit 3; fi
"#
        )
    }

    /// Puts the project's hooks where the way has them.
    fn add_scripts(&self, way: Way) {
        let dir = self.hooks_dir(way);
        std::fs::create_dir_all(&dir).unwrap();
        if way.has_hooks_path() {
            self.repo.git(&["config", "core.hooksPath", text(&dir)]);
        }
        for hook in HOOKS {
            put_program(&dir.join(hook), format!("#!/bin/sh\n{}", self.script(hook)));
        }
        // A hook that gitregister has nothing to do with.
        put_program(
            &dir.join("commit-msg"),
            format!("#!/bin/sh\n{}", self.script("commit-msg")),
        );
    }

    /// Runs `init` in the way that is asked for, and checks that this is the way it took.
    fn init(&self, way: Way) {
        let done = self.repo.register(way.init()).ok().json();
        assert_eq!(done.at("gitHooks.way").text(), way.name(), "{done:?}");
    }

    /// Commits, amends, rebases and pushes, also with a hook that refuses, and returns everything that a person or
    /// the project's hooks can see of it. `has_scripts` says whether there are hooks that can refuse.
    fn work(&self, has_scripts: bool) -> String {
        let mut seen = String::new();
        let mut at = 1_766_500_000;
        let mut git = |args: &[&str]| {
            at += 60;
            let run = self.repo.env.git_at(&self.repo.dir, at, args, b"");
            seen.push_str(&format!(
                "$ git {args:?}\n{:?}\n{}{}",
                run.status,
                run.out(),
                run.err()
            ));
            run
        };
        let refusing = |hook: &str, is_on: bool| {
            let file = self.root.join(format!("refuse-{hook}"));
            if is_on {
                std::fs::write(file, "").unwrap();
            } else {
                std::fs::remove_file(file).unwrap();
            }
        };
        let repo = &self.repo;

        repo.write("one.txt", "one\n");
        git(&["add", "-A"]).ok();
        git(&["commit", "-m", "One"]).ok();
        repo.write("a file.txt", "two\n");
        git(&["add", "-A"]).ok();
        git(&["commit", "-m", "Zwei Größen", "-m", "Mit \"Text\"."]).ok();
        git(&["commit", "--amend", "-m", "Two"]).ok();
        // Two commits on a branch that is then moved.
        git(&["checkout", "-b", "topic", "HEAD~1"]).ok();
        for name in ["three.txt", "four.txt"] {
            repo.write(name, "text\n");
            git(&["add", "-A"]).ok();
            git(&["commit", "-m", name]).ok();
        }
        git(&["rebase", "main"]).ok();
        git(&["checkout", "main"]).ok();
        git(&["merge", "--no-ff", "-m", "Merge the topic", "topic"]).ok();
        git(&["push", "origin", "main", "topic"]).ok();
        if has_scripts {
            let before = repo.head();
            repo.write("five.txt", "five\n");
            git(&["add", "-A"]).ok();
            refusing("prepare-commit-msg", true);
            let run = git(&["commit", "-m", "Refused"]);
            assert_ne!(run.status, Some(0), "{}", run.describe());
            assert_eq!(repo.head(), before, "a commit that a hook refused was made");
            refusing("prepare-commit-msg", false);
            // Git does not look at the status of `post-commit`.
            refusing("post-commit", true);
            git(&["commit", "-m", "Five"]).ok();
            refusing("post-commit", false);
            assert_ne!(repo.head(), before);
            refusing("pre-push", true);
            let run = git(&["push", "origin", "main"]);
            assert_ne!(run.status, Some(0), "{}", run.describe());
            assert_eq!(
                self.remote.git(&["rev-parse", "main"]),
                before,
                "a push that a hook refused went out"
            );
            refusing("pre-push", false);
            git(&["push", "origin", "main"]).ok();
            assert_eq!(self.remote.git(&["rev-parse", "main"]), repo.head());
        }
        let log = std::fs::read_to_string(self.root.join("hooks.log")).unwrap_or_default();
        if has_scripts {
            for hook in HOOKS {
                assert!(log.contains(&format!("== {hook} ")), "{hook} never ran");
            }
        }
        format!(
            "{seen}\nhooks:\n{log}\nrefs:\n{}\nremote:\n{}",
            repo.refs(),
            self.remote.refs()
        )
        .replace(text(&self.root), "ROOT")
    }

    /// The hooks of the repository, those of `core.hooksPath`, and the configuration: names, modes and bytes.
    fn installed(&self, way: Way) -> Bytes {
        let mut all = bytes_below(&self.repo.common_dir().join("hooks"));
        all.extend(bytes_below(&self.hooks_dir(way)));
        all.extend(bytes_below(&self.repo.common_dir().join("config")));
        all
    }
}

/// Files by path, with their modes and bytes. A link is its target.
type Bytes = BTreeMap<PathBuf, (u32, String)>;

fn bytes_below(path: &Path) -> Bytes {
    let mut all = Bytes::new();
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return all;
    };
    if meta.is_symlink() {
        let target = format!("link to {:?}", std::fs::read_link(path).unwrap());
        all.insert(path.to_path_buf(), (0, target));
    } else if meta.is_dir() {
        for entry in std::fs::read_dir(path).unwrap() {
            all.extend(bytes_below(&entry.unwrap().path()));
        }
    } else {
        let bytes = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
        let mode = meta.permissions().mode() & 0o777;
        all.insert(path.to_path_buf(), (mode, bytes));
    }
    all
}

#[track_caller]
fn assert_same_bytes(is: &Bytes, was: &Bytes, when: &str) {
    for path in was.keys().chain(is.keys()) {
        assert_eq!(is.get(path), was.get(path), "{} {when}", path.display());
    }
}

/// Checks that gitregister's own part of the hooks works: an agent commits, and the commit is linked.
#[track_caller]
fn assert_an_agents_commit_is_linked(sandbox: &Sandbox, repo: &Repo, n: u32) {
    let mut agent = Agent::claude(sandbox, &repo.dir, n);
    agent.event("SessionStart");
    agent.prompt("Generate a file");
    repo.write(&format!("generated {n}.txt"), "text\n");
    repo.git(&["add", "-A"]);
    let commit = agent.commit(repo, "Generated");
    agent.end();
    let link = format!("{} agent env:claude-code tool-commit", agent.key());
    eventually(
        "the commit of the agent is linked",
        || (repo.links(&commit) == [link.clone()]).then_some(()),
        || repo.state_of_the_register(),
    );
}

// ---- hooks that were there ----

/// Scenarios 13, 14 and the first half of 16, for one way.
fn hooks_of_the_project_run_as_before(way: Way) {
    let sandbox = Sandbox::with_agents();
    let (with, without) = (
        Place::new(&sandbox, "with"),
        Place::new(&sandbox, "without"),
    );
    without.add_scripts(way);
    if way != Way::OwnFiles {
        with.add_scripts(way);
    }
    let before = with.installed(way);
    with.init(way);
    let after = with.installed(way);
    let config = with.repo.common_dir().join("config");
    if way.name() == "config" {
        // Nobody's file is touched but the configuration of the repository.
        for (path, was) in before.iter().filter(|(path, _)| **path != config) {
            assert_eq!(after.get(path), Some(was), "{} changed", path.display());
        }
        assert_eq!(after.len(), before.len(), "a hook file is new");
    } else {
        assert_eq!(after.get(&config), before.get(&config));
    }
    if way == Way::OwnFiles {
        // The project adds its hooks later, to the files that `init` wrote.
        let dir = with.hooks_dir(way);
        for hook in HOOKS {
            let own = std::fs::read_to_string(dir.join(hook)).unwrap();
            put_program(&dir.join(hook), format!("{own}{}", with.script(hook)));
        }
        put_program(
            &dir.join("commit-msg"),
            format!("#!/bin/sh\n{}", with.script("commit-msg")),
        );
    }
    let (seen, expected) = (with.work(true), without.work(true));
    assert!(
        seen == expected,
        "with gitregister:\n{seen}\n\nwithout:\n{expected}"
    );
    assert_an_agents_commit_is_linked(&sandbox, &with.repo, 1);

    let uninstalled = with.repo.register(&["uninstall"]);
    uninstalled.ok();
    if way == Way::PathLines {
        // DECISIONS D44: other repositories may rely on the lines, so they stay until somebody says otherwise.
        let dir = with.hooks_dir(way);
        let is_in_dir = |path: &PathBuf| path.starts_with(&dir);
        let after = after.into_iter().filter(|(path, _)| is_in_dir(path));
        assert_same_bytes(
            &bytes_below(&dir),
            &after.collect(),
            "after plain uninstall",
        );
        let out = uninstalled.out();
        assert!(out.contains(text(&dir)), "{out}");
        with.repo.register(&["uninstall", "--shared-hooks"]).ok();
    }
    if way == Way::OwnFiles {
        // What the project added stays, after the first line that every script needs.
        for hook in HOOKS {
            let left = std::fs::read_to_string(with.hooks_dir(way).join(hook)).unwrap();
            assert_eq!(left, format!("#!/bin/sh\n{}", with.script(hook)), "{hook}");
        }
    } else {
        assert_same_bytes(&with.installed(way), &before, "after uninstall");
    }
}

// Scenario 13. REQ-INST-001, REQ-INST-004: what a project adds to the hooks after `init` would not run, or be deleted.
#[test]
fn hooks_added_to_the_files_of_init_run_as_before() {
    hooks_of_the_project_run_as_before(Way::OwnFiles);
}

// Scenario 13. REQ-INST-001, REQ-INST-004: a project's hooks would lose their arguments or input, or their say, or be
// changed although Git runs hooks from the configuration.
#[test]
fn hooks_beside_the_configuration_run_as_before() {
    hooks_of_the_project_run_as_before(Way::Configuration);
}

// Scenario 13. REQ-INST-001, REQ-INST-004: the same for a script that gets lines of gitregister.
#[test]
fn hooks_with_added_lines_run_as_before() {
    hooks_of_the_project_run_as_before(Way::Lines);
}

// Scenario 14. REQ-INST-001, REQ-INST-004: a hook manager's directory, beside hooks in the configuration.
#[test]
fn a_hooks_path_beside_the_configuration_runs_as_before() {
    hooks_of_the_project_run_as_before(Way::PathConfiguration);
}

// Scenario 14. REQ-INST-001, REQ-INST-004: a hook manager's directory that `init` was told to change.
#[test]
fn a_hooks_path_with_added_lines_runs_as_before() {
    hooks_of_the_project_run_as_before(Way::PathLines);
}

// Scenario 14. REQ-INST-001: `init` would change files that belong to other repositories or to the project, without being
// told to.
#[test]
fn a_foreign_hooks_directory_is_left_alone() {
    let sandbox = Sandbox::with_agents();
    let place = Place::new(&sandbox, "with");
    place.add_scripts(Way::PathLines);
    let before = place.installed(Way::PathLines);
    let run = place.repo.register(&["init", "--hooks", "files"]);
    assert_ne!(run.status, Some(0), "{}", run.describe());
    run.assert_no_panic().says("--shared-hooks");
    assert_same_bytes(
        &place.installed(Way::PathLines),
        &before,
        "after a refused init",
    );
}

// Scenario 13. REQ-INST-001: a hook that is no shell script would be broken by lines of shell. It is left alone, the
// person gets the line to add, the other hooks are installed and the status is 1 (ARCHITECTURE §5.9, way 3).
#[test]
fn a_hook_that_is_no_shell_script_is_not_changed() {
    let sandbox = Sandbox::with_agents();
    let place = Place::new(&sandbox, "with");
    let dir = place.hooks_dir(Way::Lines);
    std::fs::create_dir_all(&dir).unwrap();
    put_program(
        &dir.join("post-commit"),
        "#!/usr/bin/env python3\nprint('hi')\n",
    );
    put_program(&dir.join("real pre-push"), "#!/bin/sh\nexit 0\n");
    std::os::unix::fs::symlink("real pre-push", dir.join("pre-push")).unwrap();
    std::fs::write(dir.join("post-rewrite"), "#!/bin/sh\nexit 0\n").unwrap();
    let before = place.installed(Way::Lines);
    let run = place.repo.register(&["init", "--hooks", "files", "--json"]);
    let done = run.status(1).json();
    let after = place.installed(Way::Lines);
    for (path, was) in &before {
        assert_eq!(after.get(path), Some(was), "{} changed", path.display());
    }
    assert!(after.contains_key(&dir.join("prepare-commit-msg")));
    for hook in ["post-commit", "pre-push", "post-rewrite"] {
        let steps = done.at("gitHooks.hooks").items().iter();
        let step = steps
            .filter(|step| step.at("hook").text() == hook)
            .find(|step| step.at("result").text() == "notPossible")
            .unwrap_or_else(|| panic!("{hook} is not refused: {done:?}"));
        assert!(!step.at("reason").text().is_empty());
        assert!(
            step.at("byHand").text().contains(&format!("hook {hook}")),
            "{step:?}"
        );
    }
    place
        .repo
        .register(&["init", "--hooks", "files"])
        .status(1)
        .says("hook post-commit");
}

// Scenario 16. REQ-INST-001: running `init` again, or another way, would leave two sets of hooks, and each commit would be
// noted twice.
#[test]
fn init_again_changes_nothing_and_moves_between_the_ways() {
    let sandbox = Sandbox::with_agents();
    let place = Place::new(&sandbox, "with");
    let before = place.installed(Way::OwnFiles);
    let home = sandbox.path("home");
    place.init(Way::OwnFiles);
    let own = (place.installed(Way::OwnFiles), bytes_below(&home));
    place.init(Way::OwnFiles);
    assert_same_bytes(
        &place.installed(Way::OwnFiles),
        &own.0,
        "after a second init",
    );
    assert_same_bytes(&bytes_below(&home), &own.1, "after a second init");

    let config = place.repo.common_dir().join("config");
    let moved = place
        .repo
        .register(&["init", "--hooks", "config", "--json"])
        .ok()
        .json();
    assert_eq!(moved.at("gitHooks.way").text(), "config");
    let configured = place.installed(Way::OwnFiles);
    for hook in HOOKS {
        assert!(!configured.contains_key(&place.hooks_dir(Way::OwnFiles).join(hook)));
        let command = format!("hook.gitregister-{hook}.command");
        assert!(!place.repo.git(&["config", "--local", &command]).is_empty());
    }
    place.repo.register(&["init", "--hooks", "files"]).ok();
    assert_same_bytes(
        &place.installed(Way::OwnFiles),
        &own.0,
        "after moving back to files",
    );
    assert_eq!(place.installed(Way::OwnFiles)[&config], before[&config]);
    place.repo.register(&["uninstall"]).ok();
    assert_same_bytes(&place.installed(Way::OwnFiles), &before, "after uninstall");
}

// REQ-INST-002: a person who asks what `init` would do would find it done.
#[test]
fn a_dry_run_shows_every_change_and_makes_none() {
    for way in WAYS {
        let sandbox = Sandbox::with_agents();
        let place = Place::new(&sandbox, "with");
        if way != Way::OwnFiles {
            place.add_scripts(way);
        }
        let picture = place.repo.picture();
        let home = bytes_below(&sandbox.path("home"));
        let mut args = way.init().to_vec();
        args.push("--dry-run");
        let plan = place.repo.register(&args).ok().json();
        picture.assert_same(&place.repo.picture());
        assert!(!place.repo.register_dir().exists(), "a register was made");
        assert_same_bytes(
            &bytes_below(&sandbox.path("home")),
            &home,
            "after a dry run",
        );
        // The same document as the one of `init` itself, but for `dryRun`.
        let done = place.repo.register(way.init()).ok().json();
        for key in ["store", "program", "gitHooks", "agentHooks"] {
            assert_eq!(plan.at(key), done.at(key), "{way:?} {key}");
        }
        assert_eq!(
            (plan.at("dryRun"), done.at("dryRun")),
            (&Json::Bool(true), &Json::Bool(false))
        );
    }
}

// ---- a program that is gone ----

/// Scenario 15 for one way.
fn the_program_is_gone(way: Way) {
    let sandbox = Sandbox::with_agents();
    let (with, without) = (
        Place::new(&sandbox, "with"),
        Place::new(&sandbox, "without"),
    );
    let has_scripts = way != Way::OwnFiles;
    if has_scripts {
        with.add_scripts(way);
        without.add_scripts(way);
    }
    // `init` writes the path of the program that runs it.
    let program = sandbox.path("app/gitregister");
    copy_program(&e2e::binary(), &program);
    let mut init = with.repo.env.command(&program, &with.repo.dir);
    init.args(way.init());
    let done = Started::new(init, b"").wait().ok().json();
    assert_eq!(done.at("gitHooks.way").text(), way.name());
    assert_eq!(done.at("program").text(), text(&program));
    std::fs::remove_file(&program).unwrap();

    let start = Instant::now();
    let expected = without.work(has_scripts);
    let time_without = start.elapsed();
    let start = Instant::now();
    let seen = with.work(has_scripts);
    let time_with = start.elapsed();
    assert!(
        seen == expected,
        "with the hooks of a program that is gone:\n{seen}\n\nwithout:\n{expected}"
    );
    assert!(
        time_with < time_without * 3 + Duration::from_secs(20),
        "{time_with:?} with the hooks, {time_without:?} without"
    );
    // The agents' hooks say nothing either.
    for program in [Program::ClaudeCode, Program::Codex] {
        let mut agent = Agent::new(&sandbox, program, &with.repo.dir, 1);
        agent.event("SessionStart");
        agent.prompt("Hello");
        agent.end();
    }
    let events = with.repo.register_dir().join("events");
    assert_eq!(bytes_below(&events), Bytes::new());
}

// Scenario 15. REQ-INST-001: a person who removes the program and forgets `uninstall` could not commit any more, or would
// see an error at every commit.
#[test]
fn own_files_of_a_program_that_is_gone() {
    the_program_is_gone(Way::OwnFiles);
}

// Scenario 15. REQ-INST-001: Git stops a commit when a configured hook has no program (ARCHITECTURE §5.9, way 2).
#[test]
fn a_configuration_of_a_program_that_is_gone() {
    the_program_is_gone(Way::Configuration);
    the_program_is_gone(Way::PathConfiguration);
}

// Scenario 15. REQ-INST-001: the project's own scripts, with lines of a program that is gone.
#[test]
fn added_lines_of_a_program_that_is_gone() {
    the_program_is_gone(Way::Lines);
    the_program_is_gone(Way::PathLines);
}

// ---- the agents' files ----

/// Settings files as people and programs write them.
fn settings() -> Vec<(&'static str, String)> {
    let theirs = r#"{"type":"command","command":"echo 'their own hook' \"$HOME\"","timeout":5}"#;
    vec![
        (
            "indented, with hooks",
            format!(
                "{{\n  \"model\": \"a-model\",\n  \"hooks\": {{\n    \"Stop\": [\n      {{\n        \"matcher\": \"\",\n        \"hooks\": [\n          {theirs}\n        ]\n      }}\n    ],\n    \"PostToolUse\": []\n  }},\n  \"permissions\": {{\"allow\": [\"Bash(ls:*)\"]}}\n}}\n"
            ),
        ),
        (
            "on one line, no line end",
            format!(
                r#"{{"hooks":{{"SessionStart":[{{"matcher":"startup","hooks":[{theirs}]}}],"Stop":[{{"hooks":[{theirs}]}}]}},"model":"a-model"}}"#
            ),
        ),
        (
            "tabs, CRLF, numbers and escapes",
            "{\r\n\t\"größe\": 1.50e+3,\r\n\t\"path\": \"C:\\\\x\\u0041\\/\",\r\n\t\"list\": [ 1 , 2 ]\r\n}\r\n".to_string(),
        ),
        ("empty object", "{}".to_string()),
        ("empty object with a space", "{ }\n".to_string()),
        ("empty hooks", "{\"model\": \"a-model\", \"hooks\": {}}\n".to_string()),
        (
            "empty event",
            "{\n    \"hooks\": {\n        \"Stop\": [],\n        \"SessionEnd\": [ ]\n    }\n}\n".to_string(),
        ),
        ("hooks last, with a line in it", "{\"hooks\": {\n}}\n".to_string()),
    ]
}

/// Whether `text` can be made from `original` by adding characters only.
fn only_adds(original: &str, text: &str) -> bool {
    let mut rest = text.chars();
    original.chars().all(|c| rest.any(|other| other == c))
}

// Scenario 16. REQ-INST-002, REQ-INST-004: a person's settings would be reformatted, lose a hook, or keep something of
// gitregister for ever.
#[test]
fn the_agents_settings_come_back_byte_for_byte() {
    for (name, original) in settings() {
        let sandbox = Sandbox::with_agents();
        let repo = sandbox.repo("code");
        let files = [Program::ClaudeCode, Program::Codex]
            .map(|program| sandbox.path("home").join(program.settings()));
        for file in &files {
            std::fs::write(file, &original).unwrap();
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let before = bytes_below(&sandbox.path("home"));
        let run = repo.register(&["init"]);
        run.ok();
        for (file, provider) in files.iter().zip(["claude-code", "codex"]) {
            // `init` names the file, and what it added is a hook for each event.
            run.says(text(file));
            let changed = std::fs::read_to_string(file).unwrap();
            assert!(
                only_adds(&original, &changed),
                "{name}: something of the person is gone\n{changed}"
            );
            for event in ["SessionStart", "Stop", "SubagentStop", "SessionEnd"] {
                let ours = hook_commands(file, event)
                    .iter()
                    .filter(|command| command.contains(&format!("hook agent {provider}")))
                    .count();
                assert_eq!(ours, 1, "{name}: {event} in\n{changed}");
            }
        }
        let installed = bytes_below(&sandbox.path("home"));
        // Without `--agents` they stay, because other repositories use them, and `uninstall` says so.
        let run = repo.register(&["uninstall"]);
        run.ok();
        assert_same_bytes(&bytes_below(&sandbox.path("home")), &installed, name);
        assert!(run.all().contains("--agents"), "{}", run.describe());
        repo.register(&["uninstall", "--agents"]).ok();
        assert_same_bytes(&bytes_below(&sandbox.path("home")), &before, name);
    }
}

// Scenario 16. REQ-INST-004: a settings file that `init` created "is `{}` after removal and is not deleted" (ARCHITECTURE
// §5.9), and what the person added to it since stays.
#[test]
fn a_settings_file_that_init_created() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    repo.register(&["init"]).ok();
    let claude = sandbox.path("home").join(Program::ClaudeCode.settings());
    let codex = sandbox.path("home").join(Program::Codex.settings());
    let created = std::fs::read_to_string(&claude).unwrap();
    std::fs::write(
        &claude,
        created.replacen('{', "{\n  \"model\": \"a-model\",", 1),
    )
    .unwrap();
    repo.register(&["uninstall", "--agents"]).ok();
    assert_eq!(std::fs::read_to_string(&codex).unwrap().trim(), "{}");
    let left = std::fs::read_to_string(&claude).unwrap();
    let left = Json::parse(&left).unwrap_or_else(|why| panic!("not JSON: {why}\n{left}"));
    assert_eq!(left.keys(), ["model"]);
}

// REQ-INST-002: a file that `init` cannot change safely would be broken by it, or replaced although it is a link to a file
// that is kept elsewhere.
#[test]
fn a_settings_file_that_cannot_be_changed_safely_is_left_alone() {
    let odd = [
        ("not JSON", "{ // a comment\n  \"model\": \"a-model\"\n}\n"),
        ("no object", "[]\n"),
        ("hooks is no object", "{\"hooks\": []}\n"),
        ("an event is no array", "{\"hooks\": {\"Stop\": {}}}\n"),
        ("a key twice", "{\"hooks\": {}, \"hooks\": {}}\n"),
        ("empty", ""),
        ("a link", ""),
    ];
    for (name, content) in odd {
        let sandbox = Sandbox::with_agents();
        let repo = sandbox.repo("code");
        for program in [Program::ClaudeCode, Program::Codex] {
            let file = sandbox.path("home").join(program.settings());
            if name == "a link" {
                let real = sandbox.file(&format!("dotfiles/{}", program.provider()), "{}\n");
                std::os::unix::fs::symlink(real, file).unwrap();
            } else {
                std::fs::write(file, content).unwrap();
            }
        }
        let before = (
            bytes_below(&sandbox.path("home")),
            bytes_below(&sandbox.path("dotfiles")),
        );
        let run = repo.register(&["init"]);
        run.assert_no_panic();
        // What to add by hand is there for both agents, and the hooks of Git are installed.
        run.says("hook agent claude-code").says("hook agent codex");
        assert_same_bytes(&bytes_below(&sandbox.path("home")), &before.0, name);
        assert_same_bytes(&bytes_below(&sandbox.path("dotfiles")), &before.1, name);
        for hook in HOOKS {
            assert!(
                repo.common_dir().join("hooks").join(hook).is_file(),
                "{name}"
            );
        }
    }
}

// REQ-INST-002: `init` would write files of an agent that is not there or was not chosen.
#[test]
fn only_the_agents_that_are_there_or_chosen_get_hooks() {
    let files = |sandbox: &Sandbox| {
        [Program::ClaudeCode, Program::Codex]
            .map(|program| sandbox.path("home").join(program.settings()).exists())
    };
    let none = Sandbox::new();
    none.repo("code").register(&["init"]).ok();
    assert_eq!(files(&none), [false, false]);
    for (args, expected) in [
        (&["init"][..], [true, true]),
        (&["init", "--no-agents"], [false, false]),
        (&["init", "--agent", "claude-code"], [true, false]),
        (&["init", "--agent", "codex"], [false, true]),
    ] {
        let sandbox = Sandbox::with_agents();
        sandbox.repo("code").register(args).ok();
        assert_eq!(files(&sandbox), expected, "{args:?}");
    }
}

// Scenario 16. REQ-INST-004: `uninstall` would take the recorded sessions with it, or leave them when told to delete them.
#[test]
fn uninstall_keeps_what_is_recorded_unless_told() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    let before = bytes_below(&repo.common_dir().join("hooks"));
    repo.register(&["init"]).ok();
    assert_an_agents_commit_is_linked(&sandbox, &repo, 1);
    let commit = repo.head();
    let links = repo.links(&commit);
    repo.settle();
    let store = repo.store().picture();
    repo.register(&["uninstall"]).ok();
    store.assert_same(&repo.store().picture());
    assert_eq!(repo.links(&commit), links);
    // Nothing notes a commit any more.
    repo.write("readme.txt", "later\n");
    repo.commit_by_hand(&["readme.txt"], "Later");
    assert_eq!(repo.waiting(), 0);
    repo.register(&["uninstall", "--delete-data"]).ok();
    assert!(!repo.register_dir().exists());
    assert_same_bytes(
        &bytes_below(&repo.common_dir().join("hooks")),
        &before,
        "after uninstall",
    );
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
}

// REQ-INST-004, REQ-CAPTURE-008: a hook that began before the deletion and goes on after it would make the register again,
// with the event in it that the person has just had deleted. The hook runs through a stand-in for the program that holds
// it: `post-commit` before it begins, and `post-rewrite` in the middle, where it waits for the commits that Git names. The
// stand-in lets go of it by itself after two minutes.
#[test]
fn a_hook_that_outlives_the_deletion_leaves_nothing() {
    for (hook, commit) in [
        (
            "post-commit",
            &["commit", "-q", "--allow-empty", "-m", "x"][..],
        ),
        ("post-rewrite", &["commit", "-q", "--amend", "-m", "x"]),
    ] {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("code");
        // `init` writes the path of the program that runs it.
        let program = sandbox.path("app/gitregister");
        copy_program(&e2e::binary(), &program);
        let mut init = repo.env.command(&program, &repo.dir);
        init.args(["init", "--hooks", "files"]);
        Started::new(init, b"").wait().ok();
        let [held, go, pairs, ended] =
            ["held", "go", "pairs", "ended"].map(|name| sandbox.path(name));
        let (real, wait) = (
            e2e::binary(),
            format!(
                "echo >'{}'; n=0; while [ ! -e '{}' ] && [ $n -lt 6000 ]; do sleep 0.02; n=$((n + 1)); done",
                text(&held),
                text(&go)
            ),
        );
        // It is given a second to come to its standard input. If that is too short, the test shows less and does not fail.
        let run = match hook {
            "post-commit" => format!("{wait}\n'{0}' \"$@\"", text(&real)),
            _ => format!(
                "cat >'{1}'\n{{ sleep 1; {wait}; cat '{1}'; }} | '{0}' \"$@\"",
                text(&real),
                text(&pairs)
            ),
        };
        std::fs::remove_file(&program).unwrap();
        put_program(
            &program,
            format!(
                "#!/bin/sh\n[ \"$2\" = {hook} ] || exec '{}' \"$@\"\n{run}\necho $? >'{}'\n",
                text(&real),
                text(&ended)
            ),
        );
        std::thread::scope(|scope| {
            let commit = scope.spawn(|| repo.git_as(&[], commit));
            eventually(
                "the hook is held",
                || held.exists().then_some(()),
                || format!("{hook} of {}", commit.is_finished()),
            );
            repo.register(&["uninstall", "--delete-data"])
                .ok()
                .says("Deleted ");
            assert!(!repo.register_dir().exists(), "{hook}");
            assert!(!ended.exists(), "{hook} was not held");
            std::fs::write(&go, "").unwrap();
            let commit = commit.join().unwrap();
            assert_eq!(commit.ok().all(), "", "{hook}");
        });
        assert_eq!(std::fs::read_to_string(&ended).unwrap(), "0\n", "{hook}");
        assert!(!repo.register_dir().exists(), "{hook}");
    }
}

// ---- pause ----

// Scenario 17. REQ-PRIV-004: what a person did while capture was paused would be recorded afterwards. "While it is there the
// hooks write no event" (ARCHITECTURE §5.9), so nothing tells of it later, but the next event of the session itself.
#[test]
fn nothing_that_happened_while_paused_is_recorded() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    repo.register(&["init"]).ok();
    repo.register(&["pause"]).ok();
    let status = repo.register(&["status", "--json"]).ok().json();
    assert_eq!(status.at("capture.isPaused"), &Json::Bool(true));
    let mut sessions = Vec::new();
    let mut commits = Vec::new();
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = Agent::new(&sandbox, program, &repo.dir, n);
        agent.event("SessionStart");
        agent.prompt("Work while capture is paused");
        let (one, two) = (format!("{n}/one.txt"), format!("{n}/two.txt"));
        agent.edit(&repo.dir.join(&one), "text\n");
        agent.edit(&repo.dir.join(&two), "text\n");
        repo.git(&["add", "--", &one]);
        commits.push(agent.commit(&repo, "By the agent"));
        agent.end();
        commits.push(repo.commit_by_hand(&[&two], "By a person"));
        sessions.push(agent);
    }
    let events = repo.register_dir().join("events");
    assert_eq!(bytes_below(&events), Bytes::new());
    repo.register(&["resume"]).ok();
    repo.settle();
    assert_eq!(repo.session_keys(), Vec::<String>::new());
    // A later event of one of the sessions: it is captured, and the other one is not.
    sessions[0].prompt("Work after capture was resumed");
    sessions[0].end();
    repo.settle();
    assert_eq!(repo.session_keys(), [sessions[0].key()]);
    // Nothing told of the commits, so nobody decided about them.
    for commit in &commits {
        assert_eq!(repo.links(commit), Vec::<String>::new());
    }
    assert_eq!(repo.store().records("links").len(), 0);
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

/// A session with a commit of its own and one that a person made of its file, queued while the lock was held, and then
/// a pause. Returns the session and the two commits.
fn queued_before_a_pause(sandbox: &Sandbox, repo: &Repo) -> (Agent, String, String) {
    repo.register(&["init"]).ok();
    let lock = hold_the_lock(repo);
    let mut agent = Agent::claude(sandbox, &repo.dir, 1);
    agent.event("SessionStart");
    agent.prompt("Work before the pause");
    agent.edit(&repo.dir.join("readme.txt"), "by the session\n");
    agent.edit(&repo.dir.join("src/main.txt"), "by the session\n");
    repo.git(&["add", "readme.txt"]);
    let by_agent = agent.commit(repo, "By the agent");
    agent.end();
    // In the same second the person's commit would fall into the agent's shell call, which names `git commit`.
    next_second();
    let by_hand = repo.commit_by_hand(&["src/main.txt"], "By a person");
    repo.register(&["pause"]).ok();
    drop(lock);
    (agent, by_agent, by_hand)
}

// Scenario 17. REQ-PRIV-004: "`resume` removes it; while it is there the hooks write no event and the drain captures nothing,
// and events already queued wait" (ARCHITECTURE §5.9): a query while capture is paused would use them up.
#[test]
fn what_was_queued_before_a_pause_waits() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    let (agent, ..) = queued_before_a_pause(&sandbox, &repo);
    let listed = repo.register(&["sessions", "--json"]);
    let state = format!("{}\n{}", listed.describe(), repo.state_of_the_register());
    assert_eq!(repo.store().snapshots(&agent.key()).len(), 0, "{state}");
    // The start, the stop and the end of the session, and two commits.
    assert_eq!(repo.waiting(), 5, "an event did not wait\n{state}");
}

// Scenario 17. REQ-PRIV-004, REQ-LINK-008: a commit that was made before the pause would lose its evidence, or its link, for
// good, because a query while capture is paused decided it without its session (ARCHITECTURE §5.9, and §5.2, "Not without
// its session").
#[test]
fn a_pause_costs_no_link_of_an_earlier_commit() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    let (agent, by_agent, by_hand) = queued_before_a_pause(&sandbox, &repo);
    repo.register(&["sessions", "--json"]).ok();
    repo.register(&["resume"]).ok();
    repo.settle();
    assert_eq!(repo.session_keys(), [agent.key()]);
    assert_eq!(
        (repo.links(&by_agent), repo.links(&by_hand)),
        (
            vec![format!(
                "{} agent env:claude-code files:1 tool-commit",
                agent.key()
            )],
            vec![format!("{} assisted files:1", agent.key())],
        ),
        "the links of the agent's commit and of the person's commit"
    );
}

// ---- a hook does little, and never harm ----

// REQ-CAPTURE-009: a commit would wait for transcripts to be read and objects to be written. While another command holds the
// lock nobody can write, and the hooks return all the same: what they saw waits in the queue.
#[test]
fn a_hook_only_notes_what_happened() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    repo.register(&["init"]).ok();
    let lock = hold_the_lock(&repo);
    let mut agent = Agent::claude(&sandbox, &repo.dir, 1);
    let start = Instant::now();
    agent.event("SessionStart");
    agent.prompt("Generate the readme");
    repo.write("readme.txt", "generated\n");
    repo.git(&["add", "readme.txt"]);
    let commit = agent.commit(&repo, "Generated");
    agent.end();
    // A command that waited for the lock would take ten seconds (ARCHITECTURE §5.1), and there are four hooks.
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "{:?}",
        start.elapsed()
    );
    let status = repo.register(&["status", "--json"]).ok().json();
    assert_eq!(status.at("waiting.sessionEvents").number(), 3);
    assert_eq!(status.at("waiting.commitEvents").number(), 1);
    assert_eq!(repo.store().ledger_head(), None);
    drop(lock);
    repo.assert_links(
        &commit,
        &[format!("{} agent env:claude-code tool-commit", agent.key())],
    );
}

// Scenario 18. REQ-INST-002, REQ-CAPTURE-009: the agents' hooks serve every repository of the user, and would start a
// register in one that nobody asked to record.
#[test]
fn a_repository_without_init_gets_nothing() {
    let sandbox = Sandbox::with_agents();
    let first = sandbox.repo("code");
    first.register(&["init"]).ok();
    let other = sandbox.repo("other");
    for (n, program) in [(1, Program::ClaudeCode), (2, Program::Codex)] {
        let mut agent = Agent::new(&sandbox, program, &other.dir, n);
        let before = other.picture();
        agent.event("SessionStart");
        agent.prompt("Work in a repository without a register");
        agent.response("Done.");
        agent.event("Stop");
        before.assert_same(&other.picture());
        other.write("readme.txt", &format!("generated {n}\n"));
        other.git(&["add", "readme.txt"]);
        agent.commit(&other, "Generated");
        let before = other.picture();
        agent.end();
        before.assert_same(&other.picture());
    }
    assert!(!other.register_dir().exists());
    // A directory that is no repository at all.
    let plain = sandbox.path("no repository");
    std::fs::create_dir_all(&plain).unwrap();
    let mut agent = Agent::claude(&sandbox, &plain, 3);
    agent.event("SessionStart");
    agent.end();
    assert_eq!(bytes_below(&plain), Bytes::new());
    // Nor does the first repository get what was done elsewhere.
    first.settle();
    assert_eq!(first.session_keys(), Vec::<String>::new());
}

// REQ-CAPTURE-008: a register that is damaged, in whatever way, would stop a person's commit or push, or print into it.
#[test]
fn a_damaged_register_never_stops_git_or_an_agent() {
    type Damage = fn(&Path, &Path);
    let damages: [(&str, Damage); 6] = [
        ("the queue is a file", |register, _| {
            drop(std::fs::remove_dir_all(register.join("events")));
            std::fs::write(register.join("events"), "no directory\n").unwrap();
        }),
        ("the queue leads elsewhere", |register, elsewhere| {
            drop(std::fs::remove_dir_all(register.join("events")));
            std::os::unix::fs::symlink(elsewhere, register.join("events")).unwrap();
        }),
        ("the store is gone", |register, _| {
            std::fs::remove_dir_all(register.join("store.git")).unwrap();
        }),
        ("the store is garbage", |register, _| {
            std::fs::write(register.join("store.git/HEAD"), "garbage\n").unwrap();
            std::fs::write(register.join("store.git/config"), "[garbage\n").unwrap();
        }),
        ("nothing can be written", |register, _| {
            std::fs::set_permissions(register, std::fs::Permissions::from_mode(0o500)).unwrap();
        }),
        ("nothing can be read", |register, _| {
            std::fs::set_permissions(register, std::fs::Permissions::from_mode(0o000)).unwrap();
        }),
    ];
    for (name, damage) in damages {
        let sandbox = Sandbox::with_agents();
        let (with, without) = (
            Place::new(&sandbox, "with"),
            Place::new(&sandbox, "without"),
        );
        with.repo.register(&["init"]).ok();
        let register = with.repo.register_dir();
        let elsewhere = sandbox.path("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        damage(&register, &elsewhere);
        let mut agent = Agent::claude(&sandbox, &with.repo.dir, 1);
        agent.event("SessionStart");
        agent.prompt("Hello");
        let (seen, expected) = (with.work(false), without.work(false));
        assert!(
            seen == expected,
            "{name}:\nwith gitregister:\n{seen}\n\nwithout:\n{expected}"
        );
        with.repo.write("readme.txt", "generated\n");
        with.repo.git(&["add", "readme.txt"]);
        agent.commit(&with.repo, "Generated");
        agent.end();
        assert_eq!(bytes_below(&elsewhere), Bytes::new(), "{name}");
        // So that the sandbox can be removed.
        std::fs::set_permissions(&register, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
}

// REQ-CAPTURE-008, REQ-NFR-006: a session that cannot be captured would be lost without a word. It is tried three times in all
// (ARCHITECTURE §5.1), then set aside, and `status` says so without a text of the transcript.
#[test]
fn a_failure_is_shown_by_status() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    repo.register(&["init"]).ok();
    let mut agent = Agent::claude(&sandbox, &repo.dir, 1);
    agent.prompt("A private word: Schnabeltier");
    agent.response("Done.");
    let unreadable = std::fs::Permissions::from_mode(0o000);
    std::fs::set_permissions(&agent.transcript, unreadable).unwrap();
    agent.event("Stop");
    repo.write("readme.txt", "mine\n");
    repo.commit_by_hand(&["readme.txt"], "A commit in the meantime");
    eventually(
        "the event is set aside",
        || {
            repo.register(&["sessions", "--json"]);
            let status = repo.register(&["status", "--json"]).json();
            (status.at("waiting.failed").number() == 1).then_some(())
        },
        || repo.state_of_the_register(),
    );
    let status = repo.register(&["status", "--json"]);
    let time = status.ok().json().at("lastFailure.time").text().to_string();
    assert!(time.ends_with('Z'), "{time}");
    status.hides("Schnabeltier");
    repo.register(&["status"]).ok().hides("Schnabeltier");
    let log = std::fs::read_to_string(repo.register_dir().join("log")).unwrap();
    assert!(!log.is_empty() && !log.contains("Schnabeltier") && !log.contains(".jsonl"));
    let mode = std::fs::Permissions::from_mode(0o600);
    std::fs::set_permissions(&agent.transcript, mode).unwrap();
}

// REQ-CAPTURE-008, REQ-NFR-008: input that no agent gives, or a marker that names no possible session, would end in an error
// in the agent's window or in a commit, or name a file outside the register.
#[test]
fn strange_input_of_a_hook_is_survived() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("code");
    repo.register(&["init"]).ok();
    let agent = Agent::claude(&sandbox, &repo.dir, 1);
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    let cwd = text(&repo.dir);
    let inputs = [
        String::new(),
        "not JSON".to_string(),
        "[]".to_string(),
        "{}".to_string(),
        deep,
        format!(
            r#"{{"session_id":"../../../outside","transcript_path":"/etc/hosts","cwd":"{cwd}","hook_event_name":"Stop"}}"#
        ),
        format!(
            r#"{{"session_id":7,"transcript_path":[],"cwd":"{cwd}","hook_event_name":"Stop"}}"#
        ),
        format!(
            r#"{{"session_id":"abc","transcript_path":"relative.jsonl","cwd":"{cwd}","hook_event_name":"Stop"}}"#
        ),
        format!(
            r#"{{"session_id":"abc","transcript_path":"/x.jsonl","cwd":"{cwd}","hook_event_name":"NoSuchEvent"}}"#
        ),
    ];
    for command in hook_commands(&agent.settings_file(), "Stop") {
        for input in &inputs {
            let run = agent.run_hook_with(&command, input.as_bytes());
            assert_eq!(run.ok().all(), "", "{}", run.describe());
        }
    }
    let marker = [
        ("CLAUDECODE", "1".to_string()),
        (
            "CLAUDE_CODE_SESSION_ID",
            "../$(touch x)\n; exit 1".to_string(),
        ),
    ];
    repo.write("readme.txt", "changed\n");
    repo.git(&["add", "readme.txt"]);
    let run = repo.git_as(&marker, &["commit", "-q", "-m", "A strange marker"]);
    assert_eq!(run.ok().all(), "", "{}", run.describe());
    repo.settle();
    assert_eq!(repo.session_keys(), Vec::<String>::new());
    assert_eq!(repo.links(&repo.head()), Vec::<String>::new());
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    // And after all of that a real session is captured as always.
    assert_an_agents_commit_is_linked(&sandbox, &repo, 2);
}

// ---- a directory that never answers ----

/// A `git` in front of the real one that never answers for the directories whose path has `slow` in it, wherever the caller
/// says which one it means. It ignores the polite signal. Gives the `PATH` and the file that gets the number of its process.
fn stalling_git(sandbox: &Sandbox, slow: &str) -> (String, PathBuf) {
    let caller = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&caller).map(|dir| dir.join("git"));
    let real = real.into_iter().find(|git| git.is_file()).unwrap();
    let (dir, stalled) = (sandbox.path("stalling"), sandbox.path("stalled"));
    std::fs::write(&stalled, "").unwrap();
    let body = format!(
        "#!/bin/sh
case \"$* $(pwd -P)\" in
*'{slow}'*)
  trap '' TERM
  echo $$ >>'{}'
  exec sleep 60 ;;
esac
exec '{}' \"$@\"
",
        text(&stalled),
        text(&real)
    );
    put_program(&dir.join("git"), body);
    (format!("{}:{caller}", text(&dir)), stalled)
}

/// Calls the hook of an agent, which must end with status 0, say nothing and take less time than `init` gives it. The
/// outputs have to be closed too: an agent waits for that.
#[track_caller]
fn call_in_time(sandbox: &Sandbox, agent: &str, path: &str, input: &str) {
    let mut command = sandbox
        .env
        .register_command(Path::new("/"), &["hook", "agent", agent]);
    command.env("PATH", path);
    let start = Instant::now();
    let run = Started::new(command, input.as_bytes()).wait();
    let took = start.elapsed();
    assert_eq!(run.ok().all(), "", "{}", run.describe());
    assert!(took < Duration::from_secs(5), "{agent}: {took:?}");
}

/// Checks that so many calls of Git gave no answer, and that nothing of them is left. One that has ended and whose status
/// nobody took is not left: its parent is gone, and the first process of a container can take its time.
#[track_caller]
fn assert_all_ended(stalled: &Path, calls: usize) {
    let numbers = std::fs::read_to_string(stalled).unwrap();
    assert_eq!(numbers.lines().count(), calls, "{numbers}");
    let is_there = |number: &str| {
        let mut ask = std::process::Command::new("/bin/sh");
        let script =
            "kill -s 0 \"$1\" 2>/dev/null && ! grep -q ') Z ' \"/proc/$1/stat\" 2>/dev/null";
        ask.args(["-c", script, "sh", number]);
        ask.envs([e2e::ceiling()]).status().unwrap().success()
    };
    let start = Instant::now();
    while let Some(left) = numbers.split_whitespace().find(|one| is_there(one)) {
        // They would end by themselves after a minute.
        let is_late = start.elapsed() > Duration::from_secs(20);
        assert!(!is_late, "process {left} is still there: {numbers}");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::write(stalled, "").unwrap();
}

/// The working directory of each event that waits, and whether it says `outside`. The queue is empty after that.
fn take_places(repo: &Repo) -> Vec<(String, bool)> {
    let events = repo.register_dir().join("events");
    let entries = std::fs::read_dir(&events).map(|entries| entries.map(|entry| entry.unwrap()));
    let mut files: Vec<PathBuf> = entries.into_iter().flatten().map(|it| it.path()).collect();
    files.sort();
    let place = |file: &PathBuf| {
        let event = std::fs::read_to_string(file).unwrap();
        std::fs::remove_file(file).unwrap();
        let place = Json::parse(&event).unwrap().at("cwd").text().to_string();
        (place, event.contains("\"outside\":true"))
    };
    files.iter().map(place).collect()
}

/// What Antigravity gives its hook at the end of a turn of a conversation about these directories.
fn turn_about(paths: &[&str]) -> String {
    let id = "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5";
    let paths: Vec<String> = paths.iter().map(|path| format!("{path:?}")).collect();
    let paths = paths.join(",");
    format!(
        r#"{{"conversationId":"{id}","transcriptPath":"/invented/{id}/transcript.jsonl","workspacePaths":[{paths}],"executionNum":1}}"#
    )
}

// REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004, REQ-PRIV-004 (DECISIONS D100 point 7): one workspace path on a dead mount
// would cost the agent the whole time of the hook at every turn, and every repository of the conversation its event.
#[test]
fn a_directory_that_never_answers_costs_no_other_repository_its_event() {
    let sandbox = Sandbox::with_agents();
    let (one, two) = (sandbox.repo("one"), sandbox.repo("two"));
    let locks = [&one, &two].map(|repo| {
        repo.register(&["init"]).ok();
        // Nobody takes the events away.
        hold_the_lock(repo)
    });
    let stuck = ["slow/one", "slow/two"].map(|name| {
        std::fs::create_dir_all(sandbox.path(name)).unwrap();
        text(&sandbox.path(name)).to_string()
    });
    let (path, stalled) = stalling_git(&sandbox, text(&sandbox.path("slow")));
    let (a, b) = (text(&one.dir), text(&two.dir));
    let [s, t] = [stuck[0].as_str(), &stuck[1]];
    let outside = |place: &str| (place.to_string(), true);
    for (paths, calls, in_one, in_two) in [
        (&[a, s][..], 1, vec![outside(a)], vec![]),
        (&[s, a, b], 1, vec![outside(a)], vec![outside(b)]),
        (&[s, a, s, a], 1, vec![outside(a)], vec![]),
        // More than one, and the same place in two spellings: they have the time together.
        (
            &[s, t, &format!("{s}/"), a, &format!("{t}/."), b],
            4,
            vec![outside(a)],
            vec![outside(b)],
        ),
        (&[s], 1, vec![], vec![]),
    ] {
        call_in_time(&sandbox, "antigravity", &path, &turn_about(paths));
        assert_all_ended(&stalled, calls);
        let found = (take_places(&one), take_places(&two));
        assert_eq!(found, (in_one, in_two), "{paths:?}");
    }
    // The others name one place.
    for agent in ["claude-code", "codex"] {
        let of = |place: &str| {
            format!(
                r#"{{"session_id":"0f8e1c52-6a3b-4d7e-9b10-2c4d5e6f7a8b","transcript_path":"/invented/x.jsonl","cwd":"{place}","hook_event_name":"Stop"}}"#
            )
        };
        call_in_time(&sandbox, agent, &path, &of(s));
        assert_all_ended(&stalled, 1);
        call_in_time(&sandbox, agent, &path, &of(a));
        assert_all_ended(&stalled, 0);
        let found = (take_places(&one), take_places(&two));
        assert_eq!(found, (vec![(a.to_string(), false)], vec![]), "{agent}");
    }
    drop(locks);
    let log = |repo: &Repo| std::fs::read_to_string(repo.register_dir().join("log"));
    assert!(log(&one).is_err() && log(&two).is_err());
}

// REQ-CAPTURE-008, REQ-NFR-004: a hook of Git would hold up the commit that it is called for.
#[test]
fn a_git_that_never_answers_holds_up_no_hook_of_git() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("slow");
    repo.register(&["init"]).ok();
    let (path, stalled) = stalling_git(&sandbox, text(&repo.dir));
    for hook in [&["post-commit"][..], &["pre-push", "origin", "x"]] {
        let args = [&["hook"], hook].concat();
        let mut command = sandbox.env.register_command(&repo.dir, &args);
        command.env("PATH", &path);
        let start = Instant::now();
        let run = Started::new(command, b"").wait();
        assert_eq!(run.ok().all(), "", "{}", run.describe());
        assert!(start.elapsed() < Duration::from_secs(5), "{hook:?}");
        assert_all_ended(&stalled, 1);
        assert_eq!(repo.waiting(), 0, "{hook:?}");
    }
}

// REQ-CAPTURE-008: whoever gives up on a hook ends its process group, an agent at its own limit and the terminal at Ctrl-C.
// The Git that the hook waits for is in this group.
#[test]
fn a_git_that_never_answers_ends_with_the_group_of_its_hook() {
    let sandbox = Sandbox::with_agents();
    let repo = sandbox.repo("slow");
    repo.register(&["init"]).ok();
    let (path, stalled) = stalling_git(&sandbox, text(&repo.dir));
    let mut command = sandbox
        .env
        .register_command(&repo.dir, &["hook", "post-commit"]);
    command.env("PATH", &path).process_group(0);
    let hook = Started::new(command, b"");
    let read = || std::fs::read_to_string(&stalled).unwrap();
    eventually(
        "Git is asked",
        || read().ends_with('\n').then_some(()),
        read,
    );
    assert!(kill_group(hook.id()));
    hook.wait();
    assert_all_ended(&stalled, 1);
}

// REQ-SYNC-008, REQ-CAPTURE-008
// model: AutoSync.ShownAsDoneIsDone
#[test]
fn the_marker_names_the_git_that_pushes() {
    for way in ["direct", "script", "manager"] {
        let sandbox = Sandbox::new();
        let place = Place::new(&sandbox, way);
        let repo = &place.repo;
        repo.register(&["init", "--hooks", "files", "--no-agents"])
            .ok();
        let hooks = repo.common_dir().join("hooks");
        if way != "direct" {
            std::fs::rename(hooks.join("pre-push"), hooks.join("second")).unwrap();
            let call = if way == "script" {
                "sh .git/hooks/second \"$@\""
            } else {
                repo.git(&["config", "alias.manager", "!sh .git/hooks/second"]);
                "git manager \"$@\" pre-push"
            };
            put_program(
                &hooks.join("pre-push"),
                &format!("#!/bin/sh\n{call}\nexit $?\n"),
            );
        }
        let mut git = repo.env.command("git", &repo.dir);
        git.args(["push", "-q", "origin", "main"]);
        let push = Started::new(git, b"");
        let id = push.id();
        push.wait().ok();
        let events = std::fs::read_dir(repo.common_dir().join("register/events")).unwrap();
        let markers: Vec<Json> = events
            .map(|e| {
                let bytes = std::fs::read_to_string(e.unwrap().path()).unwrap();
                Json::parse(&bytes).unwrap()
            })
            .collect();
        assert_eq!(markers.len(), 1, "{way}");
        assert_eq!(markers[0].at("remote").text(), "origin");
        assert_eq!(markers[0].at("pusher").number(), u64::from(id), "{way}");
    }
}
