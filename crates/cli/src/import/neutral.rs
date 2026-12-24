//! The directories that say nothing about where a session worked (DECISIONS D37).

use register_adapters::{Format, own_directory};
use register_core::capture::Neutral;
use register_host::Host;

use crate::real_paths::RealPaths;

/// The agent's own directory and the temporary ones of the system, each as it is written and by its real name.
pub fn neutral(
    host: &mut impl Host,
    format: Format,
    worktrees: &[String],
    paths: &mut RealPaths,
) -> Neutral {
    let own = own_directory(format, |name| host.env(name));
    let home = host.env("HOME");
    let usual = ["/tmp", "/var/tmp"].map(str::to_string);
    let temporary = usual.into_iter().chain(host.env("TMPDIR"));
    let mut names = |path: String| {
        let real = paths.certain(host, &path);
        [path].into_iter().chain(real).collect::<Vec<_>>()
    };
    let own = own.map(&mut names).unwrap_or_default();
    let home = home.map(&mut names).unwrap_or_default();
    let temporary: Vec<_> = temporary.map(names).collect();
    Neutral::new(&own, &home, &temporary, worktrees)
}

#[cfg(test)]
mod tests {
    use super::*;
    use register_core::capture::scope;
    use register_host::fake::FakeHost;

    // REQ-PRIV-004, DECISIONS D37: `/tmp` is a link on some systems, and a transcript can have either name.
    #[test]
    fn a_temporary_directory_has_two_names() {
        let mut host = FakeHost::new();
        for file in ["/private/tmp/x", "/private/var/tmp/x", "/me/.codex/x"] {
            host.write_file_atomic(file, b"").unwrap();
        }
        for (link, target) in [("/tmp", "/private/tmp"), ("/var", "/private/var")] {
            host.links.insert(link.to_string(), target.to_string());
        }
        host.env.insert("HOME".to_string(), "/me".to_string());
        for (worktree, file, expected) in [
            ("/w", "/tmp/x", "repo"),
            ("/w", "/private/tmp/x", "repo"),
            ("/w", "/var/tmp/x", "repo"),
            ("/w", "/private/var/tmp/x", "repo"),
            ("/w", "/me/.codex/x", "repo"),
            ("/w", "/me/.claude/x", "mixed"),
            ("/w", "/tmpx/x", "mixed"),
            ("/w", "/private/x", "mixed"),
            // Beside the repository.
            ("/tmp/one", "/tmp/two/x", "mixed"),
            ("/tmp/one", "/private/tmp/two/x", "mixed"),
            ("/private/tmp/one", "/tmp/two/x", "mixed"),
            ("/tmp/one", "/var/tmp/x", "repo"),
        ] {
            let worktrees = [worktree.to_string()];
            let paths = &mut RealPaths::default();
            let neutral = neutral(&mut host, Format::CodexJsonl, &worktrees, paths);
            let found = scope(&[worktree], &[file], &worktrees, &neutral);
            assert_eq!(found.as_str(), expected, "{worktree} {file}");
        }
    }
}
