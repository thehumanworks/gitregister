//! `init`.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use register_host::fake::FakeHost;

use crate::machines::{fake, layout};
use crate::{Fixture, Footprint, TempDir, everything, git, make_repository, real, run_as, run_on};

// REQ-STORE-001, REQ-STORE-003: the store and the hooks of Git and nothing else, in both object formats; the second time
// nothing. The user has no directory of an agent here. What the hooks do is in `install`.
#[test]
fn init_creates_the_store_and_says_what_is_next() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::new(format);
        let without_hooks = |fixture: &Fixture| {
            let mut footprint = Footprint::of(&fixture.code);
            let ours = register_core::install::git::Hook::ALL
                .map(|hook| format!("{}/.git/hooks/{}", fixture.code, hook.name()));
            footprint
                .files
                .retain(|path, _| !ours.iter().any(|hook| path.as_path() == hook));
            footprint
        };
        let before = Footprint::of(&fixture.code);
        let ran = fixture.run(&["init"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let store = fixture.store();
        let agents = "Agent hooks, in your own files, which serve every repository of yours:\n  left         /dev/null/.claude/settings.json: /dev/null/.claude is not there; 'gitregister init --agent claude-code' creates it\n  left         /dev/null/.codex/hooks.json: /dev/null/.codex is not there; 'gitregister init --agent codex' creates it\n  left         /dev/null/.gemini/config/hooks.json: /dev/null/.gemini has none of its folders (antigravity-cli, antigravity, antigravity-ide); 'gitregister init --agent antigravity' creates it\n";
        let hooks = |done: &str| {
            let hooks = [
                "prepare-commit-msg",
                "post-commit",
                "post-rewrite",
                "pre-push",
            ];
            let line = |name| format!("  {done:<12} {}/.git/hooks/{name}\n", fixture.code);
            format!(
                "The hooks run /bin/sh, or if it is gone the gitregister on PATH.\nGit hooks, in files of their own:\n{}{agents}",
                hooks.map(line).concat()
            )
        };
        let rest = format!(
            "  path           {store}\n  object format  {format}\n{{hooks}}Next:\n  gitregister import <file>             record a session from its transcript\n  gitregister link <commit> <session>   say which commit it worked on\n  gitregister show <commit>             see the sessions of a commit\n"
        );
        assert_eq!(
            ran.out,
            format!("Created the register of this repository.\n{rest}")
                .replace("{hooks}", &hooks("created"))
        );
        let answer = git(
            &store,
            &["rev-parse", "--is-bare-repository", "--show-object-format"],
        );
        assert_eq!(answer, format!("true\n{format}\n"));
        assert_eq!(without_hooks(&fixture), before);

        let after = fixture.everything();
        let again = fixture.run(&["init"]);
        assert_eq!((again.status, again.err.as_str()), (0, ""));
        assert_eq!(
            again.out,
            format!("This repository has a register already.\n{rest}")
                .replace("{hooks}", &hooks("in place"))
        );
        assert_eq!(fixture.everything(), after);
    }
}

// REQ-STORE-003: bare repositories and linked worktrees.
#[test]
fn init_works_in_a_bare_repository_and_a_worktree() {
    let dir = TempDir::new();
    let (code, bare, tree) = (dir.at("code"), dir.at("bare.git"), dir.at("tree"));
    make_repository(&code, "sha1");
    git("/", &["clone", "-q", "--bare", &code, &bare]);
    let ran = run_on(&["init"], real(&bare));
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert!(ran.out.contains(&format!("{bare}/register/store.git\n")));

    git(&code, &["worktree", "add", "-q", &tree, "side"]);
    let ran = run_on(&["init"], real(&tree));
    assert!(
        ran.out
            .contains(&format!("{code}/.git/register/store.git\n")),
        "{}",
        ran.out
    );
    let ran = run_on(&["init"], real(&code));
    assert!(
        ran.out
            .starts_with("This repository has a register already.")
    );
}

// REQ-INST-005
#[test]
fn outside_a_repository_nothing_is_created() {
    let dir = TempDir::new();
    let ran = run_on(&["init"], real(dir.path()));
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    let path = dir.path().to_str().unwrap();
    assert!(
        ran.err
            .contains(&format!("\"{path}\" is not in a Git repository.")),
        "{}",
        ran.err
    );
    assert!(everything(path).is_empty());
}

// REQ-INST-005, REQ-STORE-001: a Git directory that cannot be written to.
#[test]
fn a_directory_that_cannot_be_written_is_named() {
    let fixture = Fixture::new("sha1");
    let common = fixture.layout().common_dir;
    let mode = |mode| fs::set_permissions(&common, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    // The superuser can write there all the same, and then there is nothing to see.
    let is_root = fs::write(format!("{common}/probe"), "").is_ok();
    let ran = fixture.run(&["init"]);
    mode(0o700);
    if is_root {
        return;
    }
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert_eq!(
        ran.err,
        format!(
            "gitregister: Cannot create \"{common}/register\": permission denied (os error 13). Check that it is there, its permissions and the free space on its disk, then run the command again.\n"
        )
    );
}

// REQ-INST-005: Git's own words are not passed on, so the message says where to look.
#[test]
fn a_git_that_fails_points_at_the_disk() {
    let mut machine = fake(FakeHost::new(), Ok(layout()));
    let ran = run_as("gitregister", &["init"], Ok(&mut machine));
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains("`git init` failed with status 128."));
    let end =
        " Check also that \"/code/.git/register\" can be written and that its disk has space.\n";
    assert!(ran.err.ends_with(end), "{}", ran.err);
}

// REQ-NFR-008: a repository whose path holds a sequence for the terminal. Its bytes are in no output of any command.
#[test]
fn a_hostile_path_is_escaped_everywhere() {
    let dir = TempDir::new();
    let code = dir.at("a\u{1b}[2J\u{1b}]0;x\u{7}\u{9b}31m\u{202e}b");
    make_repository(&code, "sha1");
    let shown = "a\\u{1b}[2J\\u{1b}]0;x\\u{7}\\u{9b}31m\\u{202e}b/.git/register/store.git";
    for arguments in [
        vec!["init"],
        vec!["init"],
        vec!["status"],
        vec!["status", "--json"],
        vec!["doctor"],
        vec!["doctor", "--json"],
    ] {
        // `run_on` checks every character of the output.
        let ran = run_on(&arguments, real(&code));
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{arguments:?}");
        if arguments.len() == 1 {
            assert!(ran.out.contains(shown), "{}", ran.out);
        } else if arguments[0] == "status" {
            // A program gets the path as it is.
            let json = ran.json();
            let path = json.get("store").unwrap().get("path").unwrap();
            assert_eq!(
                path.as_str().unwrap(),
                format!("{code}/.git/register/store.git")
            );
        }
    }

    // With a line break the repository cannot be used, and the message is one line all the same.
    let code = dir.at("a\u{1b}[2J\nb");
    make_repository(&code, "sha1");
    for command in ["init", "status", "doctor"] {
        let ran = run_on(&[command], real(&code));
        assert_ne!(ran.status, 0);
        let text = [ran.out, ran.err].concat();
        assert!(text.contains("has a line break"), "{text}");
        assert!(!text.lines().any(|line| line.starts_with('b')), "{text}");
    }
}
