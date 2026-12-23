//! Scope: which directories are inside a worktree.

use register_core::capture::{Neutral, scope};
use register_core::record::Scope;

// REQ-CAPTURE-005 (the scope of FORMATS section 3.3): compared by components, and never `repo` when it cannot be told.
#[test]
fn a_session_is_of_the_repository_when_every_directory_is_inside() {
    let scope = |directories: &[&str], worktrees: &[String]| {
        scope(directories, &[""; 0], worktrees, &Neutral::default())
    };
    let worktrees = ["/work/project".to_string(), "/trees/side/".to_string()];
    let cases: &[(&[&str], Scope)] = &[
        // Nothing shows that it stayed inside.
        (&[], Scope::Mixed),
        (&["/work/project"], Scope::Repo),
        (&["/work/project/"], Scope::Repo),
        (&["//work/./project//a/b"], Scope::Repo),
        (&["/work/project/a", "/trees/side/x"], Scope::Repo),
        (&["/work/project..x/a"], Scope::Mixed),
        (&["/work/project2"], Scope::Mixed),
        (&["/work/project/a", "/work"], Scope::Mixed),
        (&["/"], Scope::Mixed),
        (&[""], Scope::Mixed),
        (&["work/project"], Scope::Mixed),
        (&["."], Scope::Mixed),
        (&["/WORK/project"], Scope::Mixed),
        (&["/work/project/../other"], Scope::Mixed),
        // It looks as if it were inside, and a symbolic link can lead it elsewhere.
        (&["/work/project/link/.."], Scope::Mixed),
        (&["C:\\work\\project"], Scope::Mixed),
    ];
    for (directories, expected) in cases {
        assert_eq!(scope(directories, &worktrees), *expected, "{directories:?}");
    }
    assert_eq!(scope(&["/work/project"], &[]), Scope::Mixed);
    // A worktree that is not an absolute path has nothing inside.
    assert_eq!(scope(&["/a"], &["a".to_string()]), Scope::Mixed);
    assert_eq!(scope(&["/a"], &["/".to_string()]), Scope::Repo);
}

fn texts(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| text.to_string()).collect()
}

// REQ-PRIV-004, REQ-CAPTURE-003, DECISIONS D37: a place in the agent's own directory or in a temporary one counts neither
// as inside nor as outside. One directory has to be inside, and every other place outside makes the session `mixed`.
#[test]
fn a_neutral_place_says_nothing() {
    let worktrees = texts(&["/work/project"]);
    let temporary = [texts(&["/tmp", "/private/tmp"]), texts(&["/var/tmp"])];
    let own = texts(&["/me/.agent", "/disk/agent"]);
    let neutral = Neutral::new(&own, &texts(&["/me"]), &temporary, &worktrees);
    let project: &[&str] = &["/work/project"];
    let cases: &[(&[&str], &[&str], Scope)] = &[
        (project, &["/me/.agent/plans/p.md"], Scope::Repo),
        (
            project,
            &["/tmp/x", "/private/tmp/a/b", "/var/tmp/x"],
            Scope::Repo,
        ),
        (project, &["/tmp"], Scope::Repo),
        (project, &["//tmp/./x/"], Scope::Repo),
        (
            &["/work/project", "/tmp/x"],
            &["/work/project/a"],
            Scope::Repo,
        ),
        (&["/tmp/x", "/work/project"], &[], Scope::Repo),
        // Another place, also beside a neutral one.
        (project, &["/work/other/x"], Scope::Mixed),
        (project, &["/me/notes.md"], Scope::Mixed),
        (project, &["/tmp/x", "/me/notes.md"], Scope::Mixed),
        (&["/work/project", "/me"], &["/tmp/x"], Scope::Mixed),
        (&["/me", "/work/project"], &[], Scope::Mixed),
        // By whole names only.
        (project, &["/tmpx"], Scope::Mixed),
        (project, &["/tmpx/a"], Scope::Mixed),
        (project, &["/me/.agents/x"], Scope::Mixed),
        (project, &["/var"], Scope::Mixed),
        (project, &["tmp/x"], Scope::Mixed),
        (project, &["/TMP/x"], Scope::Mixed),
        // A link can stand before `..`.
        (project, &["/tmp/x/../y"], Scope::Mixed),
        // Nothing shows that it was in the repository. A file does not.
        (&["/tmp/x"], &[], Scope::Mixed),
        (&["/me/.agent"], &["/work/project/a"], Scope::Mixed),
        (&[], &["/tmp/x"], Scope::Mixed),
        // Agents keep checkouts of projects there.
        (project, &["/me/.agent/worktrees/one/x"], Scope::Mixed),
        (project, &["/disk/agent/worktrees/one/x"], Scope::Mixed),
        (project, &["/me/.agent/worktrees"], Scope::Mixed),
        (project, &["/me/.agent/worktrees2/x"], Scope::Repo),
        (project, &["/me/.agent/notes/worktrees/x"], Scope::Repo),
        (project, &["/tmp/worktrees/x"], Scope::Repo),
    ];
    for (directories, files, expected) in cases {
        let found = scope(directories, files, &worktrees, &neutral);
        assert_eq!(found, *expected, "{directories:?} {files:?}");
    }
}

// REQ-PRIV-004, DECISIONS D37: a temporary directory that a worktree lies in is a place like any other, by all of its names.
// The others stay what they are.
#[test]
fn a_temporary_directory_with_a_worktree_is_not_neutral() {
    let agent = texts(&["/me/.agent"]);
    let temporary = [
        texts(&["/tmp", "/private/tmp"]),
        texts(&["/var/tmp", "/private/var/tmp"]),
    ];
    let of = |worktrees: &[&str], file: &str| {
        let worktrees = texts(worktrees);
        let neutral = Neutral::new(&agent, &[], &temporary, &worktrees);
        scope(
            &["/w"],
            &[file],
            &[&texts(&["/w"])[..], &worktrees].concat(),
            &neutral,
        )
    };
    for (worktrees, file, expected) in [
        (&["/w"][..], "/tmp/other/x", Scope::Repo),
        (&["/tmp/one"], "/tmp/other/x", Scope::Mixed),
        (&["/tmp/one"], "/private/tmp/other/x", Scope::Mixed),
        (&["/private/tmp/one"], "/tmp/other/x", Scope::Mixed),
        (
            &["/w", "/private/tmp/deep/one"],
            "/tmp/other/x",
            Scope::Mixed,
        ),
        (&["/tmp"], "/private/tmp/x", Scope::Mixed),
        (&["/tmp/one"], "/tmp/one/x", Scope::Repo),
        (&["/tmp/one"], "/private/var/tmp/x", Scope::Repo),
        (&["/tmp/one"], "/me/.agent/x", Scope::Repo),
        (&["/tmpx/one"], "/tmp/other/x", Scope::Repo),
    ] {
        assert_eq!(of(worktrees, file), expected, "{worktrees:?} {file}");
    }
}

// REQ-PRIV-004: a name that is no absolute path, or that `..` makes uncertain, names no neutral directory.
#[test]
fn only_an_absolute_name_is_neutral() {
    let worktrees = texts(&["/w"]);
    for name in ["", "tmp", "./tmp", "../tmp", "/x/../tmp", "/tmp/.."] {
        let names = texts(&[name]);
        for neutral in [
            Neutral::new(&names, &[], &[], &worktrees),
            Neutral::new(&[], &[], std::slice::from_ref(&names), &worktrees),
        ] {
            assert_eq!(neutral, Neutral::default(), "{name}");
            let found = scope(&["/w"], &["/tmp/x"], &worktrees, &neutral);
            assert_eq!(found, Scope::Mixed, "{name}");
        }
    }
}

// REQ-PRIV-004, DECISIONS D37: a variable can name any directory as the agent's. One that holds the home directory or a
// worktree of the repository, by any of its names, is a place like any other.
#[test]
fn too_wide_a_directory_of_an_agent_is_not_neutral() {
    let of = |agent: &[&str], home: &[&str], worktrees: &[&str], file: &str| {
        let worktrees = texts(worktrees);
        let neutral = Neutral::new(&texts(agent), &texts(home), &[], &worktrees);
        scope(&worktrees[..1], &[file], &worktrees, &neutral)
    };
    let own: &[&str] = &["/me/.agent", "/disk/agent"];
    let home: &[&str] = &["/me", "/disk/me"];
    for (agent, home, worktrees, file, expected) in [
        (own, home, &["/w"][..], "/me/.agent/x", Scope::Repo),
        (own, &[], &["/w"], "/disk/agent/x", Scope::Repo),
        // The home directory, or above it.
        (&["/me"], home, &["/w"], "/me/x", Scope::Mixed),
        (&["/me/"], home, &["/w"], "/me/x", Scope::Mixed),
        (&["/a", "/disk/me"], home, &["/w"], "/a/x", Scope::Mixed),
        (&["/a", "/disk"], home, &["/w"], "/a/x", Scope::Mixed),
        (&["/"], home, &["/w"], "/x", Scope::Mixed),
        (&["/m"], home, &["/w"], "/m/x", Scope::Repo),
        // A worktree in it, which is itself inside.
        (own, home, &["/me/.agent/one"], "/me/.agent/x", Scope::Mixed),
        (
            own,
            home,
            &["/w", "/disk/agent/one"],
            "/me/.agent/x",
            Scope::Mixed,
        ),
        (own, home, &["/me/.agent"], "/disk/agent/x", Scope::Mixed),
        (own, home, &["/me/.agent"], "/me/.agent/x", Scope::Repo),
        (
            own,
            home,
            &["/me/.agent/worktrees/a"],
            "/me/.agent/worktrees/a/x",
            Scope::Repo,
        ),
        (
            own,
            home,
            &["/me/.agent/worktrees/a"],
            "/me/.agent/worktrees/b/x",
            Scope::Mixed,
        ),
        // But for one where agents put the worktrees that they make. What is beside it there is another place.
        (
            own,
            home,
            &["/w", "/me/.agent/worktrees/a"],
            "/me/.agent/x",
            Scope::Repo,
        ),
        (
            own,
            home,
            &["/me/.agent/worktrees/a"],
            "/disk/agent/x",
            Scope::Repo,
        ),
        (
            own,
            home,
            &["/w", "/disk/agent/worktrees/a/deep"],
            "/me/.agent/x",
            Scope::Repo,
        ),
        (
            own,
            home,
            &["/w", "/me/.agent/worktrees/a"],
            "/me/.agent/worktrees/b/x",
            Scope::Mixed,
        ),
        (
            own,
            home,
            &["/w", "/me/.agent/worktrees2/a"],
            "/me/.agent/x",
            Scope::Mixed,
        ),
        (
            own,
            home,
            &["/me/.agent/worktrees/a", "/me/.agent/b"],
            "/me/.agent/x",
            Scope::Mixed,
        ),
        (&["/a"], &["/a/worktrees/me"], &["/w"], "/a/x", Scope::Mixed),
    ] {
        let found = of(agent, home, worktrees, file);
        assert_eq!(found, expected, "{agent:?} {worktrees:?} {file}");
    }
}
