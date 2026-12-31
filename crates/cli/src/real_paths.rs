//! Where a path leads when every symbolic link in it is followed, also for a file that is not there any more.

use std::collections::BTreeMap;

use register_host::{Host, HostError};

/// The most links that are followed by what they say in one path. The system stops at about as many.
const MAX_LINKS: usize = 40;

/// Resolves paths, and asks the host once about each name.
#[derive(Debug, Default)]
pub struct RealPaths {
    /// By a name without a link above it.
    known: BTreeMap<String, Seen>,
}

/// What a name is.
#[derive(Debug, Clone)]
enum Seen {
    /// Something that is here, with a `/` at the end taken away.
    At(String),
    /// A symbolic link to nothing, and what it says.
    Link(String),
    Missing,
    /// Unlike a missing file this might still be a link to anywhere.
    Late,
}

impl RealPaths {
    /// The real name of an absolute path. What is not there is resolved by the nearest directory above it that is, with
    /// the rest as it is written, and a link to nothing by what it says. `..` goes up from where a link leads, as it does
    /// for the program that used the path.
    pub fn of(&mut self, host: &mut impl Host, path: &str) -> String {
        self.on_time(host, path).unwrap_or_else(|| path.to_string())
    }

    /// Like `of`, but never treat a timeout as evidence of where a file lies.
    pub fn on_time(&mut self, host: &mut impl Host, path: &str) -> Option<String> {
        self.walk(host, path).map(|(real, _)| real)
    }

    /// For the scope of a session, uncertain paths retain their `..` or relative name. For a timeout
    /// give no name at all. The scope check counts every non-absolute name as outside.
    pub fn for_scope(&mut self, host: &mut impl Host, path: &str) -> String {
        if !path.starts_with('/') {
            return path.to_string();
        }
        match self.walk(host, path) {
            Some((real, true)) => real,
            Some((_, false)) => path.to_string(),
            None => String::new(),
        }
    }

    /// The same for a place that has to be certain. None for a path that is not absolute, and for one that goes up from a
    /// name that is not there: that can have been a link, and then nobody knows what was above.
    pub fn certain(&mut self, host: &mut impl Host, path: &str) -> Option<String> {
        if !path.starts_with('/') {
            return None;
        }
        let (real, is_certain) = self.walk(host, path)?;
        is_certain.then_some(real)
    }

    fn walk(&mut self, host: &mut impl Host, path: &str) -> Option<(String, bool)> {
        // Without the `/` of the root, so that a name can always be added.
        let mut real = String::new();
        // How many names at its end are not there.
        let mut missing: usize = 0;
        let mut is_certain = true;
        let mut links = 0;
        let mut rest = names(path);
        while let Some(name) = rest.pop() {
            if matches!(name.as_str(), "" | ".") {
                continue;
            }
            let above = real.len();
            if name == ".." {
                is_certain &= missing == 0;
                missing = missing.saturating_sub(1);
                real.truncate(real.rfind('/').unwrap_or(0));
                continue;
            }
            real.push('/');
            real.push_str(&name);
            if missing > 0 {
                missing += 1;
                continue;
            }
            match self.look(host, &real) {
                Seen::Late => return None,
                Seen::At(found) => real = found,
                Seen::Link(target) if links < MAX_LINKS => {
                    links += 1;
                    real.truncate(if target.starts_with('/') { 0 } else { above });
                    rest.extend(names(&target));
                }
                Seen::Link(_) | Seen::Missing => missing = 1,
            }
        }
        if real.is_empty() {
            real.push('/');
        }
        Some((real, is_certain))
    }

    fn look(&mut self, host: &mut impl Host, path: &str) -> Seen {
        if let Some(seen) = self.known.get(path) {
            return seen.clone();
        }
        let seen = match host.resolve(path) {
            Ok(found) => Seen::At(found.trim_end_matches('/').to_string()),
            Err(HostError::Io {
                kind: std::io::ErrorKind::TimedOut,
                ..
            }) => Seen::Late,
            Err(_) => match host.read_link(path) {
                Ok(target) => Seen::Link(target),
                Err(HostError::Io {
                    kind: std::io::ErrorKind::TimedOut,
                    ..
                }) => Seen::Late,
                Err(_) => Seen::Missing,
            },
        };
        self.known.insert(path.to_string(), seen.clone());
        seen
    }
}

/// The names in a path, the last one first.
fn names(path: &str) -> Vec<String> {
    path.split('/').rev().map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use register_host::fake::FakeHost;

    // REQ-PRIV-004
    #[test]
    fn a_path_is_resolved_as_far_as_it_is_there() {
        let mut host = FakeHost::new();
        for file in ["/w/private/x", "/w/src/a", "/far/deep/x"] {
            host.write_file_atomic(file, b"").unwrap();
        }
        for (link, target) in [
            ("/l", "/w"),
            ("/w/alias", "/w/private"),
            ("/w/one", "/w/private/x"),
            ("/w/away", "/far/deep"),
            ("/w/lost", "/w/nothing"),
            ("/w/twice", "/w/lost"),
            ("/w/near", "src/none"),
            ("/w/up", "../gone/.."),
            ("/w/loop", "loop"),
        ] {
            host.links.insert(link.to_string(), target.to_string());
        }
        for (path, expected) in [
            ("/", "/"),
            ("", "/"),
            ("/..", "/"),
            ("/../w/./src//a/", "/w/src/a"),
            ("/l/src/a", "/w/src/a"),
            ("/l/alias/x", "/w/private/x"),
            ("/l/one", "/w/private/x"),
            ("/l/alias/gone/deep", "/w/private/gone/deep"),
            ("/l/gone/x/../../alias/x", "/w/private/x"),
            ("/l/gone/../../alias", "/alias"),
            ("/w/away/..", "/far"),
            ("/w/away/../x", "/far/x"),
            // Links to nothing: what they say is followed, as often as the system would.
            ("/w/lost/x", "/w/nothing/x"),
            ("/l/twice", "/w/nothing"),
            ("/w/near/x", "/w/src/none/x"),
            ("/w/up/x", "/x"),
            ("/w/loop/x", "/w/loop/x"),
            ("/none/l/alias", "/none/l/alias"),
        ] {
            // By itself, and after the others.
            let mut one = RealPaths::default();
            assert_eq!(one.of(&mut host, path), expected, "{path}");
            assert_eq!(one.of(&mut host, path), expected, "{path}");
        }
    }
    // REQ-CAPTURE-005: `..` after a name that is not there leads nowhere for certain.
    #[test]
    fn a_place_is_certain_or_none() {
        let mut host = FakeHost::new();
        host.write_file_atomic("/w/src/a", b"").unwrap();
        host.links.insert("/l".to_string(), "/w".to_string());
        host.links.insert("/w/up".to_string(), "/n/..".to_string());
        for (path, expected) in [
            ("/l/src/../src/a", Some("/w/src/a")),
            ("/l/gone/deep", Some("/w/gone/deep")),
            ("/l/gone/../src", None),
            ("/w/up", None),
            ("src", None),
            ("", None),
            ("/", Some("/")),
        ] {
            let found = RealPaths::default().certain(&mut host, path);
            assert_eq!(found.as_deref(), expected, "{path}");
        }
    }
    // REQ-NFR-008: as many links are followed as the system follows, and a chain without end has an end here.
    #[test]
    fn a_long_chain_of_links_is_followed() {
        let mut host = FakeHost::new();
        for number in 0..50 {
            let next = format!("/{}", number + 1);
            host.links.insert(format!("/{number}"), next);
        }
        for (first, last) in [(10, "/50/x"), (9, "/49/x"), (0, "/40/x")] {
            let found = RealPaths::default().of(&mut host, &format!("/{first}/x"));
            assert_eq!(found, last);
        }
    }

    // REQ-PRIV-004, REQ-NFR-008. Even a lexical name in this repository could lead out of it.
    #[test]
    fn a_dead_mount_is_neither_a_missing_file_nor_a_place_to_share() {
        use register_core::capture::{Neutral, scope};

        let mut host = FakeHost::new();
        host.write_file_atomic("/w/hung/file", b"").unwrap();
        host.late_resolution = Some("/w/hung".to_string());
        let file = "/w/hung/file";
        let mut paths = RealPaths::default();
        assert!(paths.certain(&mut host, file).is_none());
        let roots = ["/w".to_string()];
        let files = crate::worktrees::resolve(&mut host, &[file.to_string()], &mut paths);
        let neutral = Neutral::new(&[], &[], &[], &roots);
        assert_eq!(scope(&roots, &files, &roots, &neutral).as_str(), "mixed");
        host.late_resolution = None;
        let mut fresh = RealPaths::default();
        assert_eq!(fresh.certain(&mut host, file).as_deref(), Some(file));
    }
}
