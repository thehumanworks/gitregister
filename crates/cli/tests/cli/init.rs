//! `init`.

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;

use register_host::fake::FakeHost;

use crate::disturbed::Disturbed;
use crate::machines::{fake, layout};
use crate::repair::beside_git::{lacking, take_all_out};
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

// REQ-STORE-007, DECISIONS D102: a store that an older version made gets the settings that a new one has. A plan says so and writes
// nothing, and where none is missing nobody asks for the lock because of it.
#[test]
fn a_store_of_an_older_version_gets_the_settings() {
    let dir = TempDir::new();
    let (code, bare) = (dir.at("code"), dir.at("bare.git"));
    make_repository(&code, "sha256");
    git("/", &["clone", "-q", "--bare", &code, &bare]);
    for repository in [&code, &bare] {
        let run = |arguments: &[&str]| run_on(arguments, real(repository));
        let first = run(&["init"]);
        assert_eq!(first.status, 0, "{}", first.err);
        assert!(!first.out.contains("settings that"), "{}", first.out);
        let register = match repository == &code {
            true => format!("{code}/.git/register"),
            false => format!("{bare}/register"),
        };
        let store = format!("{register}/store.git");
        assert_eq!(lacking(&store), [""; 0]);
        take_all_out(&store);
        let config = std::fs::read(format!("{store}/config")).unwrap();
        let plan = run(&["init", "--dry-run"]);
        let line = "Would give the register the settings that it lacks.\n";
        assert!(plan.out.contains(line), "{}", plan.out);
        assert_eq!(std::fs::read(format!("{store}/config")).unwrap(), config);

        let ran = run(&["init"]);
        assert_eq!(ran.status, 0, "{}", ran.err);
        let line = "Gave the register the settings that it lacked.\n";
        assert!(ran.out.contains(line), "{}", ran.out);
        assert_eq!(lacking(&store), [""; 0]);
        assert!(!run(&["init"]).out.contains("settings that"));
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

/// What the Git of a drain makes again of a register that was deleted (ARCHITECTURE section 5.9).
fn leave(store: &str, file: Option<&str>) {
    fs::create_dir_all(format!("{store}/objects/pack")).unwrap();
    if let Some(name) = file {
        fs::write(format!("{store}/objects/pack/{name}"), b"PACK").unwrap();
    }
}

const PIECES: [Option<&str>; 3] = [None, Some("tmp_idx_a1b2c3"), Some("pack-1.keep")];

/// The answer of `init` over them.
fn in_the_way(store: &str) -> String {
    format!(
        "gitregister: what is left of a deleted register is in the way, in {store:?}, so nothing was changed. 'gitregister uninstall --delete-data' removes it; then run 'gitregister init' again.\n"
    )
}

/// Every path below a directory.
fn paths(directory: &str) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path().to_str().unwrap().to_string();
        if fs::symlink_metadata(&path).unwrap().is_dir() {
            found.extend(paths(&path));
        }
        found.push(path);
    }
    found.sort();
    found
}

// REQ-INST-001, REQ-INST-004: `init` creates and deletes nothing where Git left pieces of a deleted register, because they
// can be of records. It names the command that removes them, and after that one it works.
#[test]
fn what_is_left_of_a_deleted_register_is_in_the_way() {
    for file in PIECES {
        let fixture = Fixture::new("sha1");
        let store = fixture.store();
        leave(&store, file);
        let before = (paths(&fixture.code), fixture.everything());
        for arguments in [&["init"][..], &["init", "--dry-run"]] {
            let ran = fixture.run(arguments);
            assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{file:?}");
            assert_eq!(ran.err, in_the_way(&store), "{file:?}");
            assert_eq!((paths(&fixture.code), fixture.everything()), before);
        }
        let ran = fixture.run(&["uninstall", "--delete-data"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{file:?}");
        assert!(!fs::exists(fixture.register()).unwrap());
        let ran = fixture.run(&["init"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{file:?}");
        assert_eq!(
            git(&store, &["rev-parse", "--is-bare-repository"]),
            "true\n"
        );
    }
}

// REQ-STORE-001, REQ-INST-005: `share` creates a store too, and where it cannot, it gives the same advice. The register is not
// damaged, it was deleted. Nothing is enabled.
#[test]
fn what_is_left_of_a_deleted_register_is_in_the_way_of_share_too() {
    let fixture = || {
        let fixture = Fixture::new("sha1");
        git(
            &fixture.code,
            &["remote", "add", "origin", "https://host.test/x.git"],
        );
        fixture
    };
    for file in PIECES {
        let fixture = fixture();
        let store = fixture.store();
        leave(&store, file);
        let before = (paths(&fixture.code), fixture.everything());
        for arguments in [
            &["share", "origin", "ledger"][..],
            &["share", "origin", "all"],
        ] {
            let ran = fixture.run(arguments);
            assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{file:?}");
            assert_eq!(ran.err, in_the_way(&store), "{file:?}");
            assert_eq!((paths(&fixture.code), fixture.everything()), before);
        }
        fixture.ok(&["uninstall", "--delete-data"]);
        fixture.ok(&["share", "origin", "ledger"]);
    }
    // They can also come while it is at work.
    let mut said = 0;
    for at in 1.. {
        let fixture = fixture();
        let store = fixture.store();
        let mut machine = Disturbed::new(&fixture.code);
        let was_first = Rc::new(Cell::new(None));
        let (first, place) = (Rc::clone(&was_first), store.clone());
        let come = Box::new(move || {
            first.set(Some(!fs::exists(&place).unwrap()));
            leave(&place, PIECES[1]);
        });
        machine.before_call = Some((at, come));
        let ran = run_on(&["share", "origin", "ledger"], &mut machine);
        match was_first.get() {
            None => break,
            Some(true) => {
                assert_eq!((ran.status, ran.err), (2, in_the_way(&store)), "{at}");
                said += 1;
            }
            Some(false) => assert_eq!(ran.status, 0, "{at}: {}", ran.err),
        }
    }
    assert!(said > 1);
}

// REQ-INST-001: an empty directory holds nothing that could be lost, and a store that lost one of its files is damaged.
#[test]
fn only_pieces_without_a_store_are_in_the_way() {
    let fixture = Fixture::new("sha1");
    fs::create_dir_all(fixture.store()).unwrap();
    let ran = fixture.run(&["init"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    for name in ["HEAD", "config"] {
        let fixture = Fixture::with_store("sha1");
        fs::remove_file(format!("{}/{name}", fixture.store())).unwrap();
        let ran = fixture.run(&["init"]);
        assert!(!ran.err.contains("what is left"), "{name}: {ran:?}");
    }
}

// REQ-INST-001, REQ-INST-004: the same when the pieces come while `init` is at work.
#[test]
fn pieces_that_come_before_the_store_are_in_the_way() {
    let mut said = 0;
    for at in 1.. {
        let fixture = Fixture::new("sha1");
        let mut machine = Disturbed::new(&fixture.code);
        machine.installs = true;
        let store = fixture.store();
        let was_first = Rc::new(Cell::new(None));
        let (first, place) = (Rc::clone(&was_first), store.clone());
        let come = Box::new(move || {
            first.set(Some(!fs::exists(&place).unwrap()));
            leave(&place, PIECES[1]);
        });
        machine.before_call = Some((at, come));
        let ran = run_on(&["init", "--no-agents"], &mut machine);
        match was_first.get() {
            None => break,
            Some(true) => {
                assert_eq!((ran.status, ran.err), (2, in_the_way(&store)), "{at}");
                said += 1;
            }
            Some(false) => assert_eq!(ran.status, 0, "{at}: {}", ran.err),
        }
    }
    assert!(said > 1);
}
