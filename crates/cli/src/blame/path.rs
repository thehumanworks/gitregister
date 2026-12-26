//! The name of a file from the top of the repository, which is what the document says and what Git is given.

use register_host::{Host, Layout};

use crate::advice;
use crate::real_paths::RealPaths;
use crate::words::repeated;

/// Turns the name that a person gave, from where the program was started, into the one from the top of the working tree. In a
/// repository without one it is a name from the top of the tree of a commit already.
pub fn from_top(
    host: &mut impl Host,
    layout: &Layout,
    given: &str,
    program: &str,
) -> Result<String, String> {
    let path = match &layout.worktree {
        Some(top) => {
            let absolute = host.absolute(given);
            let absolute = absolute.map_err(|error| advice::of_host(&error, program))?;
            below(top, &absolute).or_else(|| {
                // The way to the repository can go over a symbolic link. The file itself can be one, and is blamed as that.
                let (above, name) = absolute.rsplit_once('/')?;
                let above = RealPaths::default().of(host, above);
                below(top, &format!("{}/{name}", above.trim_end_matches('/')))
            })
        }
        None => in_tree(given),
    };
    match path {
        Some(path) if path.is_empty() => Err(format!(
            "'{}' is a directory, and only a file can be blamed.",
            repeated(given)
        )),
        Some(path) => Ok(path),
        None => Err(format!(
            "'{}' is not in this repository. Name a file of it.",
            repeated(given)
        )),
    }
}

/// What follows the directory in an absolute path without `.` and `..`, if the path is in it.
fn below(top: &str, path: &str) -> Option<String> {
    let rest = path.strip_prefix(top.trim_end_matches('/'))?;
    match rest.strip_prefix('/') {
        Some(rest) => Some(rest.to_string()),
        None => rest.is_empty().then(String::new),
    }
}

/// A path in a tree, without `.` and `..`. None when it leads out of it.
fn in_tree(given: &str) -> Option<String> {
    let mut names = Vec::new();
    for name in given.split('/') {
        match name {
            "" | "." => {}
            ".." => drop(names.pop()?),
            name => names.push(name),
        }
    }
    (!given.starts_with('/')).then(|| names.join("/"))
}

#[cfg(test)]
mod tests {
    use register_host::fake::FakeHost;
    use register_host::{GitVersion, ObjectFormat};

    use super::*;

    fn layout(worktree: Option<&str>) -> Layout {
        Layout {
            common_dir: "/code/.git".to_string(),
            git_dir: "/code/.git".to_string(),
            worktree: worktree.map(str::to_string),
            is_bare: worktree.is_none(),
            object_format: ObjectFormat::Sha1,
            git_version: GitVersion {
                major: 2,
                minor: 50,
            },
        }
    }

    /// The path, or the end of what is wrong. The program is started in `/`.
    fn find(worktree: Option<&str>, given: &str) -> Result<String, &'static str> {
        let mut host = FakeHost::new();
        host.write_file_atomic("/code/src/f", b"").unwrap();
        for (link, target) in [("/link", "/code"), ("/code/here", "/code/src")] {
            host.links.insert(link.to_string(), target.to_string());
        }
        let found = from_top(&mut host, &layout(worktree), given, "gitregister");
        found.map_err(|problem| match problem.contains("is a directory") {
            true => "directory",
            false if problem.contains("is not in this repository") => "outside",
            false => panic!("{problem}"),
        })
    }

    // REQ-QUERY-003, FORMATS section 8: `path` is from the top of the repository.
    #[test]
    fn a_name_from_the_top_of_the_repository() {
        for (given, expected) in [
            ("code/src/f", Ok("src/f")),
            ("/code/src/f", Ok("src/f")),
            ("./code//src/../src/./f", Ok("src/f")),
            ("/link/src/f", Ok("src/f")),
            ("/link/gone/f", Ok("gone/f")),
            // A link in the working tree is what Git is asked about, and Git says that there is no such file.
            ("/code/here/f", Ok("here/f")),
            ("/link/f", Ok("f")),
            ("/code", Err("directory")),
            ("/code/", Err("directory")),
            ("/link", Err("outside")),
            ("/codex/f", Err("outside")),
            ("/", Err("outside")),
            ("", Err("outside")),
            ("other", Err("outside")),
        ] {
            let expected = expected.map(str::to_string);
            assert_eq!(find(Some("/code"), given), expected, "{given}");
        }
        assert_eq!(find(Some("/"), "/code/src/f"), Ok("code/src/f".to_string()));
        for (given, expected) in [
            ("src/f", Ok("src/f")),
            ("./src//f", Ok("src/f")),
            ("a/../src/f", Ok("src/f")),
            ("a\\b", Ok("a\\b")),
            ("", Err("directory")),
            (".", Err("directory")),
            ("a/..", Err("directory")),
            ("..", Err("outside")),
            ("a/../../f", Err("outside")),
            ("/src/f", Err("outside")),
        ] {
            let expected = expected.map(str::to_string);
            assert_eq!(find(None, given), expected, "{given}");
        }
    }
}
