//! Scope: which directories are inside a worktree.

use register_core::capture::scope;
use register_core::record::Scope;

// REQ-CAPTURE-005 (the scope of FORMATS section 3.3): compared by components, and never `repo` when it cannot be told.
#[test]
fn a_session_is_of_the_repository_when_every_directory_is_inside() {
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
