//! The rules for running Git (ARCHITECTURE section 7.1, DECISIONS D27), each by its effect.

use std::fs;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use register_host::fake::FakeHost;
use register_host::{
    CODE_COMMANDS, CONFIG_READS, HOOK_PROBE, Host, HostError, LOCAL_ENV_VARS, MAX_OUTPUT_BYTES,
    Mode, RealHost, Repo,
};

use crate::support::{Footprint, TempDir, git, make_repository, plain_env, put_program};
use crate::{fake_git, host, host_with, real_git, with_repository};

/// The output of a Git command that has to succeed.
fn ask(host: &mut RealHost, repo: Repo, args: &[&str], stdin: &[u8]) -> String {
    let output = host.git(repo, args, stdin).unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status, 0, "{args:?}: {errors}");
    String::from_utf8(output.stdout).unwrap()
}

fn status(host: &mut RealHost, repo: Repo, args: &[&str]) -> i32 {
    host.git(repo, args, b"").unwrap().status
}

/// The environment that a Git command itself runs in. `print_env` puts a Git first on `PATH` that prints it.
fn environment_of(host: &mut RealHost, repo: Repo) -> Vec<String> {
    let text = ask(host, repo, &["cat-file", "--print-env"], b"");
    text.lines().map(str::to_string).collect()
}

/// A Git that prints its environment for `cat-file --print-env`, and else is the one of the tests.
fn print_env(dir: &TempDir) -> String {
    let git = real_git();
    let body = format!("case \"$*\" in *--print-env) exec env;; *) exec '{git}' \"$@\";; esac");
    fake_git(dir, &body)
}

/// Puts a hook at `path` that leaves a mark, and gives the path of the mark.
fn put_hook(path: &str) -> String {
    let mark = format!("{path}.ran");
    let hook = format!("#!/bin/sh\necho ran >> '{mark}'\n");
    put_program(path, hook, 0o755);
    mark
}

// REQ-STORE-004: a new Git with a new variable has to fail here.
#[test]
fn the_list_of_variables_is_the_one_of_this_git() {
    let printed = git("/", &["rev-parse", "--local-env-vars"]);
    let mut printed: Vec<&str> = printed.lines().collect();
    let mut ours = LOCAL_ENV_VARS.to_vec();
    printed.sort_unstable();
    ours.sort_unstable();
    assert_eq!(ours, printed);
}

// REQ-STORE-001, REQ-STORE-004: the variables of a hook name the code repository and its index.
#[test]
fn a_store_command_in_a_hook_does_not_touch_the_code_repository() {
    let (_dir, code) = with_repository();
    let git_dir = format!("{code}/.git");
    let (index, objects) = (format!("{git_dir}/index"), format!("{git_dir}/objects"));
    let mut host = host_with(
        &code,
        &[
            ("GIT_DIR", &git_dir),
            ("GIT_WORK_TREE", &code),
            ("GIT_COMMON_DIR", &git_dir),
            ("GIT_INDEX_FILE", &index),
            ("GIT_OBJECT_DIRECTORY", &objects),
            ("GIT_ALTERNATE_OBJECT_DIRECTORIES", &objects),
        ],
    );
    let before = Footprint::of(&code);
    host.ensure_store().unwrap();
    let blob = ask(
        &mut host,
        Repo::Store,
        &["hash-object", "-w", "--stdin"],
        b"x",
    );
    let blob = blob.trim_end();
    ask(&mut host, Repo::Store, &["read-tree", "--empty"], b"");
    ask(
        &mut host,
        Repo::Store,
        &["update-ref", "refs/register/x", blob],
        b"",
    );
    assert_eq!(Footprint::of(&code), before);

    let store = host.discover().unwrap().store();
    assert_eq!(git(&store, &["cat-file", "-p", blob]), "x");
    assert!(fs::exists(format!("{store}/refs/register/x")).unwrap());
    let head = git(&code, &["rev-parse", "HEAD"]);
    let seen = ["cat-file", "-e", head.trim_end()];
    assert_ne!(
        status(&mut host, Repo::Store, &seen),
        0,
        "alternates leaked"
    );
}

// REQ-STORE-004
#[test]
fn a_code_command_uses_the_repository_that_was_found_and_no_other() {
    let (dir, code) = with_repository();
    let other = dir.at("other");
    git("/", &["init", "-q", &other]);
    let blob = {
        fs::write(format!("{other}/f"), "only here").unwrap();
        git(&other, &["add", "f"]);
        git(&other, &["rev-parse", ":f"])
    };
    let of_other = |name: &str| format!("{other}/.git/{name}");
    let mut host = host_with(
        &code,
        &[
            ("GIT_INDEX_FILE", &of_other("index")),
            ("GIT_OBJECT_DIRECTORY", &of_other("objects")),
            ("GIT_PREFIX", "sub/"),
        ],
    );
    // `:<path>` is an entry of the index.
    for (entry, is_there) in [(":file", true), (":staged", true), (":f", false)] {
        let found = status(&mut host, Repo::Code, &["cat-file", "-e", entry]);
        assert_eq!(found == 0, is_there, "{entry}");
    }
    assert_ne!(
        status(&mut host, Repo::Code, &["cat-file", "-e", blob.trim_end()]),
        0
    );
    ask(&mut host, Repo::Code, &["cat-file", "-e", "HEAD"], b"");
}

// REQ-STORE-004: the directory a command runs in can be in no repository, or in another one.
#[test]
fn a_code_command_names_its_repository() {
    let (dir, code) = with_repository();
    let elsewhere = dir.at("elsewhere");
    make_repository(&elsewhere, "sha1");
    let git_dir = format!("{code}/.git");
    let hook = [("GIT_DIR", git_dir.as_str()), ("GIT_WORK_TREE", &elsewhere)];
    let mut host = host_with(&elsewhere, &hook);
    let find = ["rev-parse", "--absolute-git-dir"];
    assert_eq!(ask(&mut host, Repo::Code, &find, b"").trim_end(), git_dir);
}

// REQ-STORE-003: HEAD and the index are those of the worktree the command was started in.
#[test]
fn a_code_command_in_a_linked_worktree_sees_that_worktree() {
    let (dir, code) = with_repository();
    let linked = dir.at("linked");
    git(&code, &["worktree", "add", "-q", &linked, "side"]);
    let mut host = host(&linked);
    let head = ask(&mut host, Repo::Code, &["rev-parse", "HEAD"], b"");
    assert_eq!(head, git(&code, &["rev-parse", "side"]));
    for (entry, is_there) in [(":file", true), (":staged", false)] {
        let found = status(&mut host, Repo::Code, &["cat-file", "-e", entry]);
        assert_eq!(found == 0, is_there, "{entry}");
    }
}

// REQ-STORE-001: neither the user, nor the system, nor the store itself makes a store command do more.
#[test]
fn configuration_of_the_user_and_the_system_is_for_code_commands_only() {
    let (dir, code) = with_repository();
    let home = dir.at("home");
    let hook = put_hook(&format!("{home}/hooks/reference-transaction"));
    fs::write(
        format!("{home}/.gitconfig"),
        format!(
            "[core]\nhooksPath = {home}/hooks\n[alias]\nhello = !echo hello\n[gc]\nauto = 1\n[init]\ntemplateDir = {home}/hooks\n[maintenance]\nauto = true\n"
        ),
    )
    .unwrap();
    let system = dir.at("system");
    fs::write(&system, "[test]\nsystem = yes\n").unwrap();
    let mut host = host_with(
        &code,
        &[
            ("HOME", &home),
            ("GIT_CONFIG_NOSYSTEM", "0"),
            ("GIT_CONFIG_SYSTEM", &system),
        ],
    );
    host.ensure_store().unwrap();

    for (key, for_code) in [
        ("core.hooksPath", format!("{home}/hooks")),
        ("alias.hello", "!echo hello".to_string()),
        ("gc.auto", "1".to_string()),
        ("test.system", "yes".to_string()),
    ] {
        let seen = ask(&mut host, Repo::Code, &["config", "--get", key], b"");
        assert_eq!(seen.trim_end(), for_code);
    }
    assert_eq!(
        status(&mut host, Repo::Store, &["config", "--get", "alias.hello"]),
        1
    );
    assert_eq!(
        status(&mut host, Repo::Store, &["config", "--get", "test.system"]),
        1
    );
    assert_ne!(status(&mut host, Repo::Store, &["hello"]), 0);
    let all = ask(
        &mut host,
        Repo::Store,
        &["config", "--list", "--show-origin"],
        b"",
    );
    let foreign: Vec<&str> = all
        .lines()
        .filter(|line| !line.starts_with("command line:") && !line.contains("store.git/config"))
        .filter(|line| !line.starts_with("file:config\t"))
        .collect();
    assert_eq!(foreign, [""; 0]);
    for (key, value) in [("gc.auto", "0"), ("maintenance.auto", "false")] {
        let seen = ask(&mut host, Repo::Store, &["config", "--get", key], b"");
        assert_eq!(seen.trim_end(), value);
    }

    let store = host.discover().unwrap().store();
    let trusted = ask(
        &mut host,
        Repo::Store,
        &["config", "--get", "safe.directory"],
        b"",
    );
    assert_eq!(trusted.trim_end(), store);
    let own_hook = put_hook(&format!("{store}/hooks/reference-transaction"));
    let blob = ask(
        &mut host,
        Repo::Store,
        &["hash-object", "-w", "--stdin"],
        b"x",
    );
    let update = ["update-ref", "refs/register/x", blob.trim_end()];
    ask(&mut host, Repo::Store, &update, b"");
    assert!(!fs::exists(&hook).unwrap(), "a hook of the user ran");
    assert!(!fs::exists(&own_hook).unwrap(), "a hook of the store ran");

    // The hook does run for a Git without the rules, so the two checks above can fail.
    git(&store, &["update-ref", "refs/register/y", blob.trim_end()]);
    assert!(fs::exists(&own_hook).unwrap());
}

// REQ-STORE-004: `git -c key=value commit` passes its settings to hooks in the environment.
#[test]
fn settings_in_the_environment_reach_no_command() {
    let (_dir, code) = with_repository();
    let mut host = host_with(
        &code,
        &[
            ("GIT_CONFIG_PARAMETERS", "'test.one=1'"),
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "test.two"),
            ("GIT_CONFIG_VALUE_0", "2"),
        ],
    );
    host.ensure_store().unwrap();
    for repo in [Repo::Code, Repo::Store] {
        for key in ["test.one", "test.two"] {
            assert_eq!(
                status(&mut host, repo, &["config", "--get", key]),
                1,
                "{key}"
            );
        }
    }
}

// REQ-STORE-001: variables of Git that are not in its list of local ones and would still steer a store
// command: the kind of repository, where refs may be written, and where a trace goes.
#[test]
fn no_other_variable_of_git_steers_a_store_command() {
    let (dir, code) = with_repository();
    let trace = dir.at("trace");
    let mut host = host_with(
        &code,
        &[
            ("GIT_DEFAULT_REF_FORMAT", "reftable"),
            ("GIT_DEFAULT_HASH", "sha256"),
            ("GIT_TEMPLATE_DIR", &code),
            ("GIT_QUARANTINE_PATH", "/nowhere"),
        ],
    );
    host.ensure_store().unwrap();
    let format = ask(
        &mut host,
        Repo::Store,
        &["rev-parse", "--show-ref-format"],
        b"",
    );
    assert_eq!(format, "files\n");
    let blob = ask(
        &mut host,
        Repo::Store,
        &["hash-object", "-w", "--stdin"],
        b"x",
    );
    let update = ["update-ref", "refs/register/x", blob.trim_end()];
    ask(&mut host, Repo::Store, &update, b"");

    let mut host = host_with(&code, &[("GIT_TRACE", &trace)]);
    host.discover().unwrap();
    fs::remove_file(&trace).unwrap();
    ask(&mut host, Repo::Store, &["rev-parse", "--git-dir"], b"");
    assert!(!fs::exists(&trace).unwrap());
}

// REQ-PRIV-001: an object that a partial clone left out is reported as missing, not fetched.
#[test]
fn no_command_fetches_what_a_partial_clone_left_out() {
    let (dir, code) = with_repository();
    git(&code, &["config", "uploadpack.allowFilter", "true"]);
    git(&code, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
    let partial = dir.at("partial");
    let source = format!("file://{code}");
    let clone = ["clone", "-q", "--no-checkout", "--filter=blob:none"];
    git("/", &[&clone[..], &[&source, &partial]].concat());

    let before = Footprint::of(&partial);
    let mut host = host(&partial);
    host.ensure_store().unwrap();
    assert_ne!(
        status(&mut host, Repo::Code, &["cat-file", "-e", "HEAD:file"]),
        0
    );
    assert_eq!(Footprint::of(&partial), before);
    // Git without the rule does fetch it.
    git(&partial, &["cat-file", "-e", "HEAD:file"]);
    assert_ne!(Footprint::of(&partial), before);
}

// REQ-NFR-009: a replacement in the code repository must not change what is recorded about a commit.
#[test]
fn replacements_are_not_followed() {
    let (_dir, code) = with_repository();
    let ids = git(&code, &["rev-parse", "HEAD", "HEAD~1"]);
    let (head, parent) = ids.trim_end().split_once('\n').unwrap();
    git(&code, &["replace", head, parent]);
    let mut host = host_with(&code, &[("GIT_NO_REPLACE_OBJECTS", "0")]);
    let show = ["cat-file", "commit", head];
    let commit = ask(&mut host, Repo::Code, &show, b"");
    assert!(commit.ends_with("\n\ntwo\n"), "{commit}");
    assert!(git(&code, &show).ends_with("\n\none\n"));
}

// REQ-PRIV-001, REQ-CAPTURE-008: nothing that runs behind a user's back may stop for a question.
#[test]
fn a_background_host_never_asks_and_every_host_forbids_fetching() {
    let (dir, code) = with_repository();
    let path = format!("{}:{}", print_env(&dir), std::env::var("PATH").unwrap());
    for (mode, asks) in [(Mode::Foreground, true), (Mode::Background, false)] {
        let mut env = plain_env(Path::new("/dev/null"));
        env.retain(|(name, _)| name != "PATH");
        env.push(("PATH".into(), path.clone().into()));
        let mut host = RealHost::new(code.clone().into(), env, "/bin/sh".into(), mode);
        host.ensure_store().unwrap();
        for repo in [Repo::Code, Repo::Store] {
            let seen = environment_of(&mut host, repo);
            let has = |line: &str| seen.iter().any(|seen| seen == line);
            assert!(has("GIT_GRAFT_FILE=/dev/null"));
            assert!(has("GIT_NO_LAZY_FETCH=1") && has("GIT_NO_REPLACE_OBJECTS=1"));
            assert_eq!(has("GIT_TERMINAL_PROMPT=0"), !asks, "{mode:?} {repo:?}");
            if repo == Repo::Store {
                assert!(has("GIT_CONFIG_NOSYSTEM=1") && has("GIT_CONFIG_GLOBAL=/dev/null"));
            }
        }
    }
}

// REQ-STORE-003
#[test]
fn a_store_command_without_a_store_says_what_to_do() {
    let (_dir, code) = with_repository();
    let error = host(&code)
        .git(Repo::Store, &["rev-parse"], b"")
        .unwrap_err();
    assert_eq!(error, HostError::NoStore);
    assert!(error.to_string().contains("git register init"));
}

// REQ-STORE-003: a status is an answer.
#[test]
fn a_status_other_than_zero_is_an_answer() {
    let (dir, code) = with_repository();
    let bare = dir.at("bare");
    make_repository(&dir.at("other"), "sha256");
    git(&code, &["clone", "-q", "--bare", ".", &bare]);
    for place in [code, bare, dir.at("other")] {
        let mut host = host(&place);
        let missing = ["rev-parse", "-q", "--verify", "refs/heads/none"];
        assert_eq!(status(&mut host, Repo::Code, &missing), 1);
        assert_eq!(
            status(
                &mut host,
                Repo::Code,
                &["rev-parse", "-q", "--verify", "side"]
            ),
            0
        );
    }
}

// REQ-INST-001, REQ-STORE-004: the one thing that is written to the repository of the user is these four sections.
#[test]
fn the_configuration_takes_the_hooks_of_gitregister_and_nothing_else() {
    let (_dir, code) = with_repository();
    let config = format!("{code}/.git/config");
    let before = fs::read(&config).unwrap();
    let mut host = host(&code);
    let mut fake = FakeHost::new();
    let section = "hook.gitregister-post-commit";
    let refused: [&[&str]; 20] = [
        &["config", "--local", "core.hooksPath", "x"],
        &[
            "config",
            "--local",
            "hook.gitregister-post-commit.enabled",
            "false",
        ],
        &["config", "--local", "hook.gitregister-probe.command", "x"],
        &["config", "--local", "hook.other.command", "x"],
        &[
            "config",
            "--local",
            "hook.gitregister-post-commit.x.command",
            "x",
        ],
        &["config", "--local", "hook.gitregister-post-commit.command"],
        &[
            "config",
            "--local",
            "hook.gitregister-post-commit.command",
            "--unset",
        ],
        &[
            "config",
            "--global",
            "hook.gitregister-post-commit.command",
            "x",
        ],
        &["config", "hook.gitregister-post-commit.command", "x"],
        &["config", "--local", "--remove-section", "core"],
        &["config", "--local", "--remove-section", "hook.other"],
        &["config", "--global", "--remove-section", section],
        &["config", "--local", "--unset-all", "core.bare"],
        &["config", "--local", "--unset-all", "hook.other.event"],
        &["config", "--local", "--unset-all", section],
        &[
            "config",
            "--local",
            "--unset-all",
            "hook.gitregister-post-commit.note",
        ],
        &[
            "config",
            "--global",
            "--unset-all",
            "hook.gitregister-post-commit.event",
        ],
        &[
            "config",
            "--local",
            "--unset",
            "hook.gitregister-post-commit.event",
        ],
        &[
            "-c",
            "hook.gitregister-probe.event=post-commit",
            "-c",
            "hook.gitregister-probe.command=true",
            "hook",
            "run",
            "post-commit",
        ],
        &["hook", "list", "post-commit"],
    ];
    for args in refused {
        let command = args[0].to_string();
        let refusal = Err(HostError::NotReading { command });
        assert_eq!(host.git(Repo::Code, args, b""), refusal, "{args:?}");
        assert_eq!(fake.git(Repo::Code, args, b""), refusal, "{args:?}");
    }
    assert_eq!(fs::read(&config).unwrap(), before);

    for (name, value) in [("command", "a \"b\" \\ ; # c"), ("event", "post-commit")] {
        let key = format!("{section}.{name}");
        let args = ["config", "--local", &key, value];
        assert_eq!(status(&mut host, Repo::Code, &args), 0);
        let read = ask(&mut host, Repo::Code, &["config", "--get", &key], b"");
        assert_eq!(read, format!("{value}\n"));
    }
    let remove = ["config", "--local", "--remove-section", section];
    assert_eq!(status(&mut host, Repo::Code, &remove), 0);
    assert_eq!(fs::read(&config).unwrap(), before);
    // Key by key, as in a section where somebody has another key.
    for name in ["command", "event"] {
        let key = format!("{section}.{name}");
        assert_eq!(
            status(&mut host, Repo::Code, &["config", "--local", &key, "x"]),
            0
        );
        let unset = ["config", "--local", "--unset-all", &key];
        assert_eq!(status(&mut host, Repo::Code, &unset), 0);
        // Git says with this status that the key is not there.
        assert_eq!(status(&mut host, Repo::Code, &unset), 5);
    }
    let enabled = format!("{section}.enabled");
    let unset = ["config", "--local", "--unset-all", &enabled];
    assert_eq!(status(&mut host, Repo::Code, &unset), 5);
    assert_eq!(fs::read(&config).unwrap(), before);
    // This Git runs configured hooks, and says so without running one.
    let listed = ask(&mut host, Repo::Code, &HOOK_PROBE, b"");
    assert_eq!(listed, "gitregister-probe\n");
    assert_eq!(fs::read(&config).unwrap(), before);
}

// REQ-NFR-004, REQ-STORE-004: only the drain omits subjects, with the same command and argument checks.
#[test]
fn the_reflog_for_the_drain_keeps_no_subjects() {
    let (dir, code) = with_repository();
    let message = dir.at("message");
    fs::write(&message, "x".repeat(3 << 20)).unwrap();
    git(&code, &["commit", "-q", "--allow-empty", "-F", &message]);
    let mut machine = host(&code);
    let full = git(&code, &["log", "-g", "-1", "--format=%H %gs", "HEAD"]);
    assert!(full.len() > 3 << 20);
    let (action, _) = full.split_once(": ").unwrap();
    let output = machine.reflog_actions("HEAD", 1).unwrap();
    assert_eq!(output.status, 0);
    assert_eq!(output.stdout, format!("{action}: \n").as_bytes());
    assert!(machine.reflog_actions("HEAD", 10_001).is_err());
    assert!(machine.reflog_actions("--show-signature", 1).is_err());
}

// REQ-STORE-004 (ARCHITECTURE section 7.1): `log` reads the messages of the reflog of a `HEAD`, in two forms. Whatever else is
// asked of it is refused.
#[test]
fn log_runs_only_to_read_the_reflog_of_a_head() {
    let (dir, code) = with_repository();
    let linked = dir.at("linked");
    git(&code, &["worktree", "add", "-q", "--detach", &linked]);
    git(
        &linked,
        &["commit", "-q", "--allow-empty", "-m", "in the linked one"],
    );
    let mut host = host(&code);
    let mut fake = FakeHost::new();

    let formats = ["--format=%H %gs", "--format=%H %ct %gs"];
    let form = |format: &'static str, count: &'static str, head: &'static str| {
        [
            "log",
            "-g",
            "--no-show-signature",
            "--no-mailmap",
            "-s",
            format,
            count,
            head,
            "--",
        ]
    };
    let count = "--max-count=10000";
    let of_linked = "worktrees/linked/HEAD";
    for (at, head) in [
        (&code, "HEAD"),
        (&code, "main-worktree/HEAD"),
        (&linked, of_linked),
    ] {
        for format in formats {
            let expected = git(at, &["log", "-g", format, "HEAD"]);
            assert!(!expected.is_empty());
            let printed = ask(&mut host, Repo::Code, &form(format, count, head), b"");
            assert_eq!(printed, expected);
            let first = form(format, "--max-count=1", head);
            let one = ask(&mut host, Repo::Code, &first, b"");
            assert_eq!(one.lines().next(), expected.lines().next());
            assert_eq!(one.lines().count(), 1);
        }
    }
    // A bare repository keeps no reflog, which is no failure.
    let bare = dir.at("bare");
    git(&code, &["clone", "-q", "--bare", ".", &bare]);
    for head in ["HEAD", "main-worktree/HEAD"] {
        let mut host = crate::host(&bare);
        assert_eq!(
            ask(&mut host, Repo::Code, &form(formats[1], count, head), b""),
            ""
        );
    }
    // The answer for a worktree that is not there is a status.
    assert_eq!(
        status(
            &mut host,
            Repo::Code,
            &form(formats[1], count, "worktrees/none/HEAD")
        ),
        128
    );

    let before = Footprint::of(&code);
    let mut refused: Vec<Vec<&str>> = Vec::new();
    let good = form(formats[0], count, "HEAD");
    // Each word left out, twice, or in another place.
    for at in 0..good.len() {
        let mut without = good.to_vec();
        without.remove(at);
        let mut twice = good.to_vec();
        twice.insert(at, good[at]);
        refused.extend([without, twice]);
        if at > 0 {
            let mut moved = good.to_vec();
            moved.swap(at - 1, at);
            refused.push(moved);
        }
    }
    // One more word anywhere: an option, a path, another ref.
    for more in [
        "-p",
        "--ext-diff",
        "--textconv",
        "--output=x",
        "--show-signature",
        "--mailmap",
        "file",
        "main",
    ] {
        for at in 0..=good.len() {
            let mut longer = good.to_vec();
            longer.insert(at, more);
            refused.push(longer);
        }
    }
    let changes: &[(usize, &[&str])] = &[
        (2, &["--show-signature"]),
        (3, &["--mailmap", "--use-mailmap"]),
        (4, &["-p", "--patch"]),
        (
            5,
            &[
                "--format=%H",
                "--format=%H %ct",
                "--format=%H %at %gs",
                "--format=%H  %ct %gs",
                "--format=%H %ct %gs ",
                "--format=%H %ct %gs%n%G?",
                "--format=%H %gs%n%G?",
                "--format=%H %gs ",
                "--pretty=%H %gs",
                "--format=raw",
            ],
        ),
        (
            6,
            &[
                "--max-count=",
                "--max-count=-1",
                "--max-count=+1",
                "--max-count=x",
                "--max-count=1 ",
                "--max-count=10001",
                "--max-count=99999999999999999999",
                "-n1",
            ],
        ),
        (
            7,
            &[
                "main",
                "refs/heads/main",
                "refs/heads/HEAD",
                "refs/stash",
                "ORIG_HEAD",
                "HEAD~1",
                "HEAD@{1}",
                "^HEAD",
                "--all",
                "",
                "/HEAD",
                "worktrees/HEAD",
                "worktrees//HEAD",
                "worktrees/linked",
                "worktrees/linked/ORIG_HEAD",
                "worktrees/linked/HEAD~1",
                "worktrees/a/b/HEAD",
                "worktrees/../HEAD",
                "worktrees/a..b/HEAD",
                "worktrees/a@{1}/HEAD",
                "worktrees/a^/HEAD",
                "worktrees/a:b/HEAD",
                "worktrees/a b/HEAD",
                "worktrees/a\n/HEAD",
                "main-worktree/main",
                "x/HEAD",
            ],
        ),
        (8, &["file"]),
    ];
    for (at, words) in changes {
        for word in *words {
            let mut changed = good.to_vec();
            changed[*at] = word;
            refused.push(changed);
        }
    }
    for args in &refused {
        let command = args.first().copied().unwrap_or_default().to_string();
        let refusal = Err(HostError::NotReading { command });
        // Without the first word it is no `log` any more, and `-g` is no command.
        assert_eq!(host.git(Repo::Code, args, b""), refusal, "{args:?}");
        assert_eq!(fake.git(Repo::Code, args, b""), refusal, "{args:?}");
    }
    assert_eq!(Footprint::of(&code), before);
}

// REQ-STORE-004, REQ-NFR-005 (ARCHITECTURE section 7.1): `log` is a command for people, whose configuration can make it run
// programs, print other things and wait for a pipe. In this form it does none of that.
#[test]
fn no_configuration_changes_what_log_does() {
    let (dir, code) = with_repository();
    git(&code, &["commit", "-q", "--allow-empty", "-m", "one"]);
    let formats = ["--format=%H %gs", "--format=%H %ct %gs"];
    let expected = formats.map(|format| git(&code, &["log", "-g", format, "HEAD"]));
    // A signature, which only `gpg.program` could say something about.
    git(&code, &["update-ref", "HEAD", &signed(&code)]);
    fs::write(format!("{code}/.git/info/attributes"), "* diff=x\n").unwrap();
    let before = Footprint::of(&code);
    let config = format!("{code}/.git/config");
    let own = fs::read(&config).unwrap();
    let ran = dir.at("ran");
    let pipe = dir.at("pipe");
    let made = host("/").run("mkfifo", &[&pipe], b"").unwrap();
    assert_eq!(made.status, 0);
    let program = dir.at("program");
    let body = format!("#!/bin/sh\necho \"$0 $*\" >>'{ran}'\ncat\n");
    put_program(&program, body, 0o755);
    let programs = [
        "gpg.program",
        "gpg.ssh.program",
        "core.pager",
        "pager.log",
        "diff.external",
        "diff.x.textconv",
        "diff.x.command",
        "core.fsmonitor",
        "core.sshCommand",
        "core.editor",
        "credential.helper",
        "log.showSignature.x",
    ];
    for key in programs {
        git(&code, &["config", key, &program]);
    }
    git(&code, &["config", "alias.log", &format!("!{program}")]);
    for (key, value) in [
        ("log.showSignature", "true"),
        ("log.decorate", "full"),
        ("log.diffMerges", "separate"),
        ("log.follow", "true"),
        ("log.showRoot", "true"),
        ("log.date", "relative"),
        ("log.mailmap", "true"),
        ("log.excludeDecoration", "x"),
        ("log.abbrevCommit", "true"),
        ("format.pretty", "%G? %GS %an"),
        ("format.notes", "true"),
        ("notes.displayRef", "*"),
        ("color.ui", "always"),
        ("i18n.logOutputEncoding", "ISO-8859-1"),
        ("mailmap.file", &pipe),
    ] {
        git(&code, &["config", key, value]);
    }
    let (sender, printed) = mpsc::channel();
    let place = code.clone();
    let asked = std::thread::spawn(move || {
        let printed = formats.map(|format| {
            let form = [
                "log",
                "-g",
                "--no-show-signature",
                "--no-mailmap",
                "-s",
                format,
                "--max-count=10000",
                "HEAD",
                "--",
            ];
            ask(&mut host(&place), Repo::Code, &form, b"")
        });
        sender.send(printed).unwrap();
    });
    let printed = printed.recv_timeout(Duration::from_secs(60));
    if printed == Err(RecvTimeoutError::Timeout) {
        // Whoever reads the pipe comes to its end then, so that no Git is left behind. Each of the two opens it.
        while !asked.is_finished() {
            drop(fs::OpenOptions::new().write(true).open(&pipe));
        }
    }
    asked.join().unwrap();
    let printed = printed.expect("git waited for the pipe");
    let head = git(&code, &["rev-parse", "HEAD"]);
    let head = head.trim_end();
    let first = [format!("{head} "), format!("{head} 1700000000 ")];
    for ((printed, first), expected) in printed.iter().zip(first).zip(expected) {
        assert_eq!(printed.split_once('\n'), Some((&first[..], &expected[..])));
    }
    assert!(!fs::exists(&ran).unwrap(), "{:?}", fs::read_to_string(&ran));
    // Without the option the same configuration does run a program, so this would show it.
    git(
        &code,
        &["log", "-g", "--no-mailmap", "-s", "--format=%G?", "HEAD"],
    );
    assert!(fs::exists(&ran).unwrap());
    fs::write(&config, own).unwrap();
    assert_eq!(Footprint::of(&code), before);
}

/// A commit with a signature that is none.
fn signed(code: &str) -> String {
    let tree = git(code, &["rev-parse", "HEAD^{tree}"]);
    let text = format!(
        "tree {}\nauthor A <a@x> 1700000000 +0000\ncommitter A <a@x> 1700000000 +0000\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n x\n -----END PGP SIGNATURE-----\n\nsigned\n",
        tree.trim_end()
    );
    let path = format!("{code}/.git/signed");
    fs::write(&path, text).unwrap();
    let id = git(code, &["hash-object", "-t", "commit", "-w", &path]);
    fs::remove_file(path).unwrap();
    id.trim_end().to_string()
}

// REQ-STORE-004: the list is closed. A new command needs a look at what it can write, and a change here.
#[test]
fn only_commands_that_read_run_on_the_code_repository() {
    assert_eq!(
        CODE_COMMANDS,
        [
            "cat-file",
            "config",
            "diff-tree",
            "for-each-ref",
            "ls-tree",
            "merge-base",
            "patch-id",
            "rev-list",
            "rev-parse"
        ]
    );
    assert_eq!(
        CONFIG_READS,
        [
            "--get",
            "--get-all",
            "--get-regexp",
            "--get-urlmatch",
            "--list"
        ]
    );

    let (_dir, code) = with_repository();
    let before = Footprint::of(&code);
    let mut host = host(&code);
    let mut fake = FakeHost::new();
    let refused: [&[&str]; 26] = [
        &[],
        &["update-ref", "refs/heads/x", "HEAD"],
        &["fast-import"],
        &["hash-object", "-w", "--stdin"],
        &["fetch"],
        &["push"],
        &["log"],
        &["gc"],
        // No option before the subcommand, where an alias could be given a name.
        &["-c", "alias.rev-parse=!touch x", "rev-parse"],
        &["--git-dir=x", "rev-parse"],
        &["config"],
        &["config", "user.name", "x"],
        &["config", "user.name", "x", "--get"],
        &["config", "--add", "user.name", "x"],
        &["config", "--unset", "core.bare"],
        &["config", "set", "user.name", "x"],
        &["diff-tree", "--output=written", "HEAD"],
        &["rev-list", "--output", "written", "HEAD"],
        // These run programs that the configuration names. `cat-file` also takes the start of an option.
        &["cat-file", "--textconv", "HEAD:file"],
        &["cat-file", "--textconv", "--batch"],
        &["cat-file", "--text", "HEAD:file"],
        &["cat-file", "--filters", "--path=file", "HEAD:file"],
        &["cat-file", "--filters", "--batch"],
        &["diff-tree", "-p", "--textconv", "HEAD~1", "HEAD"],
        &["diff-tree", "-p", "--ext-diff", "HEAD~1", "HEAD"],
        &["rev-list", "--ext-diff", "HEAD"],
    ];
    for args in refused {
        let command = args.first().copied().unwrap_or_default().to_string();
        let refusal = Err(HostError::NotReading { command });
        assert_eq!(host.git(Repo::Code, args, b""), refusal, "{args:?}");
        assert_eq!(fake.git(Repo::Code, args, b""), refusal, "{args:?}");
    }
    assert_eq!(fake.unexpected().len(), refused.len());
    // A second action beside one that reads is refused by Git.
    let both = ["config", "--get", "--add", "user.name", "x"];
    assert_ne!(status(&mut host, Repo::Code, &both), 0);
    assert_eq!(Footprint::of(&code), before);

    // Each of the refused options would do it, in this Git and in whatever command it stands.
    for command in CODE_COMMANDS {
        for option in ["--textconv", "--ext-diff", "--filters"] {
            let answer = fake.git(Repo::Code, &[command, "HEAD", option], b"");
            let command = command.to_string();
            assert_eq!(answer, Err(HostError::NotReading { command }), "{option}");
        }
    }

    // Each of the others does run.
    let tree = "HEAD^{tree}";
    let accepted: [&[&str]; 13] = [
        &["cat-file", "-e", "HEAD"],
        &["cat-file", "--batch-check", "--buffer"],
        &["diff-tree", "-p", "--text", "HEAD~1", "HEAD"],
        &["config", "--get", "core.bare"],
        &["config", "--get-all", "-z", "core.bare"],
        &["config", "--get-regexp", "core"],
        &["config", "--list", "-z"],
        &["diff-tree", "HEAD~1", "HEAD"],
        &["for-each-ref"],
        &["ls-tree", "-z", tree],
        &["merge-base", "HEAD", "side"],
        &["patch-id", "--stable"],
        &["rev-list", "HEAD"],
    ];
    for args in accepted {
        assert_eq!(status(&mut host, Repo::Code, args), 0, "{args:?}");
    }
    assert_eq!(Footprint::of(&code), before);
}

// REQ-SYNC-001, REQ-STORE-004: of what gitregister does with a remote, three keys can be written, each to its own values.
#[test]
fn the_configuration_takes_what_is_done_with_a_remote() {
    let (_dir, code) = with_repository();
    let config = format!("{code}/.git/config");
    let before = fs::read(&config).unwrap();
    let mut host = host(&code);
    let mut fake = FakeHost::new();
    let set = |key: &'static str, value: &'static str| ["config", "--local", key, value];
    let refused = [
        set("register.origin.auto", "true"),
        set("register.origin.share", "most"),
        set("register.origin.share", ""),
        set("register.origin.share", "--unset"),
        set("register.origin.fetch", "yes"),
        set("register.origin.commits", "a b"),
        set("register.origin.commits", "--unset"),
        set("register.origin.commits", "-x"),
        set("register.origin.Share", "all"),
        set("register.share", "all"),
        set("register..share", "all"),
        set("register.a b.share", "all"),
        set("register.a/b.share", "all"),
        set("register.a\n.share", "all"),
        set("remote.origin.fetch", "true"),
        set("registers.origin.share", "all"),
        ["config", "--global", "register.origin.share", "all"],
        ["config", "--add", "register.origin.share", "all"],
        ["config", "--local", "--unset-all", "register.origin.share"],
    ];
    let shorter: [&[&str]; 3] = [
        &["config", "register.origin.share", "all"],
        &["config", "--local", "register.origin.share"],
        &["config", "--local", "register.origin.share", "all", "none"],
    ];
    let refused = refused.iter().map(<[&str; 4]>::as_slice);
    for args in refused.chain(shorter) {
        let command = args[0].to_string();
        let refusal = Err(HostError::NotReading { command });
        assert_eq!(host.git(Repo::Code, args, b""), refusal, "{args:?}");
        assert_eq!(fake.git(Repo::Code, args, b""), refusal, "{args:?}");
    }
    assert_eq!(fs::read(&config).unwrap(), before);

    for (key, value) in [
        ("register.origin.share", "none"),
        ("register.origin.share", "ledger"),
        ("register.origin.share", "all"),
        ("register.origin.fetch", "false"),
        ("register.origin.fetch", "true"),
        ("register.origin.commits", "code.v2_x-y"),
        // The dots belong to the name.
        ("register.a.share.b.share", "all"),
    ] {
        assert_eq!(status(&mut host, Repo::Code, &set(key, value)), 0);
        let read = ask(&mut host, Repo::Code, &["config", "--get", key], b"");
        assert_eq!(read, format!("{value}\n"));
    }
}

/// The form of `blame` that runs, up to what is free in it.
const BLAME: [&str; 9] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "mailmap.file=",
    "-c",
    "mailmap.blob=",
    "blame",
    "--porcelain",
    "--no-textconv",
];

// REQ-STORE-004, ARCHITECTURE section 7.1: `blame` runs in one form, and the list of missing objects in another. Any other
// one could write, start a program, or wait.
#[test]
fn a_blame_and_the_list_of_what_it_lacks_run_in_one_form() {
    for format in ["sha1", "sha256"] {
        let dir = TempDir::new();
        let code = dir.at("code");
        make_repository(&code, format);
        let before = Footprint::of(&code);
        let (mut host, mut fake) = (host(&code), FakeHost::new());
        let head = git(&code, &["rev-parse", "HEAD"]);
        let head = head.trim();
        let accepted: [&[&str]; 6] = [
            &["--", "file"],
            &["-L", "1,1", "--", "file"],
            &["-L", "1,1", "-L", "1,2", "--", "file"],
            &[head, "--", "file"],
            &["-L", "1,1", head, "--", "file"],
            &[head, "--", "--output=x"],
        ];
        for rest in accepted {
            let args = [&BLAME[..], rest].concat();
            let status = status(&mut host, Repo::Code, &args);
            let is_there = rest.last() == Some(&"file");
            assert_eq!(status == 0, is_there, "{args:?} {status}");
            // The fake one has no answer for it, and takes it.
            let answer = fake.git(Repo::Code, &args, b"");
            assert!(!matches!(answer, Err(HostError::NotReading { .. })));
        }
        let list = ["rev-list", "--objects", "--missing=print", head, "--"];
        let list = [&list[..], &["file"]].concat();
        let listed = ask(&mut host, Repo::Code, &list, b"");
        assert!(listed.starts_with(head) && listed.contains(" file\n"));

        let (short, large) = (&head[..12], head.to_ascii_uppercase());
        let mut refused: Vec<Vec<&str>> = Vec::new();
        for rest in [
            &["file"][..],
            &["--"],
            &["--", "file", "staged"],
            &["HEAD", "--", "file"],
            &[short, "--", "file"],
            &[&large, "--", "file"],
            &["--all", "--", "file"],
            &["^", head, "--", "file"],
            &[head, head, "--", "file"],
            &["--", "file", head],
            &[head, "-L", "1,1", "--", "file"],
            &["-L", "--", "file"],
            &["-L", "1", "--", "file"],
            &["-L", "1,", "--", "file"],
            &["-L", ",1", "--", "file"],
            &["-L", "1,1,1", "--", "file"],
            &["-L", "1,+1", "--", "file"],
            &["-L", "/x/,1", "--", "file"],
            &["-L", ":main:file", "--", "file"],
            &["-L", "1,\u{661}", "--", "file"],
            &["-L1,1", "--", "file"],
            &["--textconv", "--", "file"],
            &["--contents", "file", "--", "file"],
            &["--contents=file", "--", "file"],
            &["-S", "file", "--", "file"],
            &["--ignore-revs-file=x", "--", "file"],
            &["-w", "--", "file"],
        ] {
            refused.push([&BLAME[..], rest].concat());
        }
        // Without one of its fixed words, with another value, or in another order.
        for at in 0..BLAME.len() {
            let mut args = [&BLAME[..], &["--", "file"]].concat();
            args.remove(at);
            refused.push(args);
        }
        for (at, word) in [
            (1, "core.fsmonitor=true"),
            (1, "alias.blame=!touch x"),
            (3, "mailmap.file=x"),
            (5, "mailmap.blob=x"),
            (6, "annotate"),
            (7, "--line-porcelain"),
            (8, "--textconv"),
        ] {
            let mut args = [&BLAME[..], &["--", "file"]].concat();
            args[at] = word;
            refused.push(args);
        }
        let more = ["-c", "core.pager=x"];
        refused.push([&more, &BLAME[..], &["--", "file"]].concat());
        refused.push(vec!["blame", "--porcelain", "--no-textconv", "--", "file"]);
        refused.push(vec!["blame", "file"]);
        for list in [
            &["rev-list", "--objects", head][..],
            &["rev-list", "--objects", "--missing=print", head],
            &["rev-list", "--objects", "--missing=print", head, "--"],
            &[
                "rev-list",
                "--objects",
                "--missing=print",
                "HEAD",
                "--",
                "file",
            ],
            &[
                "rev-list",
                "--objects",
                "--missing=print",
                short,
                "--",
                "file",
            ],
            &[
                "rev-list",
                "--missing=print",
                "--objects",
                head,
                "--",
                "file",
            ],
            &[
                "rev-list",
                "--objects",
                "--missing=allow-any",
                head,
                "--",
                "file",
            ],
            &[
                "rev-list",
                "--objects",
                "--missing=print",
                head,
                "--",
                "file",
                "x",
            ],
            &[
                "rev-list",
                "--objects",
                "--missing=print",
                "--all",
                "--",
                "file",
            ],
            &[
                "rev-list",
                "--objects-edge",
                "--missing=print",
                head,
                "--",
                "file",
            ],
            &["rev-list", "--objects-edge-aggressive", head],
            &["rev-list", "--stdin", "--objects"],
        ] {
            refused.push(list.to_vec());
        }
        for args in refused {
            let command = args[0].to_string();
            let refusal = Err(HostError::NotReading { command });
            assert_eq!(host.git(Repo::Code, &args, b""), refusal, "{args:?}");
            assert_eq!(fake.git(Repo::Code, &args, b""), refusal, "{args:?}");
        }
        assert_eq!(Footprint::of(&code), before);
    }
}

/// Which files each commit on standard input changes.
const CHANGED_FILES: [&str; 9] = [
    "-c",
    "core.fsmonitor=false",
    "diff-tree",
    "--stdin",
    "--root",
    "-r",
    "-z",
    "--no-renames",
    "--ignore-submodules=none",
];

/// The patch of each of them.
const PATCHES: [&str; 14] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "diff.suppressBlankEmpty=false",
    "diff-tree",
    "--stdin",
    "--root",
    "-r",
    "-p",
    "--no-ext-diff",
    "--no-textconv",
    "--no-renames",
    "--full-index",
    "--ignore-submodules=none",
];

/// Which files and directories of the top directory each commit on standard input changes.
const TOP_PATHS: [&str; 9] = [
    "-c",
    "core.fsmonitor=false",
    "diff-tree",
    "--stdin",
    "--root",
    "-z",
    "--name-status",
    "--no-renames",
    "--ignore-submodules=none",
];

/// The lines that each of them adds, asked of the store.
const ADDED_LINES: [&str; 23] = [
    "-c",
    "core.attributesFile=/dev/null",
    "-c",
    "attr.tree=",
    "diff-tree",
    "--stdin",
    "--root",
    "-r",
    "-p",
    "--unified=0",
    "--inter-hunk-context=0",
    "--find-renames=50%",
    "-l1000",
    "--diff-algorithm=myers",
    "--indent-heuristic",
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--no-relative",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--submodule=short",
    "--ignore-submodules=none",
];

// REQ-STORE-004, REQ-LINEAGE-003, REQ-QUERY-008, ARCHITECTURE section 7.1: the calls that `resolve` and `stats`
// read the changes of commits with run as they are written there. Any other could start a program, or give patches
// that depend on the settings of the user.
#[test]
fn the_changes_of_many_commits_are_listed_in_three_forms() {
    for format in ["sha1", "sha256"] {
        let dir = TempDir::new();
        let code = dir.at("code");
        make_repository(&code, format);
        // Programs that Git would run for a change, for the index, and for the text of a file.
        let program = dir.at("program");
        let ran = put_hook(&program);
        git(&code, &["config", "core.fsmonitor", &program]);
        git(&code, &["config", "diff.external", &program]);
        git(&code, &["config", "diff.x.textconv", &program]);
        fs::write(format!("{code}/.git/info/attributes"), "* diff=x\n").unwrap();
        let head = git(&code, &["rev-parse", "HEAD"]);
        let before = Footprint::of(&code);
        let (mut host, mut fake) = (host(&code), FakeHost::new());
        // The commands of the test ran it.
        let _ = fs::remove_file(&ran);
        let files = ask(&mut host, Repo::Code, &CHANGED_FILES, head.as_bytes());
        assert!(files.starts_with(&format!("{}\0:", head.trim())), "{files}");
        let patches = ask(&mut host, Repo::Code, &PATCHES, head.as_bytes());
        assert!(patches.starts_with(&head) && patches.contains("\ndiff --git a/"));
        let top = ask(&mut host, Repo::Code, &TOP_PATHS, head.as_bytes());
        assert!(top.starts_with(&format!("{}\0M\0", head.trim())), "{top}");
        assert!(!Path::new(&ran).exists(), "a program ran");
        for form in [&CHANGED_FILES[..], &PATCHES, &TOP_PATHS] {
            // The fake one has no answer for it, and takes it.
            let answer = fake.git(Repo::Code, form, b"");
            assert!(!matches!(answer, Err(HostError::NotReading { .. })));
        }

        let mut refused: Vec<Vec<&str>> = Vec::new();
        for form in [&CHANGED_FILES[..], &PATCHES, &TOP_PATHS] {
            // Without one of its words, with one more, with another value, or in another order.
            for at in 0..form.len() {
                let mut args = form.to_vec();
                args.remove(at);
                refused.push(args);
            }
            for more in ["HEAD", "--", "--textconv", "--ext-diff", "--output=x", "-m"] {
                refused.push([form, &[more]].concat());
            }
            refused.push([&["-c", "diff.external=x"], form].concat());
            let mut on = form.to_vec();
            on[1] = "core.fsmonitor=true";
            refused.push(on);
            let mut other = form.to_vec();
            other.swap(form.len() - 1, form.len() - 2);
            refused.push(other);
            let mut hidden = form.to_vec();
            hidden[form.len() - 1] = "--ignore-submodules=all";
            refused.push(hidden);
        }
        // Without its settings.
        refused.push(CHANGED_FILES[2..].to_vec());
        refused.push(PATCHES[2..].to_vec());
        refused.push(TOP_PATHS[2..].to_vec());
        // It is for the store, where no attribute of this repository is read.
        refused.push(ADDED_LINES.to_vec());
        refused.push(PATCHES[4..].to_vec());
        refused.push(vec!["diff-tree", "--stdin", "-p"]);
        for args in refused {
            let command = args.first().copied().unwrap_or_default().to_string();
            let refusal = Err(HostError::NotReading { command });
            assert_eq!(host.git(Repo::Code, &args, b""), refusal, "{args:?}");
            assert_eq!(fake.git(Repo::Code, &args, b""), refusal, "{args:?}");
        }
        assert_eq!(Footprint::of(&code), before);
    }
}

// REQ-STORE-004, REQ-QUERY-007, DECISIONS D97, ARCHITECTURE section 7.1: the lines that commits add are asked of the store, which sees
// the objects of the code repository for these exact arguments and for no others. No attribute and no program has a say.
#[test]
fn the_lines_of_commits_are_asked_of_the_store() {
    for format in ["sha1", "sha256"] {
        let dir = TempDir::new();
        let code = dir.at("code");
        make_repository(&code, format);
        let program = dir.at("program");
        let ran = put_hook(&program);
        git(&code, &["config", "core.fsmonitor", &program]);
        git(&code, &["config", "diff.external", &program]);
        git(&code, &["config", "diff.x.textconv", &program]);
        fs::write(format!("{code}/.git/info/attributes"), "* -diff diff=x\n").unwrap();
        let head = git(&code, &["rev-parse", "HEAD"]);
        let attributes = dir.at("attributes");
        fs::write(&attributes, "* -diff\n").unwrap();
        fs::create_dir_all(dir.at("home/.config/git")).unwrap();
        fs::copy(&attributes, dir.at("home/.config/git/attributes")).unwrap();
        let mut host = host_with(
            &code,
            &[
                ("HOME", &dir.at("home")),
                ("GIT_DIFF_OPTS", "-u3"),
                ("GIT_ATTR_SOURCE", "HEAD"),
                ("GIT_ATTR_NOSYSTEM", "0"),
            ],
        );
        host.ensure_store().unwrap();
        let before = Footprint::of(&code);
        let _ = fs::remove_file(&ran);
        let added = ask(&mut host, Repo::Store, &ADDED_LINES, head.as_bytes());
        assert!(
            added.starts_with(&head) && added.contains("\n@@ -"),
            "{added}"
        );
        assert!(!added.lines().any(|line| line.starts_with(' ')), "{added}");
        assert!(!Path::new(&ran).exists(), "a program ran");
        // Another form does not find the commit.
        for at in 0..ADDED_LINES.len() {
            let mut args = ADDED_LINES.to_vec();
            args.remove(at);
            let answer = host.git(Repo::Store, &args, head.as_bytes());
            let has_seen = answer.is_ok_and(|output| output.stdout.starts_with(head.as_bytes()));
            assert!(!has_seen, "{args:?}");
        }
        assert_eq!(Footprint::of(&code), before);
    }
}

// REQ-NFR-009, DECISIONS D97: variables of the user that change what a patch looks like, or which files a path means, do not
// reach Git.
#[test]
fn no_variable_changes_a_patch() {
    let (dir, code) = with_repository();
    let path = format!("{}:{}", print_env(&dir), std::env::var("PATH").unwrap());
    let given = [
        ("PATH", path.as_str()),
        ("GIT_DIFF_OPTS", "-u3"),
        ("GIT_ATTR_SOURCE", "HEAD"),
        ("GIT_ATTR_NOSYSTEM", "0"),
        ("GIT_LITERAL_PATHSPECS", "0"),
        ("GIT_GLOB_PATHSPECS", "1"),
        ("GIT_NOGLOB_PATHSPECS", "0"),
        ("GIT_ICASE_PATHSPECS", "1"),
    ];
    let mut host = host_with(&code, &given);
    host.ensure_store().unwrap();
    for repo in [Repo::Code, Repo::Store] {
        let seen = environment_of(&mut host, repo);
        let has = |name: &str| seen.iter().any(|line| line.starts_with(name));
        assert!(!has("GIT_DIFF_OPTS="), "{repo:?}");
        assert!(
            !seen.iter().any(|line| line.contains("PATHSPECS=")),
            "{repo:?}"
        );
        if repo == Repo::Store {
            assert!(!has("GIT_ATTR_SOURCE=") && has("GIT_ATTR_NOSYSTEM=1"));
        }
    }
}

// REQ-NFR-008: many large answers one after the other take the memory of one.
#[test]
fn an_answer_is_put_into_the_buffer_of_the_caller() {
    let (_dir, code) = with_repository();
    let mut host = host(&code);
    host.ensure_store().unwrap();
    let id = ask(&mut host, Repo::Code, &["rev-parse", "HEAD"], b"");
    let name = format!("{}\n", id.trim_end());
    let mut printed = Vec::with_capacity(1_000_000);
    printed.extend_from_slice(&[b'x'; 5_000]);
    let place = printed.as_ptr();
    for (repo, args, stdin) in [
        (Repo::Code, &["rev-list", "--stdin"][..], name.as_str()),
        (Repo::Code, &["cat-file", "--batch-check"], &name),
        (Repo::Store, &["for-each-ref"], ""),
        // One that fails has a status, and may have printed something.
        (Repo::Code, &["rev-list", "--stdin"], "no-such-name\n"),
    ] {
        let expected = host.git(repo, args, stdin.as_bytes()).unwrap();
        let status = host.git_into(repo, args, stdin.as_bytes(), &mut printed);
        assert_eq!((status, &printed), (Ok(expected.status), &expected.stdout));
        let is_kept = printed.as_ptr() == place && printed.capacity() == 1_000_000;
        assert!(is_kept, "{args:?}");
    }
    // The one that is kept open answers in memory of its own.
    let args = ["cat-file", "--batch-check", "--buffer"];
    let status = host.git_into(Repo::Store, &args, name.as_bytes(), &mut printed);
    let expected = host.git(Repo::Store, &args, name.as_bytes()).unwrap();
    assert_eq!((status, printed), (Ok(0), expected.stdout));
    // An answer that needs more room than there is.
    let mut printed = Vec::new();
    let args = ["rev-list", "HEAD"];
    let status = host.git_into(Repo::Code, &args, b"", &mut printed);
    assert_eq!(status, Ok(0));
    assert_eq!(printed, host.git(Repo::Code, &args, b"").unwrap().stdout);
    // The rules are those of every other command.
    let refused = host.git_into(Repo::Code, &["commit"], b"", &mut printed);
    assert_eq!(
        refused.unwrap_err(),
        host.git(Repo::Code, &["commit"], b"").unwrap_err()
    );
}

// REQ-NFR-008: the buffer of the caller has the same limit, however much room it has.
#[test]
fn an_answer_in_the_buffer_of_the_caller_has_a_limit() {
    let (dir, code) = with_repository();
    let body = format!(
        "case \" $* \" in *' rev-list '*) exec yes;; esac\nexec '{}' \"$@\"",
        real_git()
    );
    let path = format!(
        "{}:{}",
        fake_git(&dir, &body),
        std::env::var("PATH").unwrap()
    );
    let mut host = host_with(&code, &[("PATH", &path)]);
    let mut printed = Vec::with_capacity(300 * 1024 * 1024);
    let error = host.git_into(Repo::Code, &["rev-list", "HEAD"], b"", &mut printed);
    let (program, limit) = ("git".to_string(), MAX_OUTPUT_BYTES);
    assert_eq!(error, Err(HostError::OutputTooLarge { program, limit }));
    let status = host.git_into(Repo::Code, &["cat-file", "-t", "HEAD"], b"", &mut printed);
    assert_eq!((status, printed.as_slice()), (Ok(0), &b"commit\n"[..]));
}
