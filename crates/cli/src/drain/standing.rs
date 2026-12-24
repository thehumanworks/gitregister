//! How the commits of the queue stand in the repository (ARCHITECTURE section 5.1).

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::{Fault, Standing};
use register_core::event::{self, EventName};
use register_core::ids::CommitId;
use register_host::{EntryKind, GitVersion, Host, HostError, Layout, Repo};

use crate::place::there;

/// The most bytes in the file `.git` of a linked worktree.
const MAX_GIT_FILE: u64 = 64 * 1024;

/// What a rebase, `git am`, and a cherry-pick or revert of several commits have in the Git directory while they last.
const SEQUENCES: [&str; 3] = ["rebase-merge", "rebase-apply", "sequencer"];

/// The oldest Git that knows `GIT_NO_LAZY_FETCH`, which the host sets, as in `code`.
const NEVER_FETCHES: GitVersion = GitVersion {
    major: 2,
    minor: 45,
};

/// The keys of the configuration that only a partial clone has.
const PARTIAL: &str = r"^(extensions\.partialclone|remote\..*\.(promisor|partialclonefilter))$";

/// Says it for each event. However many there are, Git is started twice.
pub fn standings<'c>(
    host: &mut impl Host,
    layout: &Layout,
    commits: impl Iterator<Item = (EventName, &'c event::Commit)>,
) -> BTreeMap<EventName, Standing> {
    let mut found = BTreeMap::new();
    let mut worktrees = BTreeMap::new();
    let mut asked: Vec<(EventName, &CommitId)> = Vec::new();
    for (name, commit) in commits {
        let worktree = commit.worktree.as_str();
        let is_busy = worktrees
            .entry(worktree)
            .or_insert_with(|| is_busy(host, layout, worktree));
        match is_busy {
            Ok(true) => found.insert(name, Standing::Busy),
            Ok(false) => {
                asked.push((name, &commit.commit));
                continue;
            }
            Err(_) => found.insert(name, Standing::Failed(Fault::Unreadable)),
        };
    }
    if asked.is_empty() {
        return found;
    }
    let ids: BTreeSet<&CommitId> = asked.iter().map(|(_, id)| *id).collect();
    let reached = match can_fetch(host, layout) {
        // Git would fetch what it lacks. The events wait for a newer Git (ARCHITECTURE section 7.3).
        Some(true) => Err(Standing::Busy),
        Some(false) => reached(host, &ids).ok_or(Standing::Failed(Fault::Git)),
        None => Err(Standing::Failed(Fault::Git)),
    };
    for (name, id) in asked {
        let standing = match &reached {
            Ok(reached) if reached.contains(id) => Standing::Here,
            Ok(_) => Standing::Gone,
            Err(standing) => *standing,
        };
        found.insert(name, standing);
    }
    found
}

/// Whether Git would ask a remote for objects that are not here. None when it does not say.
fn can_fetch(host: &mut impl Host, layout: &Layout) -> Option<bool> {
    if layout.git_version >= NEVER_FETCHES {
        return Some(false);
    }
    let output = host.git(Repo::Code, &["config", "--get-regexp", PARTIAL], b"");
    match output.ok()?.status {
        0 => Some(true),
        // There is no such key.
        1 => Some(false),
        _ => None,
    }
}

/// Those of the commits that are here and that a ref or the `HEAD` of a worktree reaches. None when Git fails.
fn reached<'c>(
    host: &mut impl Host,
    ids: &BTreeSet<&'c CommitId>,
) -> Option<BTreeSet<&'c CommitId>> {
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
    let here: Vec<&CommitId> = ids
        .into_iter()
        .zip(kinds)
        .filter(is_commit)
        .map(|(id, _)| id)
        .collect();
    if here.is_empty() {
        return Some(BTreeSet::new());
    }
    // It lists what the commits have and no ref does, so also every unreachable commit before them.
    let args = ["rev-list", "--stdin", "--not", "--all"];
    let printed = ask(host, &args, &lines(&here))?;
    let lost: BTreeSet<&str> = printed.lines().collect();
    let here = here.into_iter();
    Some(here.filter(|id| !lost.contains(id.as_str())).collect())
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

/// The Git directory of a worktree, found as Git finds it. None when there is no such worktree any more.
fn git_directory(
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
    use register_core::event::AbsolutePath;
    use register_core::ids::Time;
    use register_core::marker::Markers;
    use register_host::fake::{Call, FakeHost};
    use register_host::{ObjectFormat, Output};

    use super::*;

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
        let found = standings(host, &layout(minor), names.zip(&commits));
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
        let expected = [Standing::Here, gone, gone, gone];
        assert_eq!(stand(&mut host, 50, "/code", "abce"), expected);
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
            host.append("/w/.git", link.as_bytes()).unwrap();
            host.append(&format!("{directory}/rebase-merge/done"), b"")
                .unwrap();
            assert_eq!(stand(&mut host, 50, "/w/", "a"), [Standing::Busy]);
        }
        // The environment names the Git directory of this one.
        let mut host = FakeHost::new();
        host.append("/code/.git/sequencer/todo", b"").unwrap();
        let mut layout = layout(50);
        layout.worktree = Some("/tree".to_string());
        assert_eq!(is_busy(&mut host, &layout, "/tree"), Ok(true));
        // One that is gone has no sequence.
        assert_eq!(is_busy(&mut host, &layout, "/gone"), Ok(false));
        // A file of that name is none.
        let mut host = FakeHost::new();
        host.append("/code/.git/rebase-merge", b"").unwrap();
        assert_eq!(is_busy(&mut host, &layout, "/tree"), Ok(false));
    }
}
