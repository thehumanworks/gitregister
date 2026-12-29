//! What the commits of the queue changed, and when each of these paths was changed before (ARCHITECTURE section 5.2).
//!
//! A commit is compared with its first parent, and so is every commit before it, along the first parents alone. So a merge
//! counts as the change of a path that it brought into the branch: until then the worktree had the older content.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::Ask;
use register_core::drain::{Fault, History};
use register_core::event::EventName;
use register_core::ids::{CommitId, Time};
use register_host::{Host, Repo};
use register_kernel::limits::MAX_TIME;

/// How many commits before the last one are looked at first. Nearly always a path that was changed before was changed
/// recently, and the whole history is only read for what is not among these.
const RECENT: usize = 100;

/// The most bytes of paths that a command gets as arguments. With more, Git tells of all paths.
const MAX_ARGUMENTS: usize = 64 * 1024;

/// What an argument takes beside its path: the words before it, its end, and its place in the list.
const PER_ARGUMENT: usize = 24;

/// A commit as Git tells of it: its committer time, its first parent if it has one, and the paths that it changed.
struct Told {
    time: Time,
    parent: Option<CommitId>,
    changed: BTreeSet<Vec<u8>>,
}

/// A commit of which it is not yet known when all of its paths were changed before.
struct Open<'r> {
    event: EventName,
    commit: &'r CommitId,
    parent: &'r Option<CommitId>,
    history: History,
    left: BTreeSet<&'r str>,
}

/// Answers for each event. One command tells what all the commits changed, and at most four tell of the history of all
/// commits that are on one line of first parents, and of those that have their parent there: the ones that an amend replaced.
pub fn histories(
    host: &mut impl Host,
    asks: &[Ask<'_>],
) -> BTreeMap<EventName, Result<History, Fault>> {
    let commits: BTreeSet<&CommitId> = asks.iter().map(|ask| ask.commit).collect();
    let paths = asks.iter().flat_map(|ask| &ask.paths).map(String::as_str);
    let told = changes(host, commits, &paths.collect()).unwrap_or_default();

    let mut answers = BTreeMap::new();
    let mut open = Vec::new();
    for ask in asks {
        let Some(Told {
            time,
            parent,
            changed,
        }) = told.get(ask.commit)
        else {
            answers.insert(ask.event, Err(Fault::Git));
            continue;
        };
        let paths = ask.paths.iter().map(String::as_str);
        open.push(Open {
            event: ask.event,
            commit: ask.commit,
            parent,
            history: History {
                time: *time,
                changed: BTreeMap::new(),
            },
            left: paths
                .filter(|path| changed.contains(path.as_bytes()))
                .collect(),
        });
    }
    // The last one comes first, because its line has the others, as after a rebase.
    open.sort_by_key(|one| std::cmp::Reverse((one.history.time, one.event)));
    while !open.is_empty() {
        let is_told = tell(host, &mut open).is_some();
        // What the first one asked for is known now, or nobody can say it.
        let first = open.remove(0);
        let answer = match is_told && first.left.is_empty() {
            true => Ok(first.history),
            false => Err(Fault::Git),
        };
        answers.insert(first.event, answer);
        let done = open.extract_if(.., |one| one.left.is_empty());
        answers.extend(done.map(|one| (one.event, Ok(one.history))));
    }
    answers
}

/// Finds out for the first commit when each of its paths was changed before, and for the others as far as they are on its
/// line. None when Git fails.
fn tell(host: &mut impl Host, open: &mut [Open<'_>]) -> Option<()> {
    for most in [Some(RECENT), None] {
        let first = open.first()?;
        if first.left.is_empty() {
            return Some(());
        }
        let paths: BTreeSet<&str> = open.iter().flat_map(|one| &one.left).copied().collect();
        let line = line(host, first.commit, &paths, most)?;
        let told = changes(host, line.iter().collect(), &paths)?;
        let is_whole = most.is_none_or(|most| line.len() < most);

        let mut places: BTreeMap<&CommitId, usize> = BTreeMap::new();
        // What was before a commit is the same for all that have its parent.
        let mut beside: BTreeMap<&Option<CommitId>, usize> = BTreeMap::new();
        let mut changed: BTreeMap<&[u8], Vec<(usize, Time)>> = BTreeMap::new();
        for (place, id) in line.iter().enumerate() {
            let one = told.get(id)?;
            places.insert(id, place);
            beside.insert(&one.parent, place);
            for path in &one.changed {
                changed.entry(path).or_default().push((place, one.time));
            }
        }
        for one in open.iter_mut() {
            let own = places.get(one.commit).or_else(|| beside.get(one.parent));
            let Some(own) = own else {
                continue;
            };
            let before = |path: &str| {
                let all = changed.get(path.as_bytes())?;
                let next = all.partition_point(|(place, _)| place <= own);
                all.get(next).map(|(_, time)| *time)
            };
            let changed = &mut one.history.changed;
            one.left.retain(|path| {
                let before = before(path);
                let is_known = before.is_some() || is_whole;
                if is_known {
                    changed.insert(path.as_bytes().to_vec(), before);
                }
                !is_known
            });
        }
    }
    Some(())
}

/// The commit, and those before it on its line that changed one of the paths, the latest first.
fn line(
    host: &mut impl Host,
    commit: &CommitId,
    paths: &BTreeSet<&str>,
    most: Option<usize>,
) -> Option<Vec<CommitId>> {
    let most = most.map(|most| format!("--max-count={most}"));
    let mut args = vec!["rev-list", "--first-parent", "--stdin"];
    args.extend(most.as_deref());
    // Git reads a path from a line of its input. One that a line cannot hold is an argument.
    let is_in_a_line = |path: &&str| !path.contains('\n') && !path.ends_with('\r');
    let (in_lines, others): (Vec<&str>, Vec<&str>) =
        paths.iter().partition(|path| is_in_a_line(path));
    let others: Vec<String> = others.into_iter().map(literal).collect();
    if !others.is_empty() {
        args.push("--");
        args.extend(others.iter().map(String::as_str));
    }
    let mut input = format!("{}\n", commit.as_str());
    if !in_lines.is_empty() {
        input.push_str("--\n");
        for path in in_lines {
            input.push_str(&literal(path));
            input.push('\n');
        }
    }
    let printed = ask(host, &args, input.as_bytes())?;
    let printed = String::from_utf8(printed).ok()?;
    printed.lines().map(CommitId::new).collect()
}

/// What each of the commits changed against its first parent, as far as it is one of the paths, or more.
fn changes(
    host: &mut impl Host,
    commits: BTreeSet<&CommitId>,
    paths: &BTreeSet<&str>,
) -> Option<BTreeMap<CommitId, Told>> {
    if commits.is_empty() {
        return Some(BTreeMap::new());
    }
    let mut args = vec![
        "diff-tree",
        "--stdin",
        // Also a commit that changed nothing has a time.
        "--always",
        "--root",
        "--diff-merges=first-parent",
        "--ignore-submodules=none",
        "-r",
        "--no-renames",
        "-z",
        "--format=tformat:%H %ct %P",
        match paths.is_empty() {
            true => "--no-patch",
            false => "--raw",
        },
    ];
    let bytes: usize = paths.iter().map(|path| path.len() + PER_ARGUMENT).sum();
    let paths: Vec<String> = match bytes <= MAX_ARGUMENTS {
        true => paths.iter().map(|path| literal(path)).collect(),
        false => Vec::new(),
    };
    if !paths.is_empty() {
        args.push("--");
        args.extend(paths.iter().map(String::as_str));
    }
    let ids = commits.into_iter().flat_map(|id| [id.as_str(), "\n"]);
    let printed = ask(host, &args, ids.collect::<String>().as_bytes())?;
    read_changes(&printed)
}

/// Reads `<id> <time> <parents>` for each commit, with `:<modes, IDs and status>` and the path for each file. Each part ends with a
/// zero byte, and a line feed can stand before one.
fn read_changes(printed: &[u8]) -> Option<BTreeMap<CommitId, Told>> {
    let mut told = BTreeMap::new();
    let mut last: Option<(CommitId, Told)> = None;
    let mut parts = printed.split(|byte| *byte == 0);
    while let Some(part) = parts.next() {
        let part = part.strip_prefix(b"\n").unwrap_or(part);
        if part.is_empty() {
            continue;
        }
        if part.starts_with(b":") {
            let path = parts.next()?;
            last.as_mut()?.1.changed.insert(path.to_vec());
            continue;
        }
        told.extend(last.take());
        let mut words = std::str::from_utf8(part).ok()?.split(' ');
        let (id, time) = (words.next()?, words.next()?);
        // Without a parent there is nothing after the last space.
        let parent = match words.next()? {
            "" => None,
            parent => Some(CommitId::new(parent)?),
        };
        // Of a time that no record can have, only that it is late matters: no edit comes after it.
        let time = time.parse::<u64>().ok()?.min(MAX_TIME);
        let one = Told {
            time: Time::new(time)?,
            parent,
            changed: BTreeSet::new(),
        };
        last = Some((CommitId::new(id)?, one));
    }
    told.extend(last);
    Some(told)
}

/// The path itself, whatever signs it has.
fn literal(path: &str) -> String {
    format!(":(literal){path}")
}

fn ask(host: &mut impl Host, args: &[&str], stdin: &[u8]) -> Option<Vec<u8>> {
    let output = host.git(Repo::Code, args, stdin).ok()?;
    (output.status == 0).then_some(output.stdout)
}

#[cfg(test)]
mod oracle;

#[cfg(test)]
mod tests {
    use super::*;

    fn id(digit: &str) -> CommitId {
        CommitId::new(&digit.repeat(40)).unwrap()
    }

    // REQ-LINK-008: what `git diff-tree -z` prints: a line feed before the first file, and none before the next.
    #[test]
    fn the_answer_of_git_is_read_whole_or_not_at_all() {
        let (a, b) = ("a".repeat(40), "b".repeat(40));
        let printed = format!(
            "{a} 5 {b} {a}\0\n:100644 100644 1 2 M\0x\ny\0:000000 100644 0 2 A\0:z\0{b} 99999999999999 \0"
        );
        let told = read_changes(printed.as_bytes()).unwrap();
        assert_eq!(told.len(), 2);
        assert_eq!(told[&id("a")].time, Time::new(5).unwrap());
        assert_eq!(told[&id("a")].parent, Some(id("b")));
        assert_eq!(told[&id("b")].parent, None);
        let paths: BTreeSet<Vec<u8>> = [b"x\ny".to_vec(), b":z".to_vec()].into();
        assert_eq!(told[&id("a")].changed, paths);
        assert_eq!(told[&id("b")].time, Time::new(MAX_TIME).unwrap());
        assert!(told[&id("b")].changed.is_empty());
        for broken in [
            ":100644 100644 1 2 M\0x\0".to_string(),
            format!("{a} 5 \0\n:100644 100644 1 2 M"),
            format!("{a}\0"),
            format!("{a} 5\0"),
            format!("{a} 5 x\0"),
            format!("{a} -5 \0"),
            format!("{} 5 \0", &a[1..]),
        ] {
            assert!(read_changes(broken.as_bytes()).is_none(), "{broken:?}");
        }
    }

    // REQ-LINK-008: more paths than a command can take. Git tells of all, and the answer is the same.
    #[test]
    fn many_paths_are_no_arguments() {
        use register_host::Output;
        use register_host::fake::{Call, FakeHost};
        let args = [
            "diff-tree",
            "--stdin",
            "--always",
            "--root",
            "--diff-merges=first-parent",
            "--ignore-submodules=none",
            "-r",
            "--no-renames",
            "-z",
            "--format=tformat:%H %ct %P",
            "--raw",
        ];
        let commit = id("a");
        let most = MAX_ARGUMENTS - PER_ARGUMENT;
        for (length, is_given) in [(most, true), (most + 1, false)] {
            let path = "p".repeat(length);
            let literal = format!(":(literal){path}");
            let with_path = [&args[..], &["--", &literal]].concat();
            let expected = if is_given { &with_path[..] } else { &args[..] };
            let mut host = FakeHost::new();
            let output = Output {
                status: 0,
                stdout: format!("{} 5 \0", commit.as_str()).into_bytes(),
                stderr: Vec::new(),
            };
            let input = format!("{}\n", commit.as_str());
            host.expect(
                Call::git(Repo::Code, expected, input.as_bytes()),
                Ok(output),
            );
            let paths = [path.as_str()].into();
            let told = changes(&mut host, [&commit].into(), &paths).unwrap();
            assert_eq!(told.len(), 1);
            assert!(host.unexpected().is_empty());
        }
    }
}
