//! How the commits of the queue stand in the repository (ARCHITECTURE section 5.1).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use register_core::drain::{Fault, Standing};
use register_core::event::EventName;
use register_core::ids::CommitId;
use register_host::{EntryKind, Host, HostError, Layout, Repo};

use crate::code::can_fetch;
use crate::machine::Machine;
use crate::place::there;

/// The most bytes in the file `.git` of a linked worktree.
const MAX_GIT_FILE: u64 = 64 * 1024;

/// How often a rebase is looked at that is about to end, and how long to wait between two times: ten seconds in all.
const END_TRIES: usize = 200;
const END_PAUSE: Duration = Duration::from_millis(50);

/// What a rebase, `git am`, and a cherry-pick or revert of several commits have in the Git directory while they last.
const SEQUENCES: [&str; 3] = ["rebase-merge", "rebase-apply", "sequencer"];

/// An event with the commits that Git is asked about for it.
pub struct Asked<'c> {
    pub event: EventName,
    pub worktree: &'c str,
    pub commits: Vec<&'c CommitId>,
}

/// Says it for each event, which is `Here` or `Unreached` when Git has all of its commits, and gives the commits that are
/// here, also those of `others`. However many there are, Git is started twice.
pub fn standings<'c>(
    host: &mut impl Host,
    layout: &Layout,
    events: impl Iterator<Item = Asked<'c>>,
    others: &'c BTreeSet<CommitId>,
) -> (BTreeMap<EventName, Standing>, BTreeSet<CommitId>) {
    let mut found = BTreeMap::new();
    let mut worktrees = BTreeMap::new();
    let mut asked: Vec<(EventName, Vec<&CommitId>)> = Vec::new();
    for event in events {
        let (name, worktree) = (event.event, event.worktree);
        let is_busy = worktrees
            .entry(worktree)
            .or_insert_with(|| is_busy(host, layout, worktree));
        match is_busy {
            Ok(true) => found.insert(name, Standing::Busy),
            Ok(false) => {
                asked.push((name, event.commits));
                continue;
            }
            Err(_) => found.insert(name, Standing::Failed(Fault::Unreadable)),
        };
    }
    if asked.is_empty() {
        return (found, BTreeSet::new());
    }
    let ids = asked.iter().flat_map(|(_, ids)| ids);
    let ids: BTreeSet<&CommitId> = ids.copied().chain(others).collect();
    let there = match can_fetch(host, layout) {
        // Git would fetch what it lacks. The events wait for a newer Git (ARCHITECTURE section 7.3).
        Ok(true) => Err(Standing::Busy),
        Ok(false) => commits(host, &ids).ok_or(Standing::Failed(Fault::Git)),
        Err(_) => Err(Standing::Failed(Fault::Git)),
    };
    for (name, ids) in asked {
        let standing = match &there {
            Ok(there) if ids.iter().all(|id| there.get(id) == Some(&true)) => Standing::Here,
            Ok(there) if ids.iter().all(|id| there.contains_key(id)) => Standing::Unreached,
            Ok(_) => Standing::Gone,
            Err(standing) => *standing,
        };
        found.insert(name, standing);
    }
    let here = there.into_iter().flatten().filter(|(_, is_here)| *is_here);
    (found, here.map(|(id, _)| id.clone()).collect())
}

/// Those of the commits that Git has, and whether something reaches each, whatever is under way in the worktrees: a scan asks this
/// about commits that no event waits for. None in a partial clone with a Git that would fetch what it lacks.
pub fn reached<'c>(
    host: &mut impl Host,
    layout: &Layout,
    ids: &BTreeSet<&'c CommitId>,
) -> Result<Option<BTreeMap<&'c CommitId, bool>>, Fault> {
    if ids.is_empty() {
        return Ok(Some(BTreeMap::new()));
    }
    match can_fetch(host, layout) {
        Ok(true) => Ok(None),
        Ok(false) => commits(host, ids).ok_or(Fault::Git).map(Some),
        Err(_) => Err(Fault::Git),
    }
}

/// Those of the commits that Git has, and whether a ref or the `HEAD` of a worktree reaches each. None when Git fails.
fn commits<'c>(
    host: &mut impl Host,
    ids: &BTreeSet<&'c CommitId>,
) -> Option<BTreeMap<&'c CommitId, bool>> {
    let ids: Vec<&CommitId> = ids.iter().copied().collect();
    let printed = ask(host, &["cat-file", "--batch-check"], &lines(&ids))?;
    let kinds: Vec<&str> = printed.lines().collect();
    if kinds.len() != ids.len() {
        return None;
    }
    // An ID of the other object format can be the start of one here. Then the line has the whole one.
    let is_commit = |(id, line): &(&CommitId, &str)| {
        let rest = line.strip_prefix(id.as_str());
        rest.is_some_and(|rest| rest.starts_with(" commit "))
    };
    let there: Vec<&CommitId> = ids
        .into_iter()
        .zip(kinds)
        .filter(is_commit)
        .map(|(id, _)| id)
        .collect();
    if there.is_empty() {
        return Some(BTreeMap::new());
    }
    // It lists what the commits have and no ref does, so also every unreachable commit before them.
    let args = ["rev-list", "--stdin", "--not", "--all"];
    let printed = ask(host, &args, &lines(&there))?;
    let lost: BTreeSet<&str> = printed.lines().collect();
    let there = there.into_iter();
    let there = there.map(|id| (id, !lost.contains(id.as_str())));
    Some(there.collect())
}

fn ask(host: &mut impl Host, args: &[&str], stdin: &[u8]) -> Option<String> {
    let output = host.git(Repo::Code, args, stdin).ok()?;
    let printed = (output.status == 0).then_some(output.stdout)?;
    String::from_utf8(printed).ok()
}

fn lines(ids: &[&CommitId]) -> Vec<u8> {
    let ids = ids.iter().flat_map(|id| [id.as_str(), "\n"]);
    ids.collect::<String>().into_bytes()
}

/// Whether a sequence is under way in a worktree. Only the file system is asked.
pub fn is_busy(host: &mut impl Host, layout: &Layout, worktree: &str) -> Result<bool, HostError> {
    let Some(directory) = git_directory(host, layout, worktree)? else {
        return Ok(false);
    };
    for name in SEQUENCES {
        let found = there(host.metadata(&format!("{directory}/{name}")))?;
        if found.is_some_and(|found| found.kind == EntryKind::Dir) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Waits while Git ends the rebases of these worktrees, for a while. It calls `post-rewrite` as the last thing of a rebase
/// and removes the rebase after that, and no hook is called then. Without this the drain that the hook starts would find
/// the rebase under way, and the events would lie there until something else happens.
pub fn wait_for_ends(machine: &mut impl Machine, layout: &Layout, worktrees: &BTreeSet<String>) {
    for _ in 0..END_TRIES {
        let is_ending = |worktree: &String| is_busy(machine, layout, worktree).unwrap_or(false);
        if !worktrees.iter().any(is_ending) {
            return;
        }
        machine.pause(END_PAUSE);
    }
}

/// The Git directory of a worktree, found as Git finds it. None when there is no such worktree any more.
pub fn git_directory(
    host: &mut impl Host,
    layout: &Layout,
    worktree: &str,
) -> Result<Option<String>, HostError> {
    let worktree = worktree.trim_end_matches('/');
    let git = format!("{worktree}/.git");
    let kind = there(host.target_metadata(&git))?.map(|found| found.kind);
    if kind == Some(EntryKind::Dir) {
        return Ok(Some(git));
    }
    if kind == Some(EntryKind::File) {
        let bytes = host.read_file(&git, MAX_GIT_FILE)?;
        let text = String::from_utf8(bytes).unwrap_or_default();
        let path = text.strip_prefix("gitdir: ");
        let path = path.map(|path| path.trim_end_matches(['\n', '\r']));
        return Ok(path.map(|path| match path.starts_with('/') {
            true => path.to_string(),
            false => format!("{worktree}/{path}"),
        }));
    }
    // The environment can name a worktree that says nothing itself.
    let own = layout.worktree.as_deref();
    let is_own = own.is_some_and(|own| own.trim_end_matches('/') == worktree);
    Ok(is_own.then(|| layout.git_dir.clone()))
}

#[cfg(test)]
mod tests {
    use register_core::event::{self, AbsolutePath};
    use register_core::ids::Time;
    use register_core::marker::Markers;
    use register_host::fake::{Call, FakeHost};
    use register_host::{ObjectFormat, Output};

    use super::*;
    use crate::code::PARTIAL;
    use register_host::GitVersion;

    const HEADERS: [&str; 2] = ["cat-file", "--batch-check"];
    const LOST: [&str; 4] = ["rev-list", "--stdin", "--not", "--all"];

    fn layout(minor: u32) -> Layout {
        Layout {
            common_dir: "/code/.git".to_string(),
            git_dir: "/code/.git".to_string(),
            worktree: Some("/code".to_string()),
            is_bare: false,
            object_format: ObjectFormat::Sha1,
            git_version: GitVersion { major: 2, minor },
        }
    }

    fn answer(status: i32, printed: &str) -> Result<Output, HostError> {
        Ok(Output {
            status,
            stdout: printed.into(),
            stderr: Vec::new(),
        })
    }

    fn id(digit: char) -> String {
        digit.to_string().repeat(40)
    }

    /// How the commits `a…`, `b…` and so on stand, all made in one worktree.
    fn stand(host: &mut FakeHost, minor: u32, worktree: &str, digits: &str) -> Vec<Standing> {
        let commit = |digit| event::Commit {
            at: Time::new(1).unwrap(),
            commit: CommitId::new(&id(digit)).unwrap(),
            worktree: AbsolutePath::new(worktree).unwrap(),
            markers: Markers::new(BTreeMap::new()).unwrap(),
        };
        let commits: Vec<event::Commit> = digits.chars().map(commit).collect();
        let names = (1..).map(|number| EventName::new(number, 1, 0).unwrap());
        let asked = names.zip(&commits).map(|(event, commit)| Asked {
            event,
            worktree: commit.worktree.as_str(),
            commits: vec![&commit.commit],
        });
        let (found, here) = standings(host, &layout(minor), asked, &BTreeSet::new());
        let is_here = |standing: &&Standing| **standing == Standing::Here;
        assert_eq!(here.len(), found.values().filter(is_here).count());
        assert!(host.unexpected().is_empty(), "{:?}", host.unexpected());
        assert_eq!(host.missing(), 0);
        found.into_values().collect()
    }

    // REQ-LINEAGE-001: what Git says of each. One question for all, and none about a commit that is not here.
    #[test]
    fn git_is_asked_once_about_all_commits() {
        let (a, b, c, e) = (id('a'), id('b'), id('c'), id('e'));
        let mut host = FakeHost::new();
        let input = format!("{a}\n{b}\n{c}\n{e}\n");
        // The last one is only the start of an ID here.
        let kinds = format!("{a} commit 200\n{b} missing\n{c} commit 7\n{e}0123 commit 7\n");
        host.expect(
            Call::git(Repo::Code, &HEADERS, input.as_bytes()),
            answer(0, &kinds),
        );
        let input = format!("{a}\n{c}\n");
        // With the lost commit comes one before it that nobody asked about.
        let lost = format!("{c}\n{}\n", id('d'));
        host.expect(
            Call::git(Repo::Code, &LOST, input.as_bytes()),
            answer(0, &lost),
        );
        let gone = Standing::Gone;
        let expected = [Standing::Here, gone, Standing::Unreached, gone];
        assert_eq!(stand(&mut host, 50, "/code", "abce"), expected);
    }

    // REQ-LINEAGE-001 (ARCHITECTURE section 5.4): more commits are asked about in the same question. They are the event of nobody.
    #[test]
    fn commits_on_the_way_are_in_the_same_question() {
        let (a, b, c) = (id('a'), id('b'), id('c'));
        let mut host = FakeHost::new();
        let input = format!("{a}\n{b}\n{c}\n");
        let kinds = format!("{a} commit 200\n{b} commit 7\n{c} missing\n");
        host.expect(
            Call::git(Repo::Code, &HEADERS, input.as_bytes()),
            answer(0, &kinds),
        );
        host.expect(
            Call::git(Repo::Code, &LOST, format!("{a}\n{b}\n").as_bytes()),
            answer(0, &format!("{a}\n")),
        );
        let commit = |text: &str| CommitId::new(text).unwrap();
        let event = EventName::new(1, 1, 0).unwrap();
        let asked = || Asked {
            event,
            worktree: "/code",
            commits: Vec::new(),
        };
        let own = commit(&a);
        let one = Asked {
            commits: vec![&own],
            ..asked()
        };
        let others = BTreeSet::from([commit(&b), commit(&c)]);
        let (found, here) = standings(&mut host, &layout(50), [one].into_iter(), &others);
        assert_eq!(found, [(event, Standing::Unreached)].into());
        assert_eq!(here, [commit(&b)].into());
        assert!(host.unexpected().is_empty() && host.missing() == 0);
        // Without an event nothing is asked.
        let nobody = standings(&mut host, &layout(50), [].into_iter(), &others);
        assert_eq!(nobody, Default::default());
        assert!(host.unexpected().is_empty());
    }

    // REQ-CAPTURE-008: Git fails, or does not say as much as it was asked.
    #[test]
    fn an_answer_that_is_not_whole_is_a_failure() {
        let a = id('a');
        let input = format!("{a}\n");
        for (kinds, lost) in [
            (answer(128, ""), None),
            (answer(0, ""), None),
            (answer(0, &format!("{a} commit 1\n")), Some(answer(128, ""))),
        ] {
            let mut host = FakeHost::new();
            host.expect(Call::git(Repo::Code, &HEADERS, input.as_bytes()), kinds);
            if let Some(lost) = lost {
                host.expect(Call::git(Repo::Code, &LOST, input.as_bytes()), lost);
            }
            let failed = [Standing::Failed(Fault::Git)];
            assert_eq!(stand(&mut host, 50, "/code", "a"), failed);
        }
    }

    // REQ-NFR-005, ARCHITECTURE section 7.3: a Git that would fetch what it lacks is asked nothing in a partial clone.
    #[test]
    fn an_old_git_is_not_asked_in_a_partial_clone() {
        let a = id('a');
        let input = format!("{a}\n");
        let config = ["config", "--get-regexp", PARTIAL];
        for (status, expected) in [
            (0, Standing::Busy),
            (1, Standing::Here),
            (128, Standing::Failed(Fault::Git)),
        ] {
            let mut host = FakeHost::new();
            host.expect(Call::git(Repo::Code, &config, b""), answer(status, ""));
            if status == 1 {
                let kind = format!("{a} commit 1\n");
                host.expect(
                    Call::git(Repo::Code, &HEADERS, input.as_bytes()),
                    answer(0, &kind),
                );
                host.expect(
                    Call::git(Repo::Code, &LOST, input.as_bytes()),
                    answer(0, ""),
                );
            }
            assert_eq!(stand(&mut host, 44, "/code", "a"), [expected]);
        }
    }

    // REQ-LINEAGE-001: the Git directory of a worktree is where its own `.git` says, by a whole or a relative path.
    #[test]
    fn the_sequence_of_the_own_worktree_counts() {
        for (link, directory) in [
            ("gitdir: /code/.git/worktrees/w\n", "/code/.git/worktrees/w"),
            (
                "gitdir: ../code/.git/worktrees/w",
                "/w/../code/.git/worktrees/w",
            ),
        ] {
            let mut host = FakeHost::new();
            host.write_file_atomic("/w/.git", link.as_bytes()).unwrap();
            host.write_file_atomic(&format!("{directory}/rebase-merge/done"), b"")
                .unwrap();
            assert_eq!(stand(&mut host, 50, "/w/", "a"), [Standing::Busy]);
        }
        // The environment names the Git directory of this one.
        let mut host = FakeHost::new();
        host.write_file_atomic("/code/.git/sequencer/todo", b"")
            .unwrap();
        let mut layout = layout(50);
        layout.worktree = Some("/tree".to_string());
        assert_eq!(is_busy(&mut host, &layout, "/tree"), Ok(true));
        // One that is gone has no sequence.
        assert_eq!(is_busy(&mut host, &layout, "/gone"), Ok(false));
        // A file of that name is none.
        let mut host = FakeHost::new();
        host.write_file_atomic("/code/.git/rebase-merge", b"")
            .unwrap();
        assert_eq!(is_busy(&mut host, &layout, "/tree"), Ok(false));
    }
}
