//! `doctor`: each outcome of each check made for real, or through the machine in memory where that is not possible.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use register_core::json::Json;
use register_core::sync::sign::SETTINGS;
use register_host::fake::{Call, FakeHost};
use register_host::{HOOK_PROBE, Host, HostError, Mode, Output as GitOutput, RealHost, Repo};
use register_kernel::names::LEDGER_REF;

use crate::machines::{fake, layout, printed, watched};
use crate::make::{link, session};
use crate::plant::{self, file, ledger_format};
use crate::processes::{Counted, gits};
use crate::support::put_program;
use crate::{Fixture, Ran, TempDir, git, make_repository, plain_env, real, run_on, take, write};

pub const NAMES: [&str; 15] = [
    "git",
    "repository",
    "store",
    "permissions",
    "lock",
    "leftovers",
    "objects",
    "ledger",
    "binary",
    "git hooks",
    "hook program",
    "claude-code",
    "codex",
    "antigravity",
    "pi",
];

/// The lines of a check: its result, what was found, and the fix.
pub fn check(ran: &Ran, name: &str) -> (String, String, Option<String>) {
    let mut lines = ran.out.lines().peekable();
    while let Some(line) = lines.next() {
        let (result, rest) = (line[..6].trim(), &line[6..]);
        if rest.starts_with(&format!("{name:<12} ")) && !result.is_empty() {
            let fix = lines.next_if(|line| line.starts_with("      fix: "));
            let fix = fix.map(|line| line["      fix: ".len()..].to_string());
            return (result.to_string(), rest[13..].to_string(), fix);
        }
    }
    panic!("no {name} in {}", ran.out)
}

/// Asserts the result, a part of what was found, and the fix.
#[track_caller]
pub fn expect(ran: &Ran, name: &str, result: &str, found: &str, fix: Option<&str>) {
    let (is, says, how) = check(ran, name);
    assert_eq!(is, result, "{}", ran.out);
    assert!(says.contains(found), "{says}");
    assert_eq!(how.as_deref(), fix, "{}", ran.out);
    assert_eq!(ran.err, "");
}

/// A machine in memory whose `git version` prints this.
fn with_git(version: &str) -> FakeHost {
    let mut host = FakeHost::new();
    host.expect(Call::run("git", &["version"], b""), printed(version));
    host
}

// REQ-INST-003: a repository in good order: a line for each check, in one order, and nothing is changed.
#[test]
fn a_healthy_register_has_a_line_for_each_check() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        let bin = TempDir::new();
        symlink(env!("CARGO_BIN_EXE_gitregister"), bin.at("git-register")).unwrap();
        let before = fixture.everything();
        let ran = run_on(&["doctor"], on_path(&fixture.code, &bin));
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        let names: Vec<&str> = ran
            .out
            .lines()
            .filter(|line| !line.starts_with("      fix: "))
            .map(|line| line[6..18].trim_end())
            .collect();
        assert_eq!(names, NAMES);
        for (name, found) in [
            ("repository", &*format!("{}/.git", fixture.code)),
            ("store", &*format!("{} ({format})", fixture.store())),
            ("permissions", "only you can read the register"),
            ("lock", "not used yet"),
            ("leftovers", "none"),
            ("objects", "packed well enough"),
            ("ledger", "nothing is recorded yet"),
            ("binary", "'git register' runs this version"),
        ] {
            expect(&ran, name, "ok", found, None);
        }
        assert_eq!(fixture.everything(), before, "doctor changes nothing");
    }
}

// REQ-INST-003, REQ-LEDGER-004: a setting about signing that is no boolean has a line, which names it and the file that has it, and no
// value. It is there for nothing else: not for a good value, and not for one that a better one hides.
#[test]
fn a_setting_about_signing_that_is_no_boolean_is_named() {
    for git_program in gits() {
        let fixture = Fixture::with_store("sha1");
        let mut counted = Counted::new(&fixture, &git_program);
        let of_user = fixture.dir.at("home/.gitconfig");
        std::fs::create_dir_all(fixture.dir.at("home")).unwrap();
        let set = |name: &str, value: &str| {
            git("/", &["config", "--file", &of_user, name, value]);
        };
        let line = |counted: &Counted| {
            let ran = run_on(&["doctor", "--json"], counted.host());
            let is_there = ran.out.contains("signing");
            assert!(!ran.out.contains("perhaps") && !ran.out.contains("a-secret-key"));
            is_there.then(|| check(&run_on(&["doctor"], counted.host()), "signing"))
        };
        let said = |key: &str, file: &str| {
            let found = format!(
                "{key} in {file} is neither true nor false, so it cannot be told whether to sign, and sync sends nothing"
            );
            let fix = format!(
                "correct or remove it there; git config --show-origin --get-all {key} shows each place that has it"
            );
            Some(("fail".to_string(), found, Some(fix)))
        };
        set("user.signingkey", "a-secret-key");
        assert_eq!(line(&counted), None);
        set("commit.gpgsign", "true");
        assert_eq!(line(&counted), None);
        set("commit.gpgsign", "perhaps");
        assert_eq!(line(&counted), said("commit.gpgSign", &of_user));
        // The one of the register counts before it, and the last file of several.
        git(&fixture.code, &["config", "register.sign", "false"]);
        assert_eq!(line(&counted), None);
        set("register.sign", "true");
        git(&fixture.code, &["config", "register.sign", "perhaps"]);
        let of_repository = format!("{}/.git/config", fixture.code);
        assert_eq!(line(&counted), said("register.sign", &of_repository));
        // Without a register and with a store that is no directory it is the same.
        std::fs::remove_dir_all(fixture.register()).unwrap();
        assert_eq!(line(&counted), said("register.sign", &of_repository));
        // Outside of a repository nothing is sent.
        counted.code = fixture.dir.path().display().to_string();
        assert_eq!(line(&counted), None);
    }
}

/// A machine whose `PATH` starts with a directory.
fn on_path(cwd: &str, bin: &TempDir) -> RealHost {
    let mut env = plain_env(Path::new("/dev/null"));
    let path = std::env::var("PATH").unwrap();
    let path = format!("{}:{path}", bin.path().display());
    env.push((OsString::from("PATH"), path.into()));
    RealHost::new(cwd.into(), env, "/bin/sh".into(), Mode::Foreground)
}

// REQ-INST-003, REQ-NFR-001
#[test]
fn the_version_of_git_decides() {
    let no_repository = || {
        Err(HostError::NotARepository {
            directory: "/x".to_string(),
        })
    };
    let update = Some("install Git 2.45 or later");
    for (version, result, found, fix) in [
        (
            "git version 2.33.8\n",
            "fail",
            "Git 2.33 is older than 2.34",
            Some("install Git 2.34 or later"),
        ),
        ("git version 2.34.0\n", "warn", "another user", update),
        ("git version 2.37.9\n", "warn", "another user", update),
        ("git version 2.38.0\n", "warn", "partial clone", update),
        (
            "git version 2.44.1 (Apple Git-154)\n",
            "warn",
            "partial clone",
            update,
        ),
        ("git version 2.45.0\n", "ok", "Git 2.45", None),
        ("git version 3.0.0\n", "ok", "Git 3.0", None),
        (
            "\u{1b}[2J\n",
            "fail",
            "'git version' does not print a version",
            Some("check which git is first on PATH"),
        ),
    ] {
        let ran = run_on(&["doctor"], &mut fake(with_git(version), no_repository()));
        expect(&ran, "git", result, found, fix);
        assert_eq!(ran.status, 1);
        // Without a Git that works, the repository was not looked at.
        let repository = if result == "fail" { "skip" } else { "fail" };
        assert_eq!(check(&ran, "repository").0, repository, "{version}");
    }
    // Between 2.38 and 2.45 only one of the two reasons is left.
    let ran = run_on(
        &["doctor"],
        &mut fake(with_git("git version 2.38.0\n"), no_repository()),
    );
    assert!(!ran.out.contains("another user"));

    let mut host = FakeHost::new();
    let missing = HostError::ProgramNotFound {
        program: "git".to_string(),
    };
    host.expect(Call::run("git", &["version"], b""), Err(missing));
    let ran = run_on(&["doctor"], &mut fake(host, Err(HostError::GitNotFound)));
    let fix = Some("install Git 2.34 or later, or add it to PATH");
    expect(&ran, "git", "fail", "there is no git on PATH", fix);
    assert_eq!(ran.status, 1);
    for name in &NAMES[1..] {
        assert_eq!(check(&ran, name).0, "skip", "{name}");
    }
}

// REQ-NFR-001: the host refuses the same versions as this check.
#[test]
fn the_oldest_git_is_the_one_of_the_host() {
    let version = register_host::GitVersion { major: 1, minor: 0 };
    let refusal = HostError::GitTooOld(version).to_string();
    let oldest = format!("Install Git {} or later", register_host::OLDEST_GIT);
    assert!(refusal.contains(&oldest), "{refusal}");
    assert_eq!(register_host::OLDEST_GIT.to_string(), "2.34");
}

// REQ-INST-003: outside a repository every other check is there and skipped.
#[test]
fn without_a_repository_the_rest_is_skipped() {
    let dir = TempDir::new();
    let ran = run_on(&["doctor"], real(dir.path()));
    assert_eq!(ran.status, 1);
    let fix = Some("change to a repository, or run 'git init'");
    expect(
        &ran,
        "repository",
        "fail",
        "is not in a Git repository",
        fix,
    );
    for name in &NAMES[2..] {
        expect(&ran, name, "skip", "needs a repository", None);
    }
    assert!(crate::everything(dir.path().to_str().unwrap()).is_empty());

    let refused = |error| {
        run_on(
            &["doctor"],
            &mut fake(with_git("git version 2.50.0\n"), Err(error)),
        )
    };
    let directory = || "/x".to_string();
    let ran = refused(HostError::NotTrusted {
        directory: directory(),
    });
    let fix = "if you trust it: git config --global --add safe.directory <its directory>";
    expect(
        &ran,
        "repository",
        "fail",
        "another user owns it",
        Some(fix),
    );
    let ran = refused(HostError::UnsupportedPath {
        directory: directory(),
    });
    let fix = "move the repository to another path";
    expect(&ran, "repository", "fail", "has a line break", Some(fix));
    let ran = refused(HostError::GitFailed {
        operation: "rev-parse",
        status: 1,
    });
    let fix = "check that 'git rev-parse --git-dir' works in this directory";
    expect(
        &ran,
        "repository",
        "fail",
        "`git rev-parse` failed",
        Some(fix),
    );
}

// REQ-INST-003, REQ-INST-005: over what the Git of a drain left of a deleted register `doctor` gives the advice of `init`, and it works.
#[test]
fn over_the_pieces_of_a_deleted_register_it_says_what_init_says() {
    for file in ["", "tmp_idx_a1b2c3", "pack-1.keep"] {
        let fixture = Fixture::new("sha1");
        let store = fixture.store();
        fs::create_dir_all(format!("{store}/objects/pack")).unwrap();
        if !file.is_empty() {
            write(&format!("{store}/objects/pack/{file}"), b"PACK");
        }
        let ran = fixture.run(&["doctor"]);
        let found = format!("what is left of a deleted register is in the way, in {store:?}");
        let fix = "'gitregister uninstall --delete-data' removes it; then run 'gitregister init'";
        expect(&ran, "store", "fail", &found, Some(fix));
        assert_eq!(ran.status, 1);
        let init = fixture.run(&["init"]).err;
        assert!(init.contains(&found) && init.contains(fix), "{init}");

        let ran = fixture.run(&["uninstall", "--delete-data"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        assert_eq!(fixture.run(&["init"]).status, 0);
        expect(&fixture.run(&["doctor"]), "store", "ok", &store, None);
    }
}

// REQ-INST-003: warnings alone give 0.
#[test]
fn without_a_register_it_warns() {
    let fixture = Fixture::new("sha1");
    let ran = fixture.run(&["doctor"]);
    assert_eq!(ran.status, 0, "{}", ran.out);
    expect(
        &ran,
        "store",
        "warn",
        "there is no register yet, so nothing is recorded here",
        Some("gitregister init"),
    );
    expect(
        &ran,
        "permissions",
        "skip",
        "there is no register yet",
        None,
    );
    expect(&ran, "lock", "ok", "not used yet", None);
    for name in ["leftovers", "objects", "ledger"] {
        expect(&ran, name, "skip", "needs a register", None);
    }
    assert!(!Path::new(&fixture.register()).exists());
}

// REQ-INST-003, REQ-STORE-003
#[test]
fn a_store_that_is_not_the_right_repository_fails() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let fix = format!("move \"{store}\" to another place, then run 'gitregister init'");
    let fails = |found: &str| {
        let ran = fixture.run(&["doctor"]);
        assert_eq!(ran.status, 1);
        expect(&ran, "store", "fail", found, Some(&fix));
        ran
    };

    git(&store, &["config", "core.bare", "false"]);
    fails("is not a bare repository");

    fs::remove_dir_all(&store).unwrap();
    git(
        "/",
        &["init", "-q", "--bare", "--object-format=sha256", &store],
    );
    fails("the register has sha256 object names and this repository has sha1");

    fs::remove_dir_all(&store).unwrap();
    write(&format!("{store}/HEAD"), b"\x1b[2J");
    let ran = fails("is not a Git repository");
    expect(&ran, "ledger", "skip", "needs a register", None);

    fs::remove_file(format!("{store}/HEAD")).unwrap();
    fails("is not a Git repository");
}

fn point_at(fixture: &Fixture, files: &[plant::File]) {
    let store = fixture.store();
    let id = plant::commit(&store, files);
    plant::point(&store, LEDGER_REF, id.as_str());
}

// REQ-INST-003, REQ-NFR-007
#[test]
fn a_ledger_of_a_newer_format_asks_for_an_update() {
    let fixture = Fixture::with_store("sha1");
    point_at(&fixture, &[file("format", "gitregister-ledger 2\n")]);
    let ran = fixture.run(&["doctor"]);
    assert_eq!(ran.status, 1);
    let found = "a format that this version does not know";
    expect(&ran, "store", "fail", found, Some("update gitregister"));
    expect(&ran, "ledger", "skip", "not known to this version", None);
}

// REQ-INST-003
#[test]
fn a_ledger_is_readable_or_names_what_is_wrong() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let record = link(1, 1, 0);
    let record = file(record.path(), record.encode());
    point_at(&fixture, &[record.clone(), ledger_format()]);
    let ran = fixture.run(&["doctor"]);
    assert_eq!(ran.status, 0);
    expect(&ran, "ledger", "ok", "readable", None);

    let fails = |found: &str| {
        let ran = fixture.run(&["doctor"]);
        assert_eq!(ran.status, 1);
        expect(&ran, "ledger", "fail", found, Some("gitregister verify"));
        expect(&ran, "store", "ok", &store, None);
    };
    point_at(&fixture, &[record]);
    fails("format: this file is missing");
    let blob = plant::object(&store, "blob", b"x");
    let tree = plant::object(&store, "tree", b"");
    let point = |id: &str| {
        write(
            &format!("{store}/{LEDGER_REF}"),
            format!("{id}\n").as_bytes(),
        )
    };
    point(&blob);
    fails(&format!("{LEDGER_REF} ({blob}) is a blob and not a commit"));
    point(&tree);
    fails(&format!("{LEDGER_REF} ({tree}) is a tree and not a commit"));
    let tag = format!("object {blob}\ntype blob\ntag x\ntagger a <a@b> 1 +0000\n\nx\n");
    let tag = plant::object(&store, "tag", tag.as_bytes());
    point(&tag);
    fails(&format!("{LEDGER_REF} ({tag}) is a tag and not a commit"));
    let missing = "1".repeat(40);
    point(&missing);
    fails(&format!("{LEDGER_REF} ({missing}) is missing"));
    point("nonsense");
    fails(&format!("{LEDGER_REF} is not a readable ref"));
}

// REQ-INST-003
#[test]
fn a_register_that_others_can_read_is_a_warning() {
    let fixture = Fixture::with_store("sha1");
    let register = fixture.register();
    for (mode, is_open) in [
        (0o700, false),
        (0o500, false),
        (0o710, true),
        (0o704, true),
        (0o702, true),
        (0o1777, true),
    ] {
        fs::set_permissions(&register, fs::Permissions::from_mode(mode)).unwrap();
        let ran = fixture.run(&["doctor"]);
        assert_eq!(ran.status, 0, "{}", ran.out);
        if is_open {
            let found = format!("others can read or change the register (mode {mode:04o})");
            let fix = format!("chmod go-rwx '{register}'");
            expect(&ran, "permissions", "warn", &found, Some(&fix));
        } else {
            expect(&ran, "permissions", "ok", "only you", None);
        }
    }
}

// REQ-INST-003: the fix can be given to a shell whatever the path is, and it works.
#[test]
fn the_fix_for_permissions_works_as_it_is_printed() {
    let dir = TempDir::new();
    let code = dir.at("it's $HOME; x");
    make_repository(&code, "sha1");
    assert_eq!(run_on(&["init"], real(&code)).status, 0);
    let register = real(&code).discover().unwrap().register();
    fs::set_permissions(&register, fs::Permissions::from_mode(0o755)).unwrap();
    let ran = run_on(&["doctor"], real(&code));
    let fix = check(&ran, "permissions").2.unwrap();
    let done = std::process::Command::new("/bin/sh")
        .envs([crate::support::ceiling()])
        .args(["-c", &fix])
        .status();
    assert!(done.unwrap().success());
    let ran = run_on(&["doctor"], real(&code));
    assert_eq!(check(&ran, "permissions").0, "ok");
}

// REQ-INST-003, ARCHITECTURE section 7.2: the lock is asked about and never taken, so its file is not created.
#[test]
fn the_lock_is_free_or_held_or_not_supported() {
    let fixture = Fixture::with_store("sha1");
    let lock = format!("{}/lock", fixture.register());
    let mut machine = watched(real(&fixture.code));
    expect(
        &run_on(&["doctor"], &mut machine),
        "lock",
        "ok",
        "not used yet",
        None,
    );
    assert!(!machine.calls.iter().any(|call| call.contains("try_lock")));
    assert!(!Path::new(&lock).exists());

    write(&lock, b"");
    let before = fixture.everything();
    let mut machine = watched(real(&fixture.code));
    expect(
        &run_on(&["doctor"], &mut machine),
        "lock",
        "ok",
        "free",
        None,
    );
    let of_locks = machine.calls.iter().filter(|call| call.contains("lock "));
    assert!(of_locks.eq([&format!("probe_lock {lock}")]));
    let mut other = real(&fixture.code);
    take(&mut other, &lock);

    let mut machine = watched(real(&fixture.code));
    let ran = run_on(&["doctor"], &mut machine);
    expect(&ran, "lock", "ok", "held right now", None);
    assert_eq!(ran.status, 0);
    assert_eq!(fixture.everything(), before);

    let mut host = with_git("git version 2.50.0\n");
    host.write_file_atomic("/code/.git/register/lock", b"")
        .unwrap();
    host.without_locks = true;
    host.expect(
        Call::run("git-register", &["--version"], b""),
        Err(HostError::ProgramNotFound {
            program: "git-register".to_string(),
        }),
    );
    let none = GitOutput {
        status: 1,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    // The three questions about hooks.
    let hooks_path = "config --get --type=path -z core.hooksPath";
    let settings = "config --get-regexp --local -z ^hook\\.gitregister-";
    for args in [hooks_path, settings] {
        let args: Vec<&str> = args.split(' ').collect();
        host.expect(Call::git(Repo::Code, &args, b""), Ok(none.clone()));
    }
    let listed = printed("gitregister-probe\n");
    host.expect(Call::git(Repo::Code, &HOOK_PROBE, b""), listed);
    // No signing or sharing settings in this repository.
    let remotes = r"^(register\..*\.(share|fetch|commits|auto)|remote\..*)$";
    for keys in [SETTINGS, &format!("{remotes}|{SETTINGS}")] {
        let args = ["config", "--get-regexp", "-z", keys];
        host.expect(Call::git(Repo::Code, &args, b""), Ok(none.clone()));
    }
    let mut machine = fake(host, Ok(layout()));
    let ran = run_on(&["doctor"], &mut machine);
    let fix = Some("keep the repository on a local disk");
    expect(&ran, "lock", "warn", "this filesystem has no locks", fix);
    assert_eq!(ran.status, 0, "{}", ran.out);
    assert_eq!(machine.host.unexpected(), &[]);
    assert_eq!(machine.host.missing(), 0);
}

/// What is found in the store when there is only this, and its count: temporary refs, locks, crash reports, files, and
/// signatures, which are beside it.
pub const LEFTOVERS: [(&str, [usize; 5]); 13] = [
    ("refs/register/ledger.lock", [0, 1, 0, 0, 0]),
    ("refs/register/sessions/ab/codex_1.lock", [0, 1, 0, 0, 0]),
    ("packed-refs.lock", [0, 1, 0, 0, 0]),
    ("packed-refs.new", [0, 1, 0, 0, 0]),
    ("gc.pid", [0, 1, 0, 0, 0]),
    ("gc.pid.lock", [0, 1, 0, 0, 0]),
    ("fast_import_crash_12", [0, 0, 1, 0, 0]),
    ("objects/pack/tmp_pack_x", [0, 0, 0, 1, 0]),
    ("objects/pack/.tmp-7-pack-1.pack", [0, 0, 0, 1, 0]),
    ("objects/pack/pack-1.keep", [0, 0, 0, 1, 0]),
    ("objects/ab/tmp_obj_x", [0, 0, 0, 1, 0]),
    ("refs/register/tmp/1-2-3/ledger", [1, 0, 0, 0, 0]),
    ("../signing/1-2-3/lock", [0, 0, 0, 0, 1]),
];

fn leftovers_say([refs, locks, reports, files, signatures]: [usize; 5]) -> String {
    format!(
        "{refs} temporary refs, {locks} locks, {reports} crash reports, {files} unfinished files, {signatures} unfinished signatures"
    )
}

pub fn leave(store: &str, path: &str) {
    if path.contains("/tmp/") {
        plant::point(store, path, &plant::object(store, "blob", b"x"));
    } else {
        write(&format!("{store}/{path}"), b"fast-import");
    }
}

// REQ-INST-003: each kind alone, and all of them.
#[test]
fn leftovers_are_counted_by_kind() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let warns = |found: &str, locked: bool| {
        let ran = fixture.run(&["doctor"]);
        assert_eq!(ran.status, if locked { 2 } else { 0 });
        if locked {
            assert!(ran.out.contains(".lock"));
        }
        expect(&ran, "leftovers", "warn", found, Some("gitregister repair"));
    };
    for (path, count) in LEFTOVERS {
        leave(&store, path);
        let file = match path.starts_with("gc.pid") {
            true => format!(
                "; the file {:?} is of a `git gc` that is at work or was interrupted",
                format!("{store}/{path}")
            ),
            false => String::new(),
        };
        warns(
            &(leftovers_say(count) + &file),
            path.starts_with("refs/") && path.ends_with(".lock"),
        );
        if path.contains("/tmp/") {
            git(&store, &["update-ref", "-d", path]);
        } else if path.contains("/signing/") {
            fs::remove_dir_all(format!("{}/signing", fixture.register())).unwrap();
        } else {
            fs::remove_file(format!("{store}/{path}")).unwrap();
        }
        expect(&fixture.run(&["doctor"]), "leftovers", "ok", "none", None);
    }
    for (path, _) in LEFTOVERS {
        leave(&store, path);
    }
    let files = format!(
        "; the file {:?} is of a `git gc` that is at work or was interrupted",
        format!("{store}/gc.pid.lock")
    );
    warns(&(leftovers_say([1, 6, 1, 4, 1]) + &files), true);
}

// REQ-INST-003, DECISIONS D80: a pack without its index is named, and so is the file of the `git gc` that it waits for.
#[test]
fn a_pack_without_its_index_is_named() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let packs = ["pack-1.pack", "pack-2.pack"].map(|name| format!("{store}/objects/pack/{name}"));
    let says = |count: [usize; 5], rest: &str| {
        let ran = fixture.run(&["doctor"]);
        let found = leftovers_say(count) + rest;
        expect(
            &ran,
            "leftovers",
            "warn",
            &found,
            Some("gitregister repair"),
        );
    };
    write(&packs[0], b"PACK");
    let pack = format!(
        "; the pack {:?} has no index, so nobody can read it",
        packs[0]
    );
    says([0, 0, 0, 1, 0], &pack);
    write(&packs[1], b"PACK");
    let pack = format!(
        "; the pack {:?} (and 1 more) has no index, so nobody can read it",
        packs[0]
    );
    says([0, 0, 0, 2, 0], &pack);
    let file = format!("{store}/gc.pid");
    write(&file, b"1 another-machine");
    says(
        [0, 1, 0, 2, 0],
        &format!("{pack}; the file {file:?} is of a `git gc` that is at work or was interrupted"),
    );
}

// REQ-INST-003, DECISIONS D96 point 7: a single file in which Git finds no object is named, however it is damaged. One that Git
// takes for an object is not looked into. Nothing is written for the question.
#[test]
fn a_file_that_is_no_object_is_named() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    plant::object(&store, "blob", b"whole");
    expect(&fixture.run(&["doctor"]), "leftovers", "ok", "none", None);
    let single = |two: &str| format!("{store}/objects/{two}/{}", two.repeat(19));
    write(&single("12"), b"");
    let before = fixture.everything();
    let says = |rest: &str| {
        let first = format!("; the file {:?}{rest}", single("12"));
        let found = leftovers_say([0, 0, 0, 1, 0]) + &first;
        let fix = Some("gitregister repair");
        expect(&fixture.run(&["doctor"]), "leftovers", "warn", &found, fix);
    };
    says(" is damaged: Git finds no object in it");
    let left = crate::differences(&before, &fixture.everything());
    assert!(left.is_empty(), "{left}");
    write(&single("ab"), b"garbage");
    says(" (and 1 more) is damaged: Git finds no object in it");
    // What is in a directory of another name is no object of anybody.
    write(&format!("{store}/objects/xy/{}", "1".repeat(38)), b"");
    says(" (and 1 more) is damaged: Git finds no object in it");
}

// REQ-INST-003, REQ-STORE-007, D31. A live fetch and a killed one can leave exactly
// the same file. Report its presence without guessing whose it is or printing it.
#[test]
fn a_keep_that_mentions_fetch_is_neither_a_fault_nor_ours_to_remove() {
    let fixture = Fixture::with_store("sha1");
    let directory = format!("{}/objects/pack", fixture.store());
    let kept = format!("{directory}/pack-1.keep");
    let content = b"fetch-pack 1234 on private-machine\n";
    write(&kept, content);
    for (i, other) in [
        "fetch-pack 1234 on private-machine",
        "fetch-pack 0 on private-machine\n",
        "fetch-pack unknown on private-machine\n",
        "fetch-pack 1234 on very-long-name-outside-the-64-byte-limit-for-reading-a-keep-file\n",
        "fetch-pack 1234 on private-machine\nuser note\n",
        "private reason\n",
    ]
    .into_iter()
    .enumerate()
    {
        write(
            &format!("{directory}/pack-other-{i}.keep"),
            other.as_bytes(),
        );
    }
    let doctor = fixture.run(&["doctor"]);
    expect(
        &doctor,
        "leftovers",
        "ok",
        "none. 1 .keep file mentions fetch-pack",
        None,
    );
    assert_eq!(doctor.status, 0, "{}", doctor.out);
    assert!(!doctor.out.contains("private-machine"));
    let report = fixture.run(&["doctor", "--json"]);
    assert!(!report.out.contains("private-machine"));
    assert!(
        report.out.contains("1 .keep file mentions fetch-pack"),
        "{}",
        report.out
    );
    assert_eq!(fixture.run(&["repair"]).status, 0);
    assert_eq!(fs::read(&kept).unwrap(), content);
    let other = format!("{directory}/pack-2.keep");
    write(&other, b"fetch-pack 1 on lab\n");
    expect(
        &fixture.run(&["doctor"]),
        "leftovers",
        "ok",
        "2 .keep files mention fetch-pack",
        None,
    );
}

// REQ-INST-003, DECISIONS D31: what the next write would leave alone gives no warning.
#[test]
fn things_of_others_are_no_leftovers() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    write(&format!("{store}/objects/pack/pack-1.keep"), b"");
    write(&format!("{store}/objects/pack/pack-2.keep"), b"reason\n");
    plant::point(
        &store,
        "refs/register/tmp/a/b",
        &plant::object(&store, "blob", b"x"),
    );
    expect(&fixture.run(&["doctor"]), "leftovers", "ok", "none", None);

    // Without locks somebody else can be at work, so what is new is not counted.
    write(&format!("{}/lock", fixture.register()), b"");
    leave(&store, "packed-refs.lock");
    leave(&store, "objects/pack/tmp_pack_x");
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    let path = format!("{store}/objects/pack/tmp_pack_x");
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(old).unwrap();
    let mut machine = watched(real(&fixture.code));
    machine.without_locks = true;
    let ran = run_on(&["doctor"], &mut machine);
    let fix = Some("gitregister repair");
    let found = leftovers_say([0, 0, 0, 1, 0]);
    expect(&ran, "leftovers", "warn", &found, fix);
    let found = leftovers_say([0, 1, 0, 1, 0]);
    expect(&fixture.run(&["doctor"]), "leftovers", "warn", &found, fix);
}

// REQ-INST-003, DECISIONS D35: without locks no write removes a lock of Git, so the fix is the one command that does.
#[test]
fn without_locks_only_the_word_of_a_person_removes_a_lock_of_git() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    write(&format!("{}/lock", fixture.register()), b"");
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    for path in ["refs/register/ledger.lock", "packed-refs.lock"] {
        leave(&store, path);
        let file = fs::File::options()
            .write(true)
            .open(format!("{store}/{path}"));
        file.unwrap().set_modified(old).unwrap();
        let mut machine = watched(real(&fixture.code));
        machine.without_locks = true;
        let ran = run_on(&["doctor"], &mut machine);
        let found = leftovers_say([0, 1, 0, 0, 0]) + "; without locks no write removes the locks";
        let fix = "when no other gitregister or Git is at work here: gitregister repair --nothing-running";
        expect(&ran, "leftovers", "warn", &found, Some(fix));
        // Where there are locks, the next write removes it.
        let ran = fixture.run(&["doctor"]);
        let found = leftovers_say([0, 1, 0, 0, 0]);
        expect(
            &ran,
            "leftovers",
            "warn",
            &found,
            Some("gitregister repair"),
        );
        assert!(!ran.out.contains("no write removes"), "{}", ran.out);
        fs::remove_file(format!("{store}/{path}")).unwrap();
    }
}

// REQ-INST-003, REQ-NFR-008: a ref among the temporary ones that this version did not make, whether its name is text or
// not, stays (DECISIONS D101). That is said, and asks for nothing.
#[test]
fn a_ref_with_a_strange_name_is_mentioned() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let blob = plant::object(&store, "blob", b"x");
    let not_text = [blob.as_bytes(), b" refs/register/tmp/a\xff\n"].concat();
    let text = format!("{blob} refs/register/tmp/a/b\n").into_bytes();
    let says = |count: usize| {
        format!(
            "{count} refs under refs/register/tmp/ that this version did not make, which do no harm"
        )
    };
    for (lines, count) in [
        (&not_text, 1),
        (&text, 1),
        (&[&*text, &not_text].concat(), 2),
    ] {
        fs::write(format!("{store}/packed-refs"), lines).unwrap();
        let ran = fixture.run(&["doctor"]);
        expect(
            &ran,
            "leftovers",
            "ok",
            &format!("none; {}", says(count)),
            None,
        );
    }
    // Beside one that leads to what is not there Git packs nothing, so `repair` names it. So does this, and counts the others.
    let lost = format!("{} refs/register/tmp/a/b\n", "12".repeat(20));
    fs::write(format!("{store}/packed-refs"), &lost).unwrap();
    let fix = Some("gitregister repair");
    let ran = fixture.run(&["doctor"]);
    let found = "the ref refs/register/tmp/a/b leads to an object that is missing or damaged, so no `git gc` gets through";
    expect(&ran, "leftovers", "fail", found, fix);
    let twice = lost.clone() + &lost.replace("tmp/a/b", "tmp/a/c");
    fs::write(format!("{store}/packed-refs"), twice).unwrap();
    write(&format!("{store}/refs/heads/mine"), b"garbage\n");
    let ran = fixture.run(&["doctor"]);
    let found = "the ref refs/register/tmp/a/b (and 1 more) leads to an object that is missing or damaged, so no `git gc` gets through; 1 more ref is not in order";
    expect(&ran, "leftovers", "fail", found, fix);
    fs::remove_file(format!("{store}/refs/heads/mine")).unwrap();

    let both = [&*text, &not_text].concat();
    fs::write(format!("{store}/packed-refs"), both).unwrap();
    leave(&store, "refs/register/ledger.lock");
    let found = format!("{}; {}", leftovers_say([0, 1, 0, 0, 0]), says(2));
    let ran = fixture.run(&["doctor"]);
    expect(
        &ran,
        "leftovers",
        "warn",
        &found,
        Some("gitregister repair"),
    );
}

// REQ-INST-003, REQ-INST-006: a ref below the name of the ledger or of a session, or one with the name of a directory of
// them, stops every write of that ref. It is a failure with its name. Its fix gives a command for each, which works as it is printed
// (DECISIONS D101).
#[test]
fn a_ref_in_the_way_of_the_register_is_named_and_the_fix_says_how_it_goes() {
    let own = register_kernel::names::session_ref(session(1).id().as_str()).unwrap();
    let below = format!("{own}/x");
    let directory = own.rsplit_once('/').unwrap().0;
    for (names, says) in [
        (
            vec!["refs/register/ledger/x"],
            "the ref refs/register/ledger/x is",
        ),
        (vec![&*below], &*format!("the ref {below} is")),
        (vec![directory], &format!("the ref {directory} is")),
        (
            vec!["refs/register/ledger/x", "refs/register/ledger/y/z", &below],
            "the ref refs/register/ledger/x (and 2 more) is",
        ),
    ] {
        let fixture = Fixture::with_store("sha1");
        let store = fixture.store();
        // A leftover beside it does not hide it.
        leave(&store, "refs/register/ledger.lock");
        for name in &names {
            plant::point(&store, name, &plant::object(&store, "blob", b"x"));
        }
        let ran = fixture.run(&["doctor"]);
        let found = format!("{says} in the way of one of the register");
        expect(
            &ran,
            "leftovers",
            "fail",
            &found,
            Some("gitregister repair"),
        );
        assert_eq!(ran.status, 2);
        assert!(ran.out.contains("refs/register/ledger.lock"));
        let ran = fixture.run(&["repair"]);
        assert_eq!(ran.status, 2, "{}", ran.out);
        let commands = ran.out.split("delete it with: ").skip(1);
        let commands: Vec<&str> = commands
            .map(|rest| rest.split("; what ").next().unwrap())
            .collect();
        assert_eq!(commands.len(), names.len());
        for command in commands {
            let shell = std::process::Command::new("/bin/sh")
                .envs([crate::support::ceiling()])
                .args(["-c", command])
                .status();
            assert!(shell.unwrap().success(), "{command}");
        }
        expect(&fixture.run(&["doctor"]), "leftovers", "ok", "none", None);
    }
}

// REQ-INST-003, REQ-INST-006, DECISIONS D101: a file in the place of such a directory that holds no object ID, or in the place of any
// ref. Git does not read it and does not remove it, so `repair` says which file it is.
#[test]
fn a_file_without_an_object_id_in_the_way_is_named() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let name = "refs/register/sessions/cd";
    let file = format!("{store}/{name}");
    write(&file, b"garbage\n");
    let ran = fixture.run(&["doctor"]);
    let found = format!("the ref {name} is in the way of one of the register");
    let fix = Some("gitregister repair");
    expect(&ran, "leftovers", "fail", &found, fix);
    for arguments in [&["repair"][..], &["repair", "--nothing-running"]] {
        let ran = fixture.run(arguments);
        let line = format!(
            "  remains: {name} is in the way of a ref of the register, which Git cannot write, and it holds no object ID, so nobody can say what it led to, and no `git gc` gets through; gitregister does not remove it; when no Git is at work in the store, move the file '{file}' out of it and keep it; what no other ref leads to can then go with a later packing\n"
        );
        assert!(ran.out.contains(&line), "{}", ran.out);
        assert_eq!(ran.status, 2);
        assert!(!ran.out.contains("nothing is lost"), "{}", ran.out);
    }
    let other = "refs/register/ledger/x";
    let blob = plant::object(&store, "blob", b"x");
    plant::point(&store, other, &blob);
    let found = format!("the ref {other} (and 1 more) is in the way");
    let ran = fixture.run(&["doctor"]);
    expect(&ran, "leftovers", "fail", &found, fix);
    fs::remove_file(&file).unwrap();
    git(&store, &["update-ref", "-d", other]);
    expect(&fixture.run(&["doctor"]), "leftovers", "ok", "none", None);

    let file = format!("{store}/refs/heads/mine");
    write(&file, b"garbage\n");
    let ran = fixture.run(&["doctor"]);
    let found = "the ref refs/heads/mine holds no object ID, so no `git gc` gets through";
    expect(&ran, "leftovers", "fail", found, fix);
}

// REQ-INST-003, DECISIONS D35: a lock that cannot be taken is neither free nor taken nor missing. Nothing is written
// then, and this says why.
#[test]
fn a_lock_that_cannot_be_taken_is_a_failure_with_its_reason() {
    let mut host = with_git("git version 2.50.0\n");
    host.write_file_atomic("/code/.git/register/lock", b"")
        .unwrap();
    host.lock_errors.push_back(std::io::ErrorKind::OutOfMemory);
    let ran = run_on(&["doctor"], &mut fake(host, Ok(layout())));
    let found = "the lock cannot be taken, and nothing is recorded until it can: Cannot lock \"/code/.git/register/lock\": out of memory";
    let fix = "try again; if it stays, check the permissions of that path, the disk, and that its filesystem has locks to give";
    expect(&ran, "lock", "fail", found, Some(fix));
    assert_eq!(ran.status, 1);
}

// REQ-INST-003, ARCHITECTURE section 7.2: what is no regular file at the place of the sign with which a command says that it waits is
// named, and is only looked at. The fix is enough. Where there are no locks nobody gives such a sign.
#[test]
fn what_is_in_the_place_of_the_sign_of_a_waiting_command_is_named() {
    let fixture = Fixture::with_store("sha1");
    let sign = format!("{}/lock.wait", fixture.register());
    let lock = format!("{}/lock", fixture.register());
    let aside = fixture.dir.at("aside");
    let nowhere = fixture.dir.at("nowhere");
    let fix = format!("move {sign:?} to another place; a command that waits makes the file again");
    for is_used in [false, true] {
        if is_used {
            write(&lock, b"");
        }
        let state = if is_used { "free" } else { "not used yet" };
        for (what, is_link) in [("a symbolic link", true), ("a directory", false)] {
            match is_link {
                true => symlink(&nowhere, &sign).unwrap(),
                false => fs::create_dir(&sign).unwrap(),
            }
            let ran = fixture.run(&["doctor"]);
            assert_eq!(ran.status, 0, "{}", ran.out);
            let found = format!(
                "{state}; {sign:?} is {what}, so a command that waits for the lock cannot say so, and drains can go before it"
            );
            expect(&ran, "lock", "warn", &found, Some(&fix));
            assert!(!fs::exists(&nowhere).unwrap());
            if is_used {
                let mut machine = watched(real(&fixture.code));
                machine.without_locks = true;
                let ran = run_on(&["doctor"], &mut machine);
                let fix = Some("keep the repository on a local disk");
                expect(&ran, "lock", "warn", "this filesystem has no locks", fix);
                assert!(!ran.out.contains("lock.wait"), "{}", ran.out);
            }
            fs::rename(&sign, &aside).unwrap();
            expect(&fixture.run(&["doctor"]), "lock", "ok", state, None);
            match is_link {
                true => fs::remove_file(&aside).unwrap(),
                false => fs::remove_dir(&aside).unwrap(),
            }
        }
        write(&sign, b"");
        expect(&fixture.run(&["doctor"]), "lock", "ok", state, None);
        fs::remove_file(&sign).unwrap();
    }
}

// REQ-INST-003, DECISIONS D29: an empty directory that a killed Git left is no leftover.
#[test]
fn an_empty_directory_for_temporary_refs_is_none() {
    let fixture = Fixture::with_store("sha1");
    fs::create_dir_all(format!("{}/refs/register/tmp/1-2-3", fixture.store())).unwrap();
    expect(&fixture.run(&["doctor"]), "leftovers", "ok", "none", None);
}

// REQ-INST-003, D102. Doctor asks the same question as the drain. No write.
#[test]
fn the_store_is_due_when_the_next_drain_will_pack() {
    use crate::disturbed::Disturbed;
    use crate::drain::due::weighs;
    for program in gits() {
        let fixture = Fixture::with_store("sha1");
        let file = format!("{}/state/packed", fixture.register());
        write(&file, br#"{"kib":1000000,"t":"packed","v":1}"#);
        let before = fixture.everything();
        for (kib, message) in [
            (1_250_000, "packed well enough"),
            (1_250_001, "due to be packed; the next capture does it"),
        ] {
            let mut machine = Disturbed::on(Counted::new(&fixture, &program).host());
            machine.runs = true;
            machine.counts = vec![weighs(kib)];
            let ran = run_on(&["doctor"], &mut machine);
            expect(&ran, "objects", "ok", message, None);
        }
        assert!(crate::differences(&before, &fixture.everything()).is_empty());
        let mut machine = Disturbed::on(Counted::new(&fixture, &program).host());
        machine.runs = true;
        machine.refuses = Some("count-objects");
        let ran = run_on(&["doctor"], &mut machine);
        assert_eq!(ran.status, 1, "{}", ran.out);
        assert_eq!(check(&ran, "objects").0, "fail");
    }
}

/// Puts a program into a directory.
fn script(at: &str, body: &str) {
    put_program(at, format!("#!/bin/sh\n{body}\n"), 0o755);
}

// REQ-INST-003, REQ-INST-005
#[test]
fn git_register_has_to_be_this_program() {
    let fixture = Fixture::with_store("sha1");
    let fix = "put a link with the name git-register to this gitregister into a directory at the start of PATH";
    let bin = TempDir::new();
    // Another program of that name before any that the machine may have.
    for body in [
        "echo gitregister 0.0.1",
        "echo \"$0\" >&2; exit 1",
        "printf '\\033[2J'",
    ] {
        script(&bin.at("git-register"), body);
        let ran = run_on(&["doctor"], on_path(&fixture.code, &bin));
        expect(&ran, "binary", "warn", "runs another program", Some(fix));
        assert_eq!(ran.status, 0);
    }

    // Only Git on `PATH`, and no git-register.
    let path = std::env::var_os("PATH").unwrap();
    let git = std::env::split_paths(&path).map(|dir| dir.join("git"));
    let git = git.into_iter().find(|git| git.is_file()).unwrap();
    let only = TempDir::new();
    symlink(git, only.at("git")).unwrap();
    let mut env = plain_env(Path::new("/dev/null"));
    env.push(("PATH".into(), only.path().into()));
    let host = RealHost::new(
        fixture.code.clone().into(),
        env,
        "/bin/sh".into(),
        Mode::Foreground,
    );
    let ran = run_on(&["doctor"], host);
    expect(
        &ran,
        "binary",
        "warn",
        "there is no git-register on PATH",
        Some(fix),
    );
}

// REQ-INST-003: the same list for a program.
#[test]
fn json_has_the_same_list() {
    let fixture = Fixture::new("sha1");
    let text = fixture.run(&["doctor"]);
    let ran = fixture.run(&["doctor", "--json"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let json = ran.json();
    let checks = json.get("checks").unwrap().as_array().unwrap();
    assert_eq!(checks.len(), NAMES.len());
    for (one, name) in checks.iter().zip(NAMES) {
        let member = |name: &str| one.get(name).and_then(Json::as_str).map(str::to_string);
        assert_eq!(member("check").as_deref(), Some(name));
        let (result, found, fix) = check(&text, name);
        assert_eq!(member("result"), Some(result));
        assert_eq!(member("found"), Some(found));
        assert_eq!(member("fix"), fix);
    }
}

// REQ-INST-003: what cannot be looked at is a failure that names the place, and not a pass.
#[test]
fn a_fact_that_cannot_be_read_is_a_failure() {
    let fixture = Fixture::with_store("sha1");
    let register = fixture.register();
    write(&format!("{register}/lock"), b"");
    for (path, name) in [
        (register.clone(), "permissions"),
        (format!("{register}/lock"), "lock"),
        (fixture.store(), "store"),
        (format!("{}/objects/pack", fixture.store()), "leftovers"),
    ] {
        let mut machine = watched(real(&fixture.code));
        machine.refused = path.clone();
        let ran = run_on(&["doctor"], &mut machine);
        assert_eq!(ran.status, 1, "{path}");
        let found = format!("Cannot look at \"{path}\": permission denied");
        let fix = "check the permissions of that path, and that its disk works";
        expect(&ran, name, "fail", &found, Some(fix));
    }
}

// REQ-QUERY-009, REQ-LEDGER-004, REQ-SYNC-008, REQ-INST-003
#[test]
fn remote_problems_name_the_next_command() {
    use crate::sync::Two;
    let two = Two::new(gits()[0].clone());
    let a = &two.a;
    let set = |k: &str, v: &str| {
        git(&a.code, &["config", k, v]);
    };
    let doctor = || a.run(&["doctor"]).out;
    let says = |found: &str, fix: &str| {
        let words = doctor();
        assert!(
            words.contains(found) && words.contains(fix),
            "{found}, {fix}: {words}"
        );
        assert!(!words.contains("PLANTED"));
    };
    set("register.origin.share", "ledger");
    says("origin", "gitregister share origin");
    a.ok(&["share", "origin", "ledger"]);
    set(
        "remote.origin.url",
        "https://person:PLANTED@invalid.example/where",
    );
    says("URL", "gitregister share origin");
    set("remote.origin.mirror", "true");
    says("mirror", "git config");
    set("register.origin.auto", "true");
    says("pre-push", "gitregister init");
    set("core.hooksPath", a.dir.at("nothing").as_str());
    says("pre-push", "gitregister init");
    set("register.sign", "true");
    set("gpg.format", "ssh");
    set("user.signingkey", "");
    says("signingkey", "git config");
    for (name, next) in [
        ("trusted", "sync --accept origin"),
        ("error", "sync origin"),
    ] {
        let path = format!("{}/state/remotes/origin/{name}", a.register());
        fs::write(&path, b"PLANTED").unwrap();
        says(name, next);
        fs::remove_file(path).unwrap();
    }
    let path = format!("{}/state/purging/{}", a.register(), "a".repeat(64));
    write(&path, b"PLANTED");
    says("purging", "gitregister");
}
