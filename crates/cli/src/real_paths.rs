//! Where a path leads when every symbolic link in it is followed, also for a file that is not there any more.

use std::collections::{BTreeMap, BTreeSet};

use register_host::{Host, Look};

/// The most links that are followed by what they say in one path. The system stops at about as many.
const MAX_LINKS: usize = 40;

/// Resolves paths, and asks the host once about each name. The paths come from transcripts, so it asks in the only way that
/// has an end when a file system does not answer.
#[derive(Debug, Default)]
pub struct RealPaths {
    /// By a name without a link above it.
    known: BTreeMap<String, Look>,
}

/// Where a path leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// Its real name. From the first name on that is not there, or that does not answer, it is as it is written.
    pub name: String,
    /// Whether it is what the program that used the path meant. A path that is not absolute is not, and neither is one that
    /// goes up from a name that is not there: that can have been a link, and then nobody knows what was above.
    is_certain: bool,
    /// Whether a file system did not answer. Then the path can lead anywhere, also when it looks like one that is certain.
    pub is_silent: bool,
}

impl Place {
    /// The name, if it is certain.
    pub fn certain(self) -> Option<String> {
        (self.is_certain && !self.is_silent).then_some(self.name)
    }

    /// The name, unless a file system did not answer.
    pub fn answered(self) -> Option<String> {
        (!self.is_silent).then_some(self.name)
    }
}

impl RealPaths {
    /// The real name of an absolute path. What is not there is resolved by the nearest directory above it that is, with
    /// the rest as it is written, and a link to nothing by what it says. `..` goes up from where a link leads, as it does
    /// for the program that used the path.
    pub fn of(&mut self, host: &mut impl Host, path: &str) -> String {
        self.place(host, path).name
    }

    /// The same for a place that has to be certain, or none.
    pub fn certain(&mut self, host: &mut impl Host, path: &str) -> Option<String> {
        self.place(host, path).certain()
    }

    /// Where one path leads.
    pub fn place(&mut self, host: &mut impl Host, path: &str) -> Place {
        let mut walk = Walk::new(path);
        while let Some(name) = walk.go(&self.known) {
            let look = host.look_each(&[name]).pop();
            self.known.insert(name.to_string(), known(look));
        }
        walk.end()
    }

    /// Where each of these paths leads, in their order. The names of all of them are asked about together, so it costs a few
    /// questions and not some for each path.
    pub fn each(&mut self, host: &mut impl Host, paths: &[impl AsRef<str>]) -> Vec<Place> {
        let paths = paths.iter();
        let mut walks: Vec<Walk> = paths.map(|path| Walk::new(path.as_ref())).collect();
        loop {
            let names = walks.iter_mut().filter_map(|walk| walk.go(&self.known));
            // Each once, and the names in a directory one after the other.
            let names: BTreeSet<&str> = names.collect();
            if names.is_empty() {
                return walks.into_iter().map(Walk::end).collect();
            }
            let names: Vec<&str> = names.into_iter().collect();
            let mut looks = host.look_each(&names).into_iter();
            for name in names {
                self.known.insert(name.to_string(), known(looks.next()));
            }
        }
    }
}

/// What is kept of an answer: a name without a `/` at its end.
fn known(look: Option<Look>) -> Look {
    match look {
        Some(Look::At(found)) => Look::At(found.trim_end_matches('/').to_string()),
        Some(look) => look,
        None => Look::Silent,
    }
}

/// A path that is followed name by name, as far as is known what the names are.
struct Walk {
    /// Where it leads so far, without the `/` of the root, so that a name can always be added.
    real: String,
    /// How long that was before its last name.
    above: usize,
    /// Whether it has to be known what `real` is before the next name.
    is_open: bool,
    /// How many names at its end are not there.
    missing: usize,
    is_certain: bool,
    is_silent: bool,
    /// How many links were followed by what they say.
    links: usize,
    /// The names that are still to come, the last one first.
    rest: Vec<String>,
}

impl Walk {
    fn new(path: &str) -> Walk {
        Walk {
            real: String::new(),
            above: 0,
            is_open: false,
            missing: 0,
            is_certain: path.starts_with('/'),
            is_silent: false,
            links: 0,
            rest: names(path),
        }
    }

    /// Goes on, and stops at a name of which it is not known what it is. None at the end.
    fn go(&mut self, known: &BTreeMap<String, Look>) -> Option<&str> {
        loop {
            if !self.is_open {
                let name = self.rest.pop()?;
                self.add(&name);
                continue;
            }
            let Some(look) = known.get(&self.real) else {
                return Some(&self.real);
            };
            self.is_open = false;
            match look {
                Look::At(found) => self.real.clone_from(found),
                Look::Link(target) if self.links < MAX_LINKS => {
                    self.links += 1;
                    let is_absolute = target.starts_with('/');
                    self.real.truncate(if is_absolute { 0 } else { self.above });
                    self.rest.extend(names(target));
                }
                Look::Link(_) | Look::Missing => self.missing = 1,
                // It is taken as it is written, like what is not there.
                Look::Silent => {
                    self.missing = 1;
                    self.is_silent = true;
                }
            }
        }
    }

    fn add(&mut self, name: &str) {
        match name {
            "" | "." => {}
            ".." => {
                self.is_certain &= self.missing == 0;
                self.missing = self.missing.saturating_sub(1);
                self.real.truncate(self.real.rfind('/').unwrap_or(0));
            }
            name => {
                self.above = self.real.len();
                self.real.push('/');
                self.real.push_str(name);
                match self.missing {
                    0 => self.is_open = true,
                    _ => self.missing += 1,
                }
            }
        }
    }

    fn end(mut self) -> Place {
        if self.real.is_empty() {
            self.real.push('/');
        }
        Place {
            name: self.real,
            is_certain: self.is_certain,
            is_silent: self.is_silent,
        }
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
    // REQ-CAPTURE-008, REQ-PRIV-004: what does not answer is taken as it is written from there on, and it is said that it did
    // not. Nothing below it is asked about, and what other paths have in common is asked about once.
    #[test]
    fn a_place_that_never_answers_is_told_apart() {
        let mut host = FakeHost::new();
        for file in ["/w/src/a", "/net/deep/x"] {
            host.write_file_atomic(file, b"").unwrap();
        }
        for (link, target) in [("/l", "/w"), ("/w/away", "/net/deep"), ("/w/n", "/net")] {
            host.links.insert(link.to_string(), target.to_string());
        }
        host.silent.insert("/net/deep".to_string());
        let cases = [
            ("/net/deep/x", "/net/deep/x", true),
            ("/l/away/x/y", "/w/away/x/y", true),
            ("/l/n/deep/x", "/net/deep/x", true),
            // Up from there again: nobody knows where that is.
            ("/net/deep/../../w/src/a", "/w/src/a", true),
            ("/l/away/..", "/w", true),
            ("/l/src/a", "/w/src/a", false),
            ("/net/none", "/net/none", false),
        ];
        let written = cases.map(|(path, _, _)| path);
        let together = RealPaths::default().each(&mut host, &written);
        assert_eq!(together.len(), cases.len());
        for ((path, name, is_silent), found) in cases.into_iter().zip(together) {
            assert_eq!(
                (found.name.as_str(), found.is_silent),
                (name, is_silent),
                "{path}"
            );
            assert_eq!(RealPaths::default().place(&mut host, path), found, "{path}");
            let known = (!is_silent).then(|| name.to_string());
            assert_eq!(found.clone().certain(), known, "{path}");
            assert_eq!(found.answered(), known, "{path}");
        }
        assert_eq!(host.waiting, [""; 0]);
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
}
