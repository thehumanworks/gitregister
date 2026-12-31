//! The answers of [`histories`] about many commits at once, compared with what follows from the definition: the trees of each commit
//! and of its first parents, one after another.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use register_core::drain::History;
use register_core::drain::round::Ask;
use register_core::event::EventName;
use register_core::ids::{CommitId, Time};
use register_host::{Mode, RealHost};

use super::histories;

/// Names that Git could take for something else, one of them with a line in it, and one that is not in English.
const PATHS: [&str; 6] = ["a", "beds/b", ":(top)c", "-d\nx", "é \"*", "beds/rare"];

type Tree = BTreeMap<Vec<u8>, Vec<u8>>;

/// A seeded xorshift, as in the tests of the core.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % bound as u64) as usize
    }
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn environment() -> Vec<(OsString, OsString)> {
    let mut all = vec![
        ("HOME".into(), "/dev/null".into()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
    ];
    all.extend(std::env::var_os("PATH").map(|path| ("PATH".into(), path)));
    all
}

fn git(directory: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(directory)
        .env_clear()
        .envs(environment())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{args:?}");
    output.stdout
}

fn text(directory: &Path, args: &[&str]) -> String {
    String::from_utf8(git(directory, args, b"")).unwrap()
}

/// The path as `fast-import` takes it.
fn quoted(path: &str) -> String {
    let path = path.replace('"', "\\\"").replace('\n', "\\n");
    format!("\"{path}\"")
}

/// A history in which each commit goes on from one before it, mostly from the last, or from none. Many have a parent in common, as a
/// commit and the one that an amend put in its place have, some have two parents or three more, and the clock is not always right.
fn stream(rng: &mut Rng, commits: usize) -> String {
    let mut stream = String::new();
    for number in 1..=commits {
        let time = 1_000_000 + number * 10 - rng.below(3) * 15;
        stream += &format!(
            "commit refs/heads/c{number}\nmark :{number}\ncommitter x <x@localhost> {time} +0000\ndata 0\n"
        );
        let mut parents = Vec::new();
        if number > 1 && rng.below(if commits > 100 { 1000 } else { 20 }) > 0 {
            let back = [1, 1, 1, 2, 2, 5][rng.below(6)].min(number - 1);
            parents.push(number - back);
            for _ in 0..[0, 0, 0, 0, 1, 3][rng.below(6)] {
                parents.push(1 + rng.below(number - 1));
            }
        }
        let mut seen = BTreeSet::new();
        parents.retain(|parent| seen.insert(*parent));
        for (place, parent) in parents.iter().enumerate() {
            let word = if place == 0 { "from" } else { "merge" };
            stream += &format!("{word} :{parent}\n");
        }
        for path in &PATHS[..5] {
            match rng.below(12) {
                // A content that was there before comes back now and then.
                0..3 => {
                    let content = rng.below(4);
                    stream += &format!("M 100644 inline {}\ndata 1\n{content}\n", quoted(path));
                }
                3 => stream += &format!("D {}\n", quoted(path)),
                _ => {}
            }
        }
        // What the latest commits before it did not change is looked for in the whole history.
        if [2, 3].contains(&(number % 125)) {
            stream += &format!(
                "M 100644 inline {}\ndata 3\n{number:03}\n",
                quoted(PATHS[5])
            );
        }
        stream.push('\n');
    }
    stream
}

/// What Git has of a repository: of each commit the time, the first parent, and the tree.
type Known = BTreeMap<CommitId, (u64, Option<CommitId>, Tree)>;

fn known(repository: &Path) -> Known {
    let listed = text(repository, &["log", "--all", "--format=%H %ct %P"]);
    let one = |line: &str| {
        let words: Vec<&str> = line.trim_end().split(' ').collect();
        let id = CommitId::new(words[0]).unwrap();
        let parent = words.get(2).map(|parent| CommitId::new(parent).unwrap());
        let tree = git(repository, &["ls-tree", "-r", "-z", words[0]], b"");
        let entries = tree.split(|byte| *byte == 0).filter(|one| !one.is_empty());
        let entries = entries.map(|entry| {
            let tab = entry.iter().position(|byte| *byte == b'\t').unwrap();
            (entry[tab + 1..].to_vec(), entry[..tab].to_vec())
        });
        (id, (words[1].parse().unwrap(), parent, entries.collect()))
    };
    listed.lines().map(one).collect()
}

fn has_changed(known: &Known, commit: &CommitId, path: &str) -> bool {
    let (_, parent, tree) = &known[commit];
    let before = parent.as_ref().map(|parent| &known[parent].2);
    tree.get(path.as_bytes()) != before.and_then(|before| before.get(path.as_bytes()))
}

/// The answer by the definition.
fn expected(known: &Known, ask: &Ask<'_>) -> History {
    let time = |commit: &CommitId| Time::new(known[commit].0).unwrap();
    let before = |path: &str| {
        let mut next = known[ask.commit].1.as_ref();
        while let Some(commit) = next {
            if has_changed(known, commit, path) {
                return Some(time(commit));
            }
            next = known[commit].1.as_ref();
        }
        None
    };
    let paths = ask.paths.iter();
    let changed = paths.filter(|path| has_changed(known, ask.commit, path));
    History {
        time: time(ask.commit),
        changed: changed
            .map(|path| (path.as_bytes().to_vec(), before(path)))
            .collect(),
    }
}

// REQ-LINK-008 (ARCHITECTURE section 5.2): a commit is compared with its first parent, and so is each before it. The answer for a commit
// does not depend on the others that are asked about, whether they are on its line, beside it or elsewhere: roots, merges of two and
// of more, the edge of a shallow clone, both object formats, and more commits than the first look back goes.
#[test]
fn the_answers_about_many_commits_are_those_of_the_definition() {
    let name = format!("gitregister-histories-{}", std::process::id());
    let scratch = Scratch(std::env::temp_dir().join(name));
    for seed in 0..12_usize {
        let mut rng = Rng((seed as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let format = ["sha1", "sha256"][seed % 2];
        let commits = [12, 40, 40, 260][seed % 4];
        let whole = scratch.0.join(format!("{seed}"));
        std::fs::create_dir_all(&whole).unwrap();
        git(
            &whole,
            &["init", "-q", &format!("--object-format={format}")],
            b"",
        );
        let stream = stream(&mut rng, commits);
        git(&whole, &["fast-import", "--quiet"], stream.as_bytes());
        let is_shallow = seed % 3 == 0;
        let repository = match is_shallow {
            true => {
                let from = format!("file://{}", whole.display());
                let args = ["clone", "-q", "-n", "--no-single-branch", "--depth=2"];
                git(&scratch.0, &[&args[..], &[&from, "cut"]].concat(), b"");
                scratch.0.join("cut")
            }
            false => whole,
        };
        let known = known(&repository);
        let paths = |rng: &mut Rng| {
            let some = PATHS.iter().filter(|_| rng.below(4) > 0);
            some.map(|path| path.to_string()).collect()
        };
        let mut asks = Vec::new();
        for (number, commit) in (1..).zip(known.keys()) {
            if rng.below(5) > 0 {
                asks.push(Ask {
                    event: EventName::new(number, 1, 0).unwrap(),
                    commit,
                    paths: paths(&mut rng),
                });
            }
        }
        let mode = Mode::Foreground;
        let mut host = RealHost::new(repository, environment(), "/bin/sh".into(), mode);
        host.discover().unwrap();
        let found = histories(&mut host, &asks);
        assert_eq!(found.len(), asks.len());
        for ask in &asks {
            let expected = expected(&known, ask);
            let of = &ask.commit;
            assert_eq!(found[&ask.event], Ok(expected), "seed {seed}, {of:?}");
        }
        let _ = std::fs::remove_dir_all(&scratch.0);
    }
}
