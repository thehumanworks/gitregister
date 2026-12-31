//! The reflogs that say which commits a rebase made (ARCHITECTURE section 5.4).

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::Reflog;
use register_core::event::AbsolutePath;
use register_host::{Host, HostError, Layout, Repo};

use super::standing::git_directory;

/// How many entries are read of each, the newest first.
pub const NEWEST: usize = 10_000;

/// Reads the reflog of the `HEAD` of each of these worktrees. One that cannot be read is left out, and nobody is told: then no commit
/// is taken for one of Git's own, which loses no link.
pub fn reflogs(
    host: &mut impl Host,
    layout: &Layout,
    worktrees: BTreeSet<AbsolutePath>,
) -> BTreeMap<AbsolutePath, Reflog> {
    let mut found = BTreeMap::new();
    for worktree in worktrees {
        if let Some(reflog) = read(host, layout, worktree.as_str()) {
            found.insert(worktree, reflog);
        }
    }
    found
}

fn read(host: &mut impl Host, layout: &Layout, worktree: &str) -> Option<Reflog> {
    let head = head(host, layout, worktree).ok()??;
    let output = host.reflog_actions(&head, NEWEST).ok()?;
    (output.status == 0).then(|| Reflog::parse(&output.stdout))
}

/// The name of the `HEAD` of a worktree. None when there is no such worktree any more.
pub fn head(
    host: &mut impl Host,
    layout: &Layout,
    worktree: &str,
) -> Result<Option<String>, HostError> {
    let directory = git_directory(host, layout, worktree)?;
    Ok(directory.map(|directory| head_of(layout, &directory)))
}

/// What Git prints of the reflog of a `HEAD`: a line for each entry in one of the two forms that the host takes. None when it
/// cannot be read, as before the first commit of a branch.
pub fn printed(host: &mut impl Host, head: &str, format: &str) -> Option<Vec<u8>> {
    let count = format!("--max-count={NEWEST}");
    let args = [
        "log",
        "-g",
        "--no-show-signature",
        "--no-mailmap",
        "-s",
        format,
        &count,
        head,
        "--",
    ];
    let output = host.git(Repo::Code, &args, b"").ok()?;
    (output.status == 0).then_some(output.stdout)
}

/// The name of the `HEAD` of the worktree with this Git directory, which is the same from every worktree of the repository.
pub fn head_of(layout: &Layout, directory: &str) -> String {
    let directory = directory.trim_end_matches('/');
    let linked = directory
        .rsplit_once('/')
        .filter(|(parent, _)| directory != layout.common_dir && parent.ends_with("/worktrees"));
    match linked {
        Some((_, id)) => format!("worktrees/{id}/HEAD"),
        None => "main-worktree/HEAD".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use register_core::ids::CommitId;
    use register_host::fake::{Call, FakeHost};
    use register_host::{GitVersion, ObjectFormat, Output};

    use super::*;

    fn layout(git_dir: &str, common_dir: &str, worktree: Option<&str>) -> Layout {
        Layout {
            common_dir: common_dir.to_string(),
            git_dir: git_dir.to_string(),
            worktree: worktree.map(str::to_string),
            is_bare: worktree.is_none(),
            object_format: ObjectFormat::Sha1,
            git_version: GitVersion {
                major: 2,
                minor: 50,
            },
        }
    }

    fn args(head: &str) -> [&str; 9] {
        let format = "--format=%H %gs";
        let count = "--max-count=10000";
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
    }

    fn commit() -> CommitId {
        CommitId::new(&"a".repeat(40)).unwrap()
    }

    fn answer(status: i32) -> Result<Output, HostError> {
        Ok(Output {
            status,
            stdout: format!("{} rebase (fixup): one\n", commit().as_str()).into(),
            stderr: Vec::new(),
        })
    }

    /// Whether the reflog of a worktree is found when Git gives this answer for the name.
    fn finds(host: &mut FakeHost, layout: &Layout, worktree: &str) -> bool {
        let worktree = AbsolutePath::new(worktree).unwrap();
        let found = reflogs(host, layout, [worktree.clone()].into());
        assert!(host.unexpected().is_empty(), "{:?}", host.unexpected());
        assert_eq!(host.missing(), 0);
        let reflog = found.get(&worktree);
        reflog.is_some_and(|reflog| reflog.is_of_rebase(&commit()))
    }

    // REQ-LINEAGE-001 (ARCHITECTURE sections 5.4 and 7.1): each worktree has a name of its own, wherever the drain runs. The files
    // are those that `git worktree` and `git submodule` make.
    #[test]
    fn the_head_is_that_of_the_worktree() {
        let main = layout("/code/.git", "/code/.git", Some("/code"));
        let linked = layout("/code/.git/worktrees/w", "/code/.git", Some("/w"));
        let bare = layout("/bare", "/bare", None);
        let module = layout("/x/.git/modules/m", "/x/.git/modules/m", Some("/x/m"));
        // Somebody chose the directory himself.
        let apart = layout("/x/worktrees/m", "/x/worktrees/m", Some("/m"));
        let by_environment = layout("/code/.git/worktrees/w", "/code/.git", Some("/tree"));
        for (layout, worktree, file, head) in [
            (&main, "/code", None, "main-worktree/HEAD"),
            (&linked, "/code", None, "main-worktree/HEAD"),
            (
                &main,
                "/w",
                Some("/code/.git/worktrees/w"),
                "worktrees/w/HEAD",
            ),
            (
                &linked,
                "/w",
                Some("/code/.git/worktrees/w"),
                "worktrees/w/HEAD",
            ),
            (
                &main,
                "/w",
                Some("../code/.git/worktrees/w1"),
                "worktrees/w1/HEAD",
            ),
            (&bare, "/w", Some("/bare/worktrees/w"), "worktrees/w/HEAD"),
            (
                &module,
                "/x/m",
                Some("../.git/modules/m"),
                "main-worktree/HEAD",
            ),
            (&apart, "/m", Some("/x/worktrees/m"), "main-worktree/HEAD"),
            (&by_environment, "/tree", None, "worktrees/w/HEAD"),
        ] {
            let mut host = FakeHost::new();
            host.write_file_atomic("/code/.git/HEAD", b"").unwrap();
            if let Some(file) = file {
                let link = format!("gitdir: {file}\n");
                let path = format!("{worktree}/.git");
                host.write_file_atomic(&path, link.as_bytes()).unwrap();
            }
            host.expect(Call::git(Repo::Code, &args(head), b""), answer(0));
            assert!(finds(&mut host, layout, worktree), "{worktree} {file:?}");
        }
    }

    // REQ-CAPTURE-008 (ARCHITECTURE section 5.4): whatever goes wrong, there are no entries, and the other worktrees are read.
    #[test]
    fn a_reflog_that_cannot_be_read_is_left_out() {
        let main = layout("/code/.git", "/code/.git", Some("/code"));
        let failed = || HostError::NotReading {
            command: "log".to_string(),
        };
        for wrong in [answer(128), answer(-1), Err(failed())] {
            let mut host = FakeHost::new();
            host.write_file_atomic("/code/.git/HEAD", b"").unwrap();
            host.expect(
                Call::git(Repo::Code, &args("main-worktree/HEAD"), b""),
                wrong,
            );
            assert!(!finds(&mut host, &main, "/code"));
        }
        // A worktree that is gone, and one whose name Git would read as something else, are not asked about.
        let mut host = FakeHost::new();
        assert!(!finds(&mut host, &main, "/gone"));
        host.write_file_atomic("/w/.git", b"gitdir: /code/.git/worktrees/..\n")
            .unwrap();
        let worktree = AbsolutePath::new("/w").unwrap();
        assert!(reflogs(&mut host, &main, [worktree].into()).is_empty());

        let mut host = FakeHost::new();
        host.write_file_atomic("/code/.git/HEAD", b"").unwrap();
        host.expect(
            Call::git(Repo::Code, &args("main-worktree/HEAD"), b""),
            answer(0),
        );
        let both = ["/code", "/gone"].map(|path| AbsolutePath::new(path).unwrap());
        assert_eq!(reflogs(&mut host, &main, both.into()).len(), 1);
    }
}
