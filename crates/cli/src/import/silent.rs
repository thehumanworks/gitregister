//! What a session is said to be when a file system does not answer, against what it is said to be when everything does, over
//! many small machines with links and places that are gone.

use register_adapters::{Format, Known};
use register_core::capture::{Exclude, Neutral, scope};
use register_host::Host;
use register_host::fake::FakeHost;

use super::read::is_excluded_known;
use crate::real_paths::RealPaths;
use crate::worktrees;


/// How many machines there are.
const CASES: u64 = 20_000;

/// The worktree of the machines, which has no link in its name.
const TREE: &str = "/w";

/// A seeded xorshift generator, so that each case can be made again.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng((seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % bound as u64) as usize
    }

    fn pick<'a>(&mut self, choices: &[&'a str]) -> &'a str {
        choices[self.below(choices.len())]
    }
}

/// A machine, a session on it, and what is excluded.
#[derive(Debug)]
struct Case {
    links: Vec<(String, String)>,
    silent: Vec<String>,
    files: Vec<String>,
    exclude: Vec<String>,
}

/// A path of up to three names, so few of them that they meet often.
fn path(rng: &mut Rng, names: &[&str]) -> String {
    let mut path = rng.pick(&["", "/w", "/w", "/net", "/net/a"]).to_string();
    for _ in 0..=rng.below(2) {
        path = format!("{path}/{}", rng.pick(names));
    }
    path
}

fn case(seed: u64) -> Case {
    let rng = &mut Rng::new(seed);
    let plain = ["a", "b", "private", "net", "l"];
    let with_up = ["a", "b", "private", "net", "l", "..", "l"];
    let mut some = |most: usize, names: &[&str]| -> Vec<String> {
        let count = 1 + rng.below(most);
        (0..count).map(|_| path(rng, names)).collect()
    };
    let targets = some(4, &plain);
    let mut links: Vec<_> = some(4, &plain).into_iter().zip(targets).collect();
    // The worktree stays where it is, and a link does not lead below itself.
    links.retain(|(link, target)| link != TREE && !target.starts_with(link.as_str()));
    let (mut silent, mut files) = (some(3, &plain), some(5, &with_up));
    // Mostly the session goes by a link, and what is gone is on the way.
    if let Some((link, target)) = links.first() {
        files.push(format!("{link}/a"));
        silent.push(target.clone());
    }
    let mut exclude = some(1, &plain);
    exclude.push(rng.pick(&["private", "a/*", "l", "*/b"]).to_string());
    exclude.remove(rng.below(2));
    Case {
        links,
        silent,
        files,
        exclude,
    }
}

impl Case {
    fn host(&self, is_silent: bool) -> FakeHost {
        let mut host = FakeHost::new();
        for one in ["/w", "/net/a", "/w/private", "/w/net", "/a", "/b"] {
            for name in ["a", "b"] {
                host.write_file_atomic(&format!("{one}/{name}"), b"")
                    .unwrap();
            }
        }
        host.links.extend(self.links.iter().cloned());
        if is_silent {
            host.silent.extend(self.silent.iter().cloned());
        }
        host
    }

    /// Whether the session is excluded, and whether it worked in the repository alone.
    fn said(&self, is_silent: bool) -> (Option<bool>, bool) {
        let mut host = self.host(is_silent);
        let worktrees = [TREE.to_string()];
        let mut paths = RealPaths::default();
        let text = transcript(&self.files);
        let exclude = Exclude::new(&self.exclude).unwrap();
        let of = (text.as_bytes(), Format::ClaudeCodeJsonl, Known::default());
        let is_excluded = is_excluded_known(&mut host, of, &[], &exclude, &worktrees, &mut paths);
        let files = worktrees::resolve(&mut host, &self.files, &mut paths);
        let directories = worktrees::resolve(&mut host, &worktrees, &mut paths);
        let neutral = Neutral::default();
        let scope = scope(&directories, &files, &worktrees, &neutral);
        // Nothing was asked in a way that has no end.
        assert_eq!(host.waiting, [""; 0]);
        (is_excluded, scope.as_str() == "repo")
    }
}

/// A session of Claude Code that wrote these files.
fn transcript(files: &[String]) -> String {
    let line = |kind: &str, content: &str| {
        format!(
            "{{\"type\":\"{kind}\",\"uuid\":\"u\",\"sessionId\":\"5b1e6f0a-1c2d-4e3f-8a9b-0c1d2e3f4a5b\",\"cwd\":\"{TREE}\",\"message\":{{\"role\":\"{kind}\",\"content\":{content}}}}}\n"
        )
    };
    let mut text = line("user", "\"x\"");
    for (id, file) in files.iter().enumerate() {
        text += &line(
            "assistant",
            &format!(
                "[{{\"type\":\"tool_use\",\"id\":\"{id}\",\"name\":\"Write\",\"input\":{{\"file_path\":\"{file}\"}}}}]"
            ),
        );
        text += &line(
            "user",
            &format!("[{{\"type\":\"tool_result\",\"tool_use_id\":\"{id}\"}}]"),
        );
    }
    text
}

// REQ-PRIV-004, REQ-CAPTURE-008: an exclusion is never lost because a path did not answer, and what is not known to be inside
// counts as outside.
#[test]
fn a_silent_place_never_makes_a_session_less_private() {
    for seed in 0..CASES {
        let case = case(seed);
        let ((is_excluded, was_inside), (known, is_inside)) = (case.said(false), case.said(true));
        // It may be stored only when it may be stored with every answer, and shared as work of the repository only then.
        assert!(known != Some(false) || is_excluded == Some(false), "{case:?}");
        assert!(!is_inside || was_inside, "{case:?}");
    }
}

// REQ-PRIV-004: the cases above are of every kind, so that they show something.
#[test]
fn the_small_machines_differ() {
    let mut seen = std::collections::BTreeMap::new();
    for seed in 0..CASES {
        let case = case(seed);
        *seen.entry((case.said(false), case.said(true))).or_insert(0) += 1;
    }
    let count = |is_so: &dyn Fn(Option<bool>, bool, Option<bool>, bool) -> bool| -> i32 {
        let of = seen.iter();
        let of = of.filter(|(((e, i), (se, si)), _)| is_so(*e, *i, *se, *si));
        of.map(|(_, count)| count).sum()
    };
    for (what, found) in [
        (
            "held back",
            count(&|e, _, se, _| e == Some(true) && se.is_none()),
        ),
        (
            "held back for nothing",
            count(&|e, _, se, _| e == Some(false) && se.is_none()),
        ),
        (
            "excluded all the same",
            count(&|e, _, se, _| e == se && e == Some(true)),
        ),
        ("stored", count(&|_, _, se, _| se == Some(false))),
        ("inside no more", count(&|_, i, _, si| i && !si)),
        ("inside all the same", count(&|_, i, _, si| i && si)),
    ] {
        assert!(found > 100, "{what}: {found} of {seen:?}");
    }
    // With an answer for everything there is always one here too.
    assert!(seen.keys().all(|((excluded, _), _)| excluded.is_some()));
}
