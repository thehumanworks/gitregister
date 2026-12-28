//! Where the worktrees of a repository are.

use register_host::{EntryKind, Host, HostError, Layout};

use crate::config::Config;
use crate::place::list;
use crate::real_paths::RealPaths;

/// The most bytes in a file that says where a worktree is.
const MAX_GITDIR: u64 = 64 * 1024;

/// The directories of all worktrees, the main one too, in absolute form: as they are written, and by their real names.
///
/// `git worktree list` is not among the commands that may run on the user's repository, so this reads the files that it
/// reads. One that says nothing useful is passed over: a session in that worktree then counts as one that worked
/// elsewhere, which shares less and not more.
pub fn all(
    host: &mut impl Host,
    layout: &Layout,
    config: &Config,
    paths: &mut RealPaths,
) -> Result<Vec<String>, HostError> {
    let mut found: Vec<String> = layout.worktree.iter().cloned().collect();
    let common = &layout.common_dir;
    if !config.is_core_bare {
        match &config.core_worktree {
            Some(path) => found.push(join(common, path)),
            None => found.extend(common.strip_suffix("/.git").map(root)),
        }
    }
    found.extend(linked(host, layout)?.into_iter().map(|one| one.worktree));
    let real = found.iter().filter_map(|path| paths.certain(host, path));
    let real: Vec<String> = real.collect();
    found.extend(real);
    found.sort();
    found.dedup();
    Ok(found)
}

/// A linked worktree as the repository knows it. Its directory can be gone.
pub struct Linked {
    /// Where the repository keeps what is the worktree's own, such as its `HEAD`.
    pub git_dir: String,
    /// The directory of the worktree, in absolute form as it is written.
    pub worktree: String,
}

/// The linked worktrees of a repository. One of which the file says nothing useful is passed over.
pub fn linked(host: &mut impl Host, layout: &Layout) -> Result<Vec<Linked>, HostError> {
    let all = format!("{}/worktrees", layout.common_dir);
    let entries = list(host, &all)?.map_or(Vec::new(), |listing| listing.entries);
    let mut found = Vec::new();
    for entry in entries {
        if entry.kind != EntryKind::Dir {
            continue;
        }
        let git_dir = format!("{all}/{}", entry.name);
        let Ok(file) = host.read_file(&format!("{git_dir}/gitdir"), MAX_GITDIR) else {
            continue;
        };
        // It names the file `.git` at the top of the worktree.
        let path = String::from_utf8(file).ok();
        let path = path.as_deref().map(|path| path.trim_end_matches('\n'));
        if let Some(top) = path.and_then(|path| path.strip_suffix("/.git")) {
            let worktree = match path.is_some_and(|path| path.starts_with('/')) {
                true => root(top),
                false => join(&git_dir, top),
            };
            found.push(Linked { git_dir, worktree });
        }
    }
    Ok(found)
}

/// The real name of each path. One that is not certain stays as it is written, which is outside of every worktree.
pub fn resolve(host: &mut impl Host, written: &[String], paths: &mut RealPaths) -> Vec<String> {
    let real = written.iter().map(|path| {
        let real = paths.certain(host, path);
        real.unwrap_or_else(|| path.clone())
    });
    real.collect()
}

/// A path that is taken from `directory`, unless it is absolute.
fn join(directory: &str, path: &str) -> String {
    if path.starts_with('/') {
        path.to_string()
    } else {
        format!("{directory}/{path}")
    }
}

/// What is left of `/.git` is the root and not nothing.
fn root(top: &str) -> String {
    if top.is_empty() { "/" } else { top }.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::without_repository;
    use register_host::fake::FakeHost;
    use register_host::{GitVersion, ObjectFormat};

    // REQ-CAPTURE-005: the scope of a session is decided by all worktrees, whichever of them the command runs in.
    #[test]
    fn every_worktree_is_found() {
        let layout = |common: &str, worktree: Option<&str>| Layout {
            common_dir: common.to_string(),
            git_dir: common.to_string(),
            worktree: worktree.map(str::to_string),
            is_bare: false,
            object_format: ObjectFormat::Sha1,
            git_version: GitVersion {
                major: 2,
                minor: 50,
            },
        };
        let mut host = FakeHost::new();
        for (name, content) in [
            ("one", "/trees/one/.git\n"),
            ("two", "../../../../trees/two/.git\n"),
            ("damaged", "nothing\n"),
            ("top", "/.git\n"),
        ] {
            let path = format!("/w/p/.git/worktrees/{name}/gitdir");
            host.write_file_atomic(&path, content.as_bytes()).unwrap();
        }
        host.write_file_atomic("/w/p/.git/worktrees/empty/HEAD", b"x")
            .unwrap();
        host.write_file_atomic("/w/p/.git/worktrees/file", b"/x/.git\n")
            .unwrap();
        let mut config = without_repository().unwrap();
        let two = "/w/p/.git/worktrees/two/../../../../trees/two";
        let at = layout("/w/p/.git", Some("/trees/one"));
        let expected = ["/", "/trees/one", "/w/p", two, "/w/trees/two"];
        assert_eq!(
            all(&mut host, &at, &config, &mut RealPaths::default()).unwrap(),
            expected
        );

        config.core_worktree = Some("../../else".to_string());
        let expected = [
            "/",
            "/trees/one",
            "/w/else",
            "/w/p/.git/../../else",
            two,
            "/w/trees/two",
        ];
        assert_eq!(
            all(&mut host, &at, &config, &mut RealPaths::default()).unwrap(),
            expected
        );

        config.is_core_bare = true;
        let expected = ["/", "/trees/one", two, "/w/trees/two"];
        assert_eq!(
            all(&mut host, &at, &config, &mut RealPaths::default()).unwrap(),
            expected
        );

        config = without_repository().unwrap();
        let of = |common, host: &mut _| {
            all(
                host,
                &layout(common, None),
                &config,
                &mut RealPaths::default(),
            )
            .unwrap()
        };
        assert_eq!(of("/w/other.git", &mut host), [""; 0]);
        assert_eq!(of("/.git", &mut host), ["/"]);
    }
}
