//! The store is whole or absent, there is one, and the code repository does not notice.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

use register_host::{Host, HostError, Locked, Repo};

use crate::support::{Footprint, TempDir, collect, git, make_repository};
use crate::{child, fake_git, host, host_with, real_git, wait_until, with_repository};

/// The names in `register/`, sorted.
fn names(register: &str) -> Vec<String> {
    let entries = fs::read_dir(register).unwrap();
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Checks that the store in `register` is complete: Git accepts it, and it can be written to and read.
fn assert_whole(register: &str, object_format: &str) {
    let store = format!("{register}/store.git");
    git(&store, &["fsck", "--strict"]);
    assert_eq!(
        git(&store, &["rev-parse", "--is-bare-repository"]),
        "true\n"
    );
    let format = git(&store, &["rev-parse", "--show-object-format"]);
    assert_eq!(format.trim_end(), object_format);
    let tree = git(&store, &["write-tree"]);
    git(&store, &["cat-file", "-e", tree.trim_end()]);
}

fn content(dir: &str) -> BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    collect(Path::new(dir), Path::new(""), &mut files);
    files
}

// REQ-STORE-001, REQ-STORE-003, REQ-STORE-004
#[test]
fn the_store_is_created_and_the_code_repository_stays_byte_for_byte() {
    for object_format in ["sha1", "sha256"] {
        let dir = TempDir::new();
        let code = dir.at("code");
        make_repository(&code, object_format);
        let before = Footprint::of(&code);
        assert_eq!(host(format!("{code}/sub")).ensure_store(), Ok(true));
        assert_eq!(Footprint::of(&code), before);

        let register = format!("{code}/.git/register");
        assert_eq!(names(&register), ["store.git"]);
        assert_eq!(
            names(&format!("{register}/store.git")),
            ["HEAD", "config", "objects", "refs"]
        );
        assert_eq!(git(format!("{register}/store.git"), &["for-each-ref"]), "");
        let mode = fs::metadata(&register).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "transcripts are private");
        assert_whole(&register, object_format);
    }
}

// REQ-STORE-007, DECISIONS D31: what a killed Git leaves is looked for where refs are files, so the store has them
// whatever Git would choose by itself. A Git before 2.45 does not know the option and has nothing else.
#[test]
fn the_refs_of_the_store_are_files() {
    let (dir, code) = with_repository();
    let store = format!("{code}/.git/register/store.git");
    let bin = |version: &str| {
        let body = format!(
            "[ \"$1\" = version ] && {{ echo 'git version {version}'; exit; }}
            for arg; do case $arg in --ref-format=*) echo \"$arg\" >> '{}' ;; esac; done
            exec '{}' \"$@\"",
            dir.at("asked"),
            real_git(),
        );
        fake_git(&dir, &body)
    };
    let asked = || fs::read_to_string(dir.at("asked")).unwrap_or_default();
    for (version, says) in [
        ("2.44.9", ""),
        ("2.45.0", "--ref-format=files\n"),
        ("3.0.0", "--ref-format=files\n"),
    ] {
        let default = ("GIT_DEFAULT_REF_FORMAT", "files");
        let mut host = host_with(&code, &[("PATH", &bin(version)), default]);
        assert_eq!(
            host.discover().unwrap().git_version.to_string(),
            version[..version.len() - 2]
        );
        assert_eq!(host.ensure_store(), Ok(true));
        assert_eq!(asked(), says, "{version}");
        let _ = fs::remove_file(dir.at("asked"));
        fs::remove_dir_all(format!("{code}/.git/register")).unwrap();
    }

    // The real one, told by its environment and by the configuration of the user to do it in another way.
    let config = dir.at("config");
    fs::write(&config, "[init]\n\tdefaultRefFormat = reftable\n").unwrap();
    let other = [
        ("GIT_DEFAULT_REF_FORMAT", "reftable"),
        ("GIT_CONFIG_GLOBAL", &config),
    ];
    assert_eq!(host_with(&code, &other).ensure_store(), Ok(true));
    let all = git(&store, &["config", "--list"]);
    let kept = all
        .lines()
        .find(|line| line.starts_with("extensions.refstorage"));
    assert!(kept.is_none_or(|line| line.ends_with("=files")), "{all}");
    assert!(fs::metadata(format!("{store}/refs")).unwrap().is_dir());
    assert!(!fs::exists(format!("{store}/reftable")).unwrap());
}

// REQ-STORE-007
#[test]
fn a_second_call_changes_nothing() {
    let (_dir, code) = with_repository();
    assert_eq!(host(&code).ensure_store(), Ok(true));
    let register = format!("{code}/.git/register");
    let before = content(&register);
    assert_eq!(host(&code).ensure_store(), Ok(false));
    assert_eq!(content(&register), before);
}

// REQ-STORE-003
#[test]
fn worktrees_share_one_store_and_a_bare_repository_has_its_own() {
    let (dir, code) = with_repository();
    let (linked, bare) = (dir.at("linked"), dir.at("bare"));
    git(&code, &["worktree", "add", "-q", &linked, "side"]);
    git(&code, &["clone", "-q", "--bare", ".", &bare]);

    let before = (
        Footprint::of(&code),
        Footprint::of(&linked),
        Footprint::of(&bare),
    );
    assert_eq!(host(&linked).ensure_store(), Ok(true));
    assert_eq!(host(&code).ensure_store(), Ok(false));
    assert_eq!(host(&bare).ensure_store(), Ok(true));
    let after = (
        Footprint::of(&code),
        Footprint::of(&linked),
        Footprint::of(&bare),
    );
    assert_eq!(after, before);
    assert_whole(&format!("{code}/.git/register"), "sha1");
    assert_whole(&format!("{bare}/register"), "sha1");
}

// REQ-STORE-001
#[test]
fn gc_and_fsck_of_the_code_repository_leave_the_register_alone() {
    let (_dir, code) = with_repository();
    let mut host = host(&code);
    host.ensure_store().unwrap();
    // An object without a ref is what a prune would take.
    let write = ["hash-object", "-w", "--stdin"];
    host.git(Repo::Store, &write, b"loose").unwrap();
    let register = format!("{code}/.git/register");
    host.append(&format!("{register}/log"), b"line\n").unwrap();
    let before = content(&register);
    git(&code, &["gc", "-q", "--prune=now"]);
    git(&code, &["fsck", "--strict"]);
    assert_eq!(content(&register), before);
}

// REQ-STORE-007
#[test]
fn eight_at_once_make_one_store() {
    for _ in 0..5 {
        let (_dir, code) = with_repository();
        let created: Vec<bool> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| host(&code).ensure_store().unwrap()))
                .collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        assert_eq!(created.iter().filter(|created| **created).count(), 1);
        let register = format!("{code}/.git/register");
        assert_eq!(names(&register), ["store.git"]);
        assert_whole(&register, "sha1");
    }
}

// REQ-INST-004
#[test]
fn the_register_is_removed_with_everything_in_it() {
    let (_dir, code) = with_repository();
    let before = Footprint::of(&code);
    let register = format!("{code}/.git/register");
    let mut host = host(&code);
    // Nothing to remove, twice.
    assert_eq!(host.remove_register(), Ok(()));
    assert!(!Path::new(&register).exists());

    // Something, and no store in it.
    fs::create_dir(&register).unwrap();
    fs::write(format!("{register}/lock"), "").unwrap();
    assert_eq!(host.remove_register(), Ok(()));
    assert!(!Path::new(&register).exists());

    assert_eq!(host.ensure_store(), Ok(true));
    host.write_file_atomic(&format!("{register}/state/paused"), b"x")
        .unwrap();
    host.create_unsynced(&format!("{register}/queue/events/1"), b"x")
        .unwrap();
    fs::create_dir(format!("{register}/store.git.new.1.0")).unwrap();
    assert_eq!(host.try_lock(&format!("{register}/lock")), Ok(Locked::Held));
    assert_eq!(host.remove_register(), Ok(()));
    assert!(!Path::new(&register).exists());
    assert_eq!(Footprint::of(&code), before);
    host.unlock(&format!("{register}/lock")).unwrap();
    assert_eq!(host.ensure_store(), Ok(true));
    assert_whole(&register, "sha1");
}

// REQ-INST-004: when the register cannot be removed, nothing of it is.
#[test]
fn a_register_that_cannot_be_removed_stays_whole() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let mut host = host(&code);
    assert_eq!(host.ensure_store(), Ok(true));
    let set = |mode| fs::set_permissions(&register, fs::Permissions::from_mode(mode)).unwrap();
    for mode in [0o500, 0o100] {
        set(mode);
        if fs::write(format!("{register}/probe"), "").is_ok() {
            // The superuser can remove it.
            return;
        }
        let removed = host.remove_register();
        set(0o700);
        assert!(removed.is_err(), "{mode:o}");
        assert_whole(&register, "sha1");
    }
}

// REQ-INST-004: hooks that run at this moment still write their events, and do not keep the register from going.
#[test]
fn events_that_come_meanwhile_go_with_the_register() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let mut host = host(&code);
    for round in 0..5 {
        assert_eq!(host.ensure_store(), Ok(true));
        fs::create_dir(format!("{register}/events")).unwrap();
        let begin = Instant::now();
        let writes = |writer: u8| {
            let mut n = 0u32;
            while begin.elapsed() < Duration::from_millis(300)
                && fs::write(format!("{register}/events/{writer}-{n}"), "x").is_ok()
            {
                n += 1;
            }
        };
        std::thread::scope(|scope| {
            for writer in 0..4 {
                scope.spawn(move || writes(writer));
            }
            std::thread::sleep(Duration::from_millis(20));
            assert_eq!(host.remove_register(), Ok(()), "{round}");
        });
        assert!(!Path::new(&register).exists());
    }

    // What will not go away by waiting is said at once.
    assert_eq!(host.ensure_store(), Ok(true));
    let closed = format!("{register}/closed");
    fs::create_dir(&closed).unwrap();
    fs::write(format!("{closed}/file"), "x").unwrap();
    let set = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode)).unwrap();
    set(0o500);
    if fs::write(format!("{closed}/probe"), "").is_ok() {
        // The superuser can remove it.
        return set(0o700);
    }
    let begin = Instant::now();
    let removed = host.remove_register();
    set(0o700);
    assert!(removed.is_err());
    assert!(
        begin.elapsed() < Duration::from_secs(5),
        "{:?}",
        begin.elapsed()
    );
}

// REQ-INST-004: a register that is a link to somewhere else is not followed.
#[test]
fn a_register_that_is_a_link_is_not_removed() {
    let (dir, code) = with_repository();
    fs::create_dir(dir.at("elsewhere")).unwrap();
    fs::write(dir.at("elsewhere/file"), "x").unwrap();
    std::os::unix::fs::symlink(dir.at("elsewhere"), format!("{code}/.git/register")).unwrap();
    assert!(host(&code).remove_register().is_err());
    assert_eq!(fs::read(dir.at("elsewhere/file")).unwrap(), b"x");
}

// REQ-STORE-007
#[test]
fn what_an_interrupted_creation_left_is_repaired_and_taken_away() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    fs::create_dir_all(format!("{register}/store.git.new.1.0/objects")).unwrap();
    fs::write(format!("{register}/store.git.new.1.0/HEAD"), "ref:").unwrap();
    fs::create_dir_all(format!("{register}/store.git.new.2.0")).unwrap();
    fs::create_dir(format!("{register}/store.git")).unwrap();
    // The caller may already hold the lock of the store.
    let mut host = host(&code);
    assert_eq!(host.try_lock(&format!("{register}/lock")), Ok(Locked::Held));
    assert_eq!(host.ensure_store(), Ok(true));
    assert_eq!(names(&register), ["lock", "store.git"]);
    assert_whole(&register, "sha1");

    // Also when it appears beside a store that is whole.
    fs::create_dir(format!("{register}/store.git.new.3.0")).unwrap();
    // It goes when the directory is not locked, and a program that another test is starting has that lock for a moment.
    wait_until("only the store", || {
        assert_eq!(host.ensure_store(), Ok(false));
        names(&register) == ["lock", "store.git"]
    });
}

// REQ-STORE-007: a Git that stops half way sees that the store does not have its name yet.
#[test]
fn a_store_that_is_not_finished_does_not_have_the_name() {
    let (dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let body = format!(
        "for arg; do
            case $arg in --git-dir=*) git_dir=${{arg#*=}} ;; init) init=yes ;; esac
        done
        [ -z \"$init\" ] && exec '{}' \"$@\"
        echo 'ref: refs/heads/main' > \"$git_dir/HEAD\"
        [ -e '{register}/store.git' ] && echo there > '{}'
        exit 9",
        real_git(),
        dir.at("mark"),
    );
    let mut stopped = host_with(&code, &[("PATH", &fake_git(&dir, &body))]);
    let (operation, status) = ("init", 9);
    let failed = HostError::GitFailed { operation, status };
    assert_eq!(stopped.ensure_store(), Err(failed));
    assert!(!fs::exists(dir.at("mark")).unwrap());
    assert_eq!(names(&register), [""; 0]);
    assert_eq!(host(&code).ensure_store(), Ok(true));
}

// REQ-STORE-007: a real process, killed at different moments of the creation, alone or with its Git.
#[test]
fn a_creator_that_is_killed_leaves_a_whole_store_or_none() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let before = Footprint::of(&code);
    let mut absent = 0;
    let mut round = 0;
    // On a busy machine many creators can be done before the kill comes. Then there are more of them.
    while round < 25 || (absent == 0 && round < 1000) {
        round += 1;
        let creator = child::start("store", &code);
        std::thread::sleep(Duration::from_millis(2 * (round % 25)));
        if round % 2 == 0 {
            child::kill(creator);
        } else {
            child::kill_with_children(creator);
        }
        if fs::exists(format!("{register}/store.git")).unwrap() {
            assert_whole(&register, "sha1");
        } else {
            absent += 1;
        }
        host(&code).ensure_store().unwrap();
        assert_whole(&register, "sha1");
        // The Git that the killed process had started may still be at work for a moment.
        wait_until("only the store", || {
            assert_eq!(host(&code).ensure_store(), Ok(false));
            names(&register) == ["store.git"]
        });
        fs::remove_dir_all(&register).unwrap();
    }
    assert!(absent > 0, "no creator was killed in time");
    assert_eq!(Footprint::of(&code), before);
}

// REQ-NFR-006, REQ-STORE-007: a failure names the path and leaves nothing half done.
#[test]
fn a_register_that_cannot_be_created_is_an_error() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    fs::write(&register, "in the way").unwrap();
    let error = host(&code).ensure_store().unwrap_err();
    assert!(error.to_string().contains(&register), "{error}");
    assert_eq!(fs::read(&register).unwrap(), b"in the way");
}
