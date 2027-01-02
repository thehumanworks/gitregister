//! Which repository a directory and an environment name.

use std::fs;

use register_host::{
    GitVersion, HookPlace, Host, HostError, LOCAL_ENV_VARS, Layout, OLDEST_GIT, ObjectFormat,
    RealHost, Repo,
};

use crate::support::{Footprint, TempDir, git, make_repository};
use crate::{fake_git, host, host_with, real_git, wait_until, with_repository};

fn discover(cwd: &str) -> Result<Layout, HostError> {
    host(cwd).discover()
}

/// A `git` that prints `version` and then `answer`, both in the notation of `printf`. The `--` is for an answer that begins
/// with a `-`: without it most shells print nothing and fail.
fn answering_git(dir: &TempDir, version: &str, answer: &str) -> String {
    let body = format!(
        "if [ \"$1\" = version ]; then printf -- '{version}'; else printf -- '{answer}'; fi"
    );
    fake_git(dir, &body)
}

// REQ-STORE-003
#[test]
fn the_main_worktree_is_found_from_its_top_and_from_below() {
    let (_dir, code) = with_repository();
    let layout = discover(&code).unwrap();
    assert_eq!(layout.common_dir, format!("{code}/.git"));
    assert_eq!(layout.git_dir, format!("{code}/.git"));
    assert_eq!(layout.worktree.as_deref(), Some(code.as_str()));
    assert_eq!(layout.register(), format!("{code}/.git/register"));
    assert_eq!(layout.store(), format!("{code}/.git/register/store.git"));
    assert_eq!(layout.object_format, ObjectFormat::Sha1);
    assert!(!layout.is_bare);
    assert!(
        layout.git_version
            >= GitVersion {
                major: 2,
                minor: 34
            }
    );
    assert_eq!(discover(&format!("{code}/sub")).unwrap(), layout);
}

// REQ-STORE-003
#[test]
fn linked_worktrees_share_the_register_of_the_main_one() {
    let (dir, code) = with_repository();
    let linked = dir.at("linked");
    git(&code, &["worktree", "add", "-q", &linked, "side"]);
    let main = discover(&code).unwrap();
    let layout = discover(&linked).unwrap();
    assert_eq!(layout.common_dir, main.common_dir);
    assert_eq!(layout.store(), main.store());
    assert_eq!(layout.git_dir, format!("{code}/.git/worktrees/linked"));
    assert_eq!(layout.worktree, Some(linked));
}

// REQ-STORE-003
#[test]
fn a_bare_repository_and_the_inside_of_a_git_directory_have_no_worktree() {
    let (dir, code) = with_repository();
    let bare = dir.at("bare");
    git(&code, &["clone", "-q", "--bare", ".", &bare]);
    let layout = discover(&bare).unwrap();
    assert!(layout.is_bare);
    assert_eq!(layout.common_dir, bare);
    assert_eq!(layout.worktree, None);

    let inside = discover(&format!("{code}/.git/refs")).unwrap();
    assert!(!inside.is_bare);
    assert_eq!(inside.common_dir, format!("{code}/.git"));
    assert_eq!(inside.worktree, None);
}

// REQ-STORE-003
#[test]
fn a_submodule_is_a_repository_of_its_own() {
    let (dir, code) = with_repository();
    let library = dir.at("library");
    make_repository(&library, "sha1");
    let add = ["-c", "protocol.file.allow=always", "submodule", "add"];
    git(&code, &[&add[..], &["-q", &library, "module"]].concat());
    let layout = discover(&format!("{code}/module")).unwrap();
    assert_eq!(layout.common_dir, format!("{code}/.git/modules/module"));
    assert_eq!(layout.git_dir, layout.common_dir);
    assert_eq!(layout.worktree, Some(format!("{code}/module")));
}

// REQ-STORE-003
#[test]
fn the_object_format_is_the_one_of_the_repository() {
    let dir = TempDir::new();
    make_repository(&dir.at("code"), "sha256");
    let layout = discover(&dir.at("code")).unwrap();
    assert_eq!(layout.object_format, ObjectFormat::Sha256);
}

// REQ-STORE-003: inside a hook Git names the repository with GIT_DIR, often as a relative path.
#[test]
fn the_environment_names_the_repository() {
    let (dir, code) = with_repository();
    let other = dir.at("other");
    make_repository(&other, "sha1");

    let there = host_with(
        &code,
        &[("GIT_DIR", ".git"), ("GIT_INDEX_FILE", ".git/index")],
    )
    .discover()
    .unwrap();
    assert_eq!(there, discover(&code).unwrap());

    let git_dir = format!("{other}/.git");
    let both = [("GIT_DIR", git_dir.as_str()), ("GIT_WORK_TREE", &other)];
    assert_eq!(
        host_with(&code, &both).discover().unwrap(),
        discover(&other).unwrap()
    );
}

// REQ-STORE-003
#[test]
fn a_directory_outside_any_repository_is_an_error_that_says_so() {
    let dir = TempDir::new();
    let directory = dir.path().to_str().unwrap().to_string();
    let error = discover(&directory).unwrap_err();
    assert_eq!(error, HostError::NotARepository { directory });

    // The message of Git is read, so it must not come in the language of the user.
    let body = "[ \"$1\" = version ] && echo git version 2.56.1 && exit
        if [ \"$LC_ALL\" = C ]; then echo 'fatal: not a git repository' >&2
        else echo 'fatal: kein Git-Repository' >&2; fi; exit 128";
    let german = [("PATH", &*fake_git(&dir, body)), ("LC_ALL", "de_DE.UTF-8")];
    let error = host_with(dir.path(), &german).discover().unwrap_err();
    assert!(
        matches!(error, HostError::NotARepository { .. }),
        "{error:?}"
    );
}

// REQ-STORE-003: the variable is the one Git's own tests use to play another user.
#[test]
fn a_repository_of_another_user_is_refused_with_the_name_of_the_setting() {
    let (_dir, code) = with_repository();
    let another = [("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")];
    let error = host_with(&code, &another).discover().unwrap_err();
    assert!(matches!(error, HostError::NotTrusted { .. }), "{error:?}");
    assert!(error.to_string().contains("safe.directory"));
}

// REQ-STORE-003
#[test]
fn a_repository_that_git_cannot_read_is_an_error_of_its_own() {
    let (_dir, code) = with_repository();
    fs::write(format!("{code}/.git/config"), "[core\n").unwrap();
    let error = discover(&code).unwrap_err();
    assert!(matches!(
        error,
        HostError::GitFailed {
            operation: "rev-parse",
            status: 128
        }
    ));
}

// REQ-STORE-003: such a path cannot be written into an event or a state file (FORMATS section 6).
#[test]
fn a_path_that_cannot_be_recorded_is_refused() {
    let dir = TempDir::new();
    let unsupported = |cwd: &str, path: &str| {
        let error = host_with(cwd, &[("PATH", path)]).discover().unwrap_err();
        assert!(
            matches!(error, HostError::UnsupportedPath { .. }),
            "{error:?}"
        );
    };

    let real = std::env::var("PATH").unwrap();
    for name in ["two\nlines", "at the end\n"] {
        let code = dir.at(name);
        make_repository(&code, "sha1");
        unsupported(&code, &real);
        git(
            &code,
            &["clone", "-q", "--bare", ".", &format!("{code}/bare")],
        );
        unsupported(&format!("{code}/bare"), &real);
    }

    // Not every filesystem can hold a name that is not UTF-8, so Git's answer is made up here.
    let answer = r"false\nsha1\n/\377/.git\n/\377/.git\n/\377\n";
    let path = answering_git(&dir, "git version 2.56.1", answer);
    unsupported("/", &path);
}

// REQ-NFR-001: Git 2.34 or later is the one dependency.
#[test]
fn a_missing_old_or_unknown_git_is_an_error_each() {
    let dir = TempDir::new();
    let with = |path: &str| host_with(dir.path(), &[("PATH", path)]).discover();
    assert_eq!(with(&dir.at("empty")), Err(HostError::GitNotFound));
    assert_eq!(with(""), Err(HostError::GitNotFound));

    let old = answering_git(&dir, "git version 2.33.8", "");
    let version = GitVersion {
        major: 2,
        minor: 33,
    };
    let error = with(&old).unwrap_err();
    assert_eq!(error, HostError::GitTooOld(version));
    assert!(error.to_string().contains("2.33") && error.to_string().contains("2.34"));
    let odd = answering_git(&dir, "not a version", "");
    assert_eq!(with(&odd), Err(HostError::GitVersionUnknown));
    // The second does not know the first question, whatever its version says, and repeats it.
    let repeated = r"--path-format=absolute\nfalse\nsha1\n.git\n.git\n/x\n";
    for answer in ["", repeated] {
        let oldest = answering_git(&dir, "git version 2.34.0", answer);
        let answer = with(&oldest);
        assert!(
            matches!(answer, Err(HostError::GitFailed { .. })),
            "{answer:?}"
        );
    }
}

// REQ-NFR-008: a repository can hold a program called git, and PATH can hold relative entries.
#[test]
fn git_is_never_taken_from_a_relative_entry_of_the_path() {
    let (dir, code) = with_repository();
    let bin = fake_git(&dir, &format!("exec '{}' \"$@\"", real_git()));
    assert!(host_with(&code, &[("PATH", &bin)]).discover().is_ok());
    // The same directory, from the working directory of this process and from that of the host.
    let here = std::env::current_dir().unwrap();
    let up = "../".repeat(here.components().count());
    let from_process = format!("{up}{}", bin.trim_start_matches('/'));
    assert!(fs::exists(format!("{from_process}/git")).unwrap());
    for path in [from_process.as_str(), "../bin", ".", "", ":"] {
        let found = host_with(&code, &[("PATH", path)]).discover();
        assert_eq!(found, Err(HostError::GitNotFound), "{path:?}");
    }
}

// REQ-NFR-001
#[test]
fn versions_are_read_or_refused() {
    let version = |major, minor| Some(GitVersion { major, minor });
    for (text, expected) in [
        ("git version 2.56.1\n", version(2, 56)),
        ("git version 2.39.5 (Apple Git-154)\n", version(2, 39)),
        ("git version 2.45.0.windows.1\n", version(2, 45)),
        ("git version 2.47.0-rc1\n", version(2, 47)),
        ("git version 3.0\n", version(3, 0)),
        ("git version 2.51.GIT\n", version(2, 51)),
        ("git version 2\n", None),
        ("git version 2.\n", None),
        ("git version 2.x\n", None),
        ("git version .34\n", None),
        ("git version +2.+40\n", None),
        ("git version 99999999999.1\n", None),
        ("git version\n", None),
        ("hub version 2.56.1\n", None),
        ("", None),
    ] {
        assert_eq!(GitVersion::parse(text.as_bytes()), expected, "{text:?}");
    }
    assert_eq!(GitVersion::parse(b"git version 2.5\xff"), None);
    assert!(version(3, 0) > version(2, 56) && version(2, 9) < version(2, 34));
}

// REQ-STORE-004
#[test]
fn finding_a_repository_changes_nothing_in_it() {
    let (_dir, code) = with_repository();
    let before = Footprint::of(&code);
    discover(&code).unwrap();
    assert_eq!(Footprint::of(&code), before);
    assert!(!fs::exists(format!("{code}/.git/register")).unwrap());
}

/// What a hook in `cwd` is told, with the commit of `HEAD`.
fn for_hook(cwd: &str) -> Result<HookPlace, HostError> {
    host(cwd).discover_for_hook(None, true)
}

// REQ-NFR-004, REQ-STORE-003: one run of Git gives a hook the same repository as the two runs of a command, and the commit.
#[test]
fn a_hook_finds_the_same_repository_with_one_run_of_git() {
    let (dir, code) = with_repository();
    let (linked, bare, long) = (dir.at("linked"), dir.at("bare"), dir.at("long"));
    git(&code, &["worktree", "add", "-q", &linked, "side"]);
    git(&code, &["clone", "-q", "--bare", ".", &bare]);
    make_repository(&long, "sha256");
    let (sub, inside) = (format!("{code}/sub"), format!("{code}/.git/refs"));
    let body = format!(
        "echo \"$1 $2 $3\" >> '{}'; exec '{}' \"$@\"",
        dir.at("calls"),
        real_git()
    );
    let counted = fake_git(&dir, &body);
    for cwd in [&code, &sub, &linked, &bare, &long, &inside] {
        let expected = Layout {
            git_version: OLDEST_GIT,
            ..discover(cwd).unwrap()
        };
        let head = git(cwd, &["rev-parse", "HEAD"]);
        let place = host_with(cwd, &[("PATH", &counted)]).discover_for_hook(None, true);
        let place = place.unwrap();
        assert_eq!(place.layout, expected, "{cwd}");
        assert_eq!(place.head.unwrap().as_str(), head.trim_end(), "{cwd}");
        assert!(!place.has_unsupported_worktree);
        let calls = fs::read_to_string(dir.at("calls")).unwrap();
        assert_eq!(calls, format!("-C {cwd} rev-parse\n"));
        fs::remove_file(dir.at("calls")).unwrap();

        // From elsewhere, and without the commit. The host then works on that repository.
        let mut host = host("/");
        let place = host.discover_for_hook(Some(cwd), false).unwrap();
        assert_eq!((place.layout, place.head), (expected, None), "{cwd}");
        let answer = host.git(Repo::Code, &["rev-parse", "HEAD"], b"").unwrap();
        assert_eq!(answer.stdout, head.as_bytes(), "{cwd}");
    }
}

/// The Git on the `PATH`, and the oldest one that is supported if there is one to test with.
fn gits() -> Vec<String> {
    let old = std::env::var("GITREGISTER_OLD_GIT").ok();
    [real_git()].into_iter().chain(old).collect()
}

// REQ-CAPTURE-009, REQ-PRIV-004, REQ-STORE-003 (ARCHITECTURE section 7.1): the variables that tie Git to a repository say how
// an agent was started. A directory that somebody names is looked up without them, whatever they say. A hook of Git names
// none, and its repository is that of `GIT_DIR`.
#[test]
fn a_named_directory_is_looked_up_without_the_variables_of_git() {
    let (dir, code) = with_repository();
    let (linked, other, plain) = (dir.at("linked"), dir.at("other"), dir.at("plain"));
    git(&code, &["worktree", "add", "-q", &linked, "side"]);
    make_repository(&other, "sha256");
    fs::create_dir(&plain).unwrap();
    let sub = format!("{code}/sub");
    let (named, of_linked) = (
        format!("{other}/.git"),
        format!("{code}/.git/worktrees/linked"),
    );
    let each: Vec<(&str, &str)> = LOCAL_ENV_VARS.map(|name| (name, "/no/such")).to_vec();
    for git in gits() {
        let path = git.rsplit_once('/').unwrap().0;
        let found = |env: &[(&str, &str)], cwd: &str, named: Option<&str>| {
            let env = [&[("PATH", path)], env].concat();
            let place = host_with(cwd, &env).discover_for_hook(named, false);
            place.map(|place| (place.layout.git_dir, place.layout.worktree))
        };
        for env in [
            &[("GIT_DIR", named.as_str())][..],
            &[("GIT_DIR", &named), ("GIT_WORK_TREE", &other)],
            // As Git sets it for an alias in a linked worktree.
            &[("GIT_DIR", &of_linked), ("GIT_PREFIX", "")],
            &[("GIT_WORK_TREE", &other)],
            &[("GIT_COMMON_DIR", &named)],
            &[
                ("GIT_CONFIG_COUNT", "1"),
                ("GIT_CONFIG_KEY_0", "core.worktree"),
                ("GIT_CONFIG_VALUE_0", &other),
            ],
            &[("GIT_CONFIG_COUNT", "x")],
            &each,
        ] {
            for (place, git_dir, worktree) in [
                (&code, format!("{code}/.git"), &code),
                (&sub, format!("{code}/.git"), &code),
                (&linked, of_linked.clone(), &linked),
                (&other, named.clone(), &other),
            ] {
                let expected = Ok((git_dir, Some(worktree.clone())));
                assert_eq!(found(env, "/", Some(place)), expected, "{place} {env:?}");
                assert_eq!(found(env, &other, Some(place)), expected);
            }
            assert!(found(env, &code, Some(&plain)).is_err(), "{env:?}");
        }
        for (env, cwd) in [
            (
                &[("GIT_DIR", named.as_str()), ("GIT_WORK_TREE", &other)][..],
                &code,
            ),
            (&[("GIT_DIR", ".git")], &other),
        ] {
            let expected = Ok((named.clone(), Some(other.clone())));
            assert_eq!(found(env, cwd, None), expected);
        }
        let of_git = found(&[("GIT_DIR", &of_linked)], &linked, None);
        assert_eq!(of_git, Ok((of_linked.clone(), Some(linked.clone()))));
    }
}

// REQ-CAPTURE-009, REQ-STORE-003, REQ-NFR-004: a hook that has looked at several places goes back to one without a run of Git,
// and what it runs and starts from there has the directory and the environment that a new look would have given it.
#[test]
fn a_hook_goes_back_to_a_place_that_it_looked_at() {
    let (dir, code) = with_repository();
    let (linked, other, bare) = (dir.at("linked"), dir.at("other"), dir.at("bare"));
    git(&code, &["worktree", "add", "-q", &linked, "side"]);
    git(&code, &["clone", "-q", "--bare", ".", &bare]);
    make_repository(&other, "sha256");
    let sub = format!("{code}/sub");
    // Words of the shell alone: no other program is on the `PATH`.
    let show = "pwd -P; export -p";
    let calls = dir.at("calls");
    let body = format!(
        "{{ echo \"$*\"; {show}; }} >> '{calls}'; exec '{}' \"$@\"",
        real_git()
    );
    let counted = fake_git(&dir, &body);
    // What the environment names is none of the places that are looked at.
    let named = format!("{other}/.git");
    let places = [&code, &sub, &linked, &other, &bare];
    for env in [
        vec![("PATH", counted.as_str())],
        vec![("PATH", counted.as_str()), ("GIT_DIR", &named)],
    ] {
        // What the host does with Git, and what a program that it starts sees.
        let shows = |mut host: RealHost| {
            fs::write(&calls, "").unwrap();
            for repo in [Repo::Code, Repo::Store] {
                let _ = host.git(repo, &["rev-parse", "HEAD"], b"");
            }
            let said = dir.at("said");
            let script = format!("{{ {show}; echo the end; }} > '{said}'");
            host.spawn_detached(&["-c", &script]).unwrap();
            let is_done =
                || fs::read_to_string(&said).is_ok_and(|said| said.ends_with("the end\n"));
            wait_until("the program", is_done);
            let seen = fs::read_to_string(&said).unwrap();
            fs::remove_file(&said).unwrap();
            // The working directory of a relative path, too.
            let here = host.absolute("x").unwrap();
            (seen, fs::read_to_string(&calls).unwrap(), here)
        };
        for place in places {
            let mut fresh = host_with("/", &env);
            fresh.discover_for_hook(Some(place), false).unwrap();
            let layout = fresh.discover().unwrap();
            let without = host("/").discover_for_hook(Some(place), false);
            assert_eq!(layout, without.unwrap().layout, "{place} {env:?}");

            let mut back = host_with("/", &env);
            for one in places {
                back.discover_for_hook(Some(one), false).unwrap();
            }
            assert!(back.discover_for_hook(Some("/no/such"), false).is_err());
            fs::write(&calls, "").unwrap();
            assert!(back.return_to(place));
            assert_eq!(back.discover().unwrap(), layout, "{place}");
            assert_eq!(fs::read_to_string(&calls).unwrap(), "", "{place}");
            assert_eq!(shows(back), shows(fresh), "{place}");
        }
    }

    // What a hook of Git finds in a directory is not what the directory says.
    let mut host = host_with(&code, &[("GIT_DIR", &named), ("GIT_WORK_TREE", &other)]);
    let place = host.discover_for_hook(None, false).unwrap();
    assert_eq!(place.layout.common_dir, named);
    assert!(!host.return_to(&code));

    // It is no other way to name a repository.
    let mut host = crate::host("/");
    assert!(!host.return_to(&code));
    assert!(host.discover_for_hook(Some("/no/such"), false).is_err());
    assert!(!host.return_to("/no/such"));
    host.discover_for_hook(Some(&code), false).unwrap();
    assert!(!host.return_to(&other) && !host.return_to(&linked));
    assert_eq!(host.discover().unwrap().common_dir, format!("{code}/.git"));
}

// REQ-STORE-003, REQ-CAPTURE-008
#[test]
fn a_hook_without_a_repository_is_told_so() {
    let (dir, code) = with_repository();
    let outside = dir.path().to_str().unwrap();
    assert!(for_hook(outside).is_err());
    assert!(for_hook("/no/such/directory").is_err());
    let without_git = host_with(&code, &[("PATH", "")]).discover_for_hook(None, true);
    assert_eq!(without_git, Err(HostError::GitNotFound));
    // Without a commit there is a repository all the same, and a hook that asks for the commit gets an error.
    let new = dir.at("new");
    git("/", &["init", "-q", &new]);
    assert!(host(&new).discover_for_hook(None, false).is_ok());
    assert!(for_hook(&new).is_err());
}

// REQ-STORE-003, FORMATS section 6: a worktree at a path that cannot be recorded has a repository whose log can say so.
// The repository itself at such a path has none.
#[test]
fn a_hook_tells_a_bad_worktree_from_a_bad_repository() {
    let (dir, code) = with_repository();
    let linked = dir.at("two\nlines");
    git(&code, &["worktree", "add", "-q", &linked, "side"]);
    let place = for_hook(&linked).unwrap();
    assert!(place.has_unsupported_worktree);
    assert_eq!(place.layout.worktree, None);
    assert_eq!(place.layout.common_dir, format!("{code}/.git"));

    let unsupported = |answer: Result<HookPlace, HostError>| {
        let is_so = matches!(answer, Err(HostError::UnsupportedPath { .. }));
        assert!(is_so, "{answer:?}");
    };
    for name in ["a\nb", "at the end\n"] {
        let code = dir.at(name);
        make_repository(&code, "sha1");
        unsupported(host(&code).discover_for_hook(None, false));
        let bare = format!("{code}/bare");
        git(&code, &["clone", "-q", "--bare", ".", &bare]);
        unsupported(host(&bare).discover_for_hook(None, false));
        // The line of the commit is then one of a path.
        assert!(for_hook(&code).is_err());
    }

    // Not every filesystem can hold a name that is not UTF-8, so Git's answers are made up here.
    let made_up = |answer: &str| {
        let path = answering_git(&dir, "", answer);
        host_with("/", &[("PATH", &path)]).discover_for_hook(None, false)
    };
    unsupported(made_up(r"false\nsha1\n/\377/.git\n/\377/.git\n/\377\n"));
    let place = made_up(r"false\nsha1\n/x/.git\n/x/.git/worktrees/y\n/\377\n").unwrap();
    assert!(place.has_unsupported_worktree);
    // A Git that does not know the first question repeats it.
    let old = made_up(r"--path-format=absolute\nfalse\nsha1\n.git\n.git\n/x\n");
    assert!(matches!(old, Err(HostError::GitFailed { .. })), "{old:?}");
}
