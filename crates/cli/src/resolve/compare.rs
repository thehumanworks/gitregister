//! Which commits have an equal patch, as far as this clone can tell (ARCHITECTURE section 5.7). Everything here asks the
//! user's repository, and none of it fetches.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::CommitId;
use register_host::Host;
use register_host::transport::is_partial_clone;

use super::ask::{Ask, Ended, MOST_FAILURES, is_refused, lines};
use super::printed::{
    Change, Paths, changes, reached_in_changes, reached_in_patches, without_text,
};
use crate::advice;
use crate::code::{Code, not_understood};

/// The files that each commit on standard input changes, with their objects. The host allows this form alone.
const CHANGED_FILES: [&str; 9] = [
    "-c",
    "core.fsmonitor=false",
    "diff-tree",
    "--stdin",
    "--root",
    "-r",
    "-z",
    "--no-renames",
    "--ignore-submodules=none",
];

/// The patches of the commits on standard input, whatever the user has set for a diff. The host allows this form alone.
const PATCHES: [&str; 14] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "diff.suppressBlankEmpty=false",
    "diff-tree",
    "--stdin",
    "--root",
    "-r",
    "-p",
    "--no-ext-diff",
    "--no-textconv",
    "--no-renames",
    "--full-index",
    "--ignore-submodules=none",
];

/// How an answer starts that has no candidates because none could be looked for.
const NOT_SEARCHED: &str = "No candidates were looked for";

/// Why there are none when Git fails on every commit, as with a setting that it refuses.
const NO_PATCHES: &str =
    "Git makes no patch of the commits that would be compared. 'git show' of one of them says why";

/// Why a commit cannot be compared with others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Obstacle {
    /// A partial clone does not have the content that it changed.
    LacksFiles,
    /// A shallow clone does not have its parents, and Git shows it as if it had added every file.
    EndOfHistory,
    /// Its patch is more than there is memory for.
    TooLarge,
    /// Git shows a file that it changes as no text. An old Git takes every such change of a file for the same, and a newer
    /// one tells a copy on another base from its original.
    NoText,
    /// Git fails on it, as when an object is lost, or lists files that it changes and makes no patch.
    NoPatch,
    /// Git failed so often before that this one was not asked about.
    NotReached,
}

impl Obstacle {
    pub fn as_str(self) -> &'static str {
        match self {
            Obstacle::LacksFiles => "this partial clone lacks files of the change",
            Obstacle::EndOfHistory => "the history of this shallow clone ends there",
            Obstacle::TooLarge => "the change is too large",
            Obstacle::NoText => "a part of the change is not text to Git",
            Obstacle::NoPatch => "Git makes no patch of the change",
            Obstacle::NotReached => {
                "Git failed 500 times, on 250 commits or more, and no more were looked at; a setting that Git refuses can be the cause"
            }
        }
    }
}

/// A commit that could not be compared, with the paths that it changes if they are known.
struct Uncompared {
    why: Obstacle,
    paths: Option<Paths>,
}

/// What is known of the changes of commits. It can be asked again with a newer ledger, and asks Git only about the commits
/// that are new then.
#[derive(Default)]
pub struct Comparison {
    /// The commits that others are compared with, of those that change something, and the paths of each once.
    asked: BTreeMap<CommitId, Change>,
    paths: BTreeSet<Paths>,
    patches: BTreeMap<CommitId, String>,
    /// The commits by the ID of their patch.
    same: BTreeMap<String, BTreeSet<CommitId>>,
    uncompared: BTreeMap<CommitId, Uncompared>,
    /// Whether Git has listed the files of a commit, and whether it has made a patch.
    has_list: bool,
    has_patch: bool,
    /// Every commit that was looked at.
    seen: BTreeSet<CommitId>,
    /// Why nothing can be compared here, if so.
    not_searched: Option<String>,
}

impl Comparison {
    /// Compares `asked`, which are here and the same ones each time, with `linked`. The answer is a sentence without its
    /// period that says why nothing could be compared, if so.
    pub fn compare<H: Host>(
        &mut self,
        code: &mut Code<'_, H>,
        asked: &[CommitId],
        linked: &BTreeSet<CommitId>,
    ) -> Result<Option<String>, String> {
        if self.not_searched.is_none() {
            self.not_searched = code.would_fetch(NOT_SEARCHED);
        }
        if self.not_searched.is_some() || asked.is_empty() || linked.is_empty() {
            return Ok(self.not_searched.clone());
        }
        let new: Vec<CommitId> = linked.difference(&self.seen).cloned().collect();
        let mut commits: Vec<CommitId> = asked
            .iter()
            .filter(|id| !self.seen.contains(id))
            .cloned()
            .collect();
        let names = new.iter().map(|id| format!("{}^{{commit}}", id.as_str()));
        let here = match code.objects(names) {
            Ok(here) => here,
            // `cat-file` refuses some settings for a diff too.
            Err(_) if is_refused(code, &CHANGED_FILES)? => {
                self.not_searched = Some(format!("{NOT_SEARCHED}: {NO_PATCHES}"));
                return Ok(self.not_searched.clone());
            }
            Err(error) => return Err(error),
        };
        let here = new
            .iter()
            .zip(here)
            .filter(|(id, one)| one.as_ref() == Some(*id));
        let here = here.map(|(id, _)| id).filter(|id| !asked.contains(id));
        commits.extend(here.cloned());
        self.seen.extend(new);
        self.seen.extend(asked.iter().cloned());

        for id in ends(code, &commits)? {
            self.leave(id, Obstacle::EndOfHistory, None);
        }
        commits.retain(|id| !self.uncompared.contains_key(id));
        let asked: BTreeSet<&CommitId> = asked.iter().collect();
        let is_partial = is_partial(code)?;
        let why = match self.read_changes(code, &commits, &asked, is_partial)? {
            Listed::Changes(alike) => {
                let is_made = self.read_patches_of(code, alike, linked, is_partial)?;
                (!is_made).then_some(NO_PATCHES)
            }
            Listed::LacksDirectories => Some("this partial clone lacks directories of the history"),
            Listed::Nothing => Some(NO_PATCHES),
        };
        self.not_searched = why.map(|why| format!("{NOT_SEARCHED}: {why}"));
        Ok(self.not_searched.clone())
    }

    /// The commits whose patch is equal to that of a commit, itself and those without a session among them. The core leaves
    /// these out.
    pub fn same_as(&self, commit: &CommitId) -> Vec<CommitId> {
        let patch = self.patches.get(commit);
        let same = patch.and_then(|patch| self.same.get(patch));
        same.into_iter().flatten().cloned().collect()
    }

    /// Why a commit could not be compared with any other, if so.
    pub fn obstacle(&self, commit: &CommitId) -> Option<Obstacle> {
        self.uncompared.get(commit).map(|one| one.why)
    }

    /// How many of `linked` could not be compared with a commit, although their patch may be equal.
    pub fn uncompared_with(
        &self,
        commit: &CommitId,
        linked: &BTreeSet<CommitId>,
    ) -> BTreeMap<Obstacle, usize> {
        let mut counts = BTreeMap::new();
        let Some(change) = self.asked.get(commit) else {
            return counts;
        };
        for (id, other) in &self.uncompared {
            let may_be_same = other.paths.as_ref().is_none_or(|it| *it == change.paths);
            if may_be_same && id != commit && linked.contains(id) {
                *counts.entry(other.why).or_default() += 1;
            }
        }
        counts
    }

    fn leave(&mut self, id: CommitId, why: Obstacle, paths: Option<Paths>) {
        self.uncompared.insert(id, Uncompared { why, paths });
    }

    /// Reads what commits change, those of `asked` first, and gives the others that change the same paths as one of those.
    fn read_changes<H: Host>(
        &mut self,
        code: &mut Code<'_, H>,
        ids: &[CommitId],
        asked: &BTreeSet<&CommitId>,
        is_partial: bool,
    ) -> Result<Listed, String> {
        let mut alike = BTreeMap::new();
        let mut lacks_directories = false;
        let (mut first, others): (Vec<_>, Vec<_>) =
            ids.iter().cloned().partition(|id| asked.contains(id));
        // In a partial clone Git fails for the directories that nobody fetched, and not for one damaged commit.
        let ask = Ask {
            command: &CHANGED_FILES,
            reached: reached_in_changes,
            most_failures: if is_partial { 1 } else { MOST_FAILURES },
            looks_for_refusal: !is_partial,
        };
        loop {
            let ended = ask.each(code, &first, &others, &mut |_, ids, answer| {
                let printed = match answer {
                    Ok(printed) => printed,
                    Err(Obstacle::NoPatch | Obstacle::NotReached) if is_partial => {
                        lacks_directories = true;
                        return Ok(());
                    }
                    Err(why) => {
                        self.has_list |= why == Obstacle::TooLarge;
                        ids.iter().for_each(|id| self.leave(id.clone(), why, None));
                        return Ok(());
                    }
                };
                for (id, change) in changes(printed).ok_or_else(|| not_understood("diff-tree"))? {
                    self.has_list = true;
                    if asked.contains(&id) {
                        self.paths.insert(change.paths.clone());
                        self.asked.insert(id, change);
                    } else if self.paths.contains(&change.paths) {
                        alike.insert(id, change);
                    }
                }
                Ok(())
            })?;
            match ended {
                _ if lacks_directories => return Ok(Listed::LacksDirectories),
                Ended::Refused => return Ok(Listed::Nothing),
                Ended::All => break,
                Ended::WithoutTheOthers => first.clear(),
            }
        }
        // Git has listed nothing when it failed on those asked about and on others, and not when they change nothing.
        let has_failed = |id: &&CommitId| {
            let why = self.obstacle(id);
            matches!(why, Some(Obstacle::NoPatch | Obstacle::NotReached))
        };
        let is_asked = |id: &&CommitId| asked.contains(*id);
        let (first, others): (Vec<_>, Vec<_>) = ids.iter().filter(has_failed).partition(is_asked);
        if !self.has_list && !first.is_empty() && !others.is_empty() {
            return Ok(Listed::Nothing);
        }
        Ok(Listed::Changes(alike))
    }

    /// Reads the patches of `alike`, and of the commits asked for that have none yet and may have one equal to that of a linked
    /// commit. One of `alike` needs none when Git made none of the commits asked for with the same paths. The answer is no when
    /// Git has made none at all.
    fn read_patches_of<H: Host>(
        &mut self,
        code: &mut Code<'_, H>,
        mut alike: BTreeMap<CommitId, Change>,
        linked: &BTreeSet<CommitId>,
        is_partial: bool,
    ) -> Result<bool, String> {
        // How many commits change the same paths, and how many of them are linked. Those asked for can be linked too.
        let mut groups: BTreeMap<&Paths, (usize, usize)> = BTreeMap::new();
        for (id, change) in self.asked.iter().chain(&alike) {
            let (all, with_link) = groups.entry(&change.paths).or_default();
            *all += 1;
            *with_link += usize::from(linked.contains(id));
        }
        let waiting = self.asked.iter().filter(|(id, change)| {
            let is_known = self.patches.contains_key(id) || self.uncompared.contains_key(id);
            let group = groups.get(&change.paths);
            !is_known && group.is_some_and(|(all, with_link)| *all > 1 && *with_link > 0)
        });
        let waiting: Vec<(CommitId, Change)> = waiting
            .map(|(id, change)| (id.clone(), change.clone()))
            .collect();
        let mut first: Vec<CommitId> = waiting.iter().map(|(id, _)| id.clone()).collect();
        let mut others: Vec<CommitId> = alike.keys().cloned().collect();
        alike.extend(waiting);
        if is_partial && !alike.is_empty() {
            let files: BTreeSet<&String> = alike.values().flat_map(|one| &one.files).collect();
            let found = code.objects(files.iter().map(|id| (*id).clone()))?;
            let missing = files.into_iter().zip(found);
            let missing = missing.filter(|(_, found)| found.is_none());
            let missing: BTreeSet<String> = missing.map(|(id, _)| id.clone()).collect();
            let lacks = |_: &CommitId, one: &mut Change| !one.files.is_disjoint(&missing);
            for (id, change) in alike.extract_if(.., lacks) {
                self.leave(id, Obstacle::LacksFiles, Some(change.paths));
            }
        }
        first.retain(|id| alike.contains_key(id));
        others.retain(|id| alike.contains_key(id));
        let is_none = first.is_empty() && others.is_empty();
        // Git has listed files, so it does not refuse every commit.
        let ask = Ask {
            command: &PATCHES,
            reached: reached_in_patches,
            most_failures: MOST_FAILURES,
            looks_for_refusal: false,
        };
        while ask.each(
            code,
            &first,
            &others,
            &mut |code, ids, answer| match answer {
                Ok(printed) => {
                    self.has_patch = true;
                    self.read_patches(code, ids, printed, &alike)
                }
                Err(why) => {
                    self.has_patch |= why == Obstacle::TooLarge;
                    self.leave_all(ids, why, &alike);
                    Ok(())
                }
            },
        )? == Ended::WithoutTheOthers
        {
            first.clear();
            // Without any patch they are asked about all the same: they tell a setting that Git refuses from a damaged commit.
            if self.has_patch {
                let made = self.asked.iter();
                let made = made.filter(|(id, _)| self.patches.contains_key(id));
                let made: BTreeSet<&Paths> = made.map(|(_, change)| &change.paths).collect();
                others.retain(|id| alike.get(id).is_some_and(|one| made.contains(&one.paths)));
            }
        }
        Ok(is_none || self.has_patch)
    }

    /// Reads the IDs of these patches of `ids`.
    fn read_patches<H: Host>(
        &mut self,
        code: &mut Code<'_, H>,
        ids: &[CommitId],
        patches: &[u8],
        changes: &BTreeMap<CommitId, Change>,
    ) -> Result<(), String> {
        let without_text = without_text(patches, ids);
        let printed = code.answer("patch-id", &["--stable"], patches)?;
        for line in printed.lines() {
            let pair = line.split_once(' ');
            let pair =
                pair.and_then(|(patch, id)| Some((CommitId::new(patch)?, CommitId::new(id)?)));
            let Some((patch, id)) = pair.filter(|(_, id)| changes.contains_key(id)) else {
                return Err(not_understood("patch-id"));
            };
            if without_text.contains(&id) {
                continue;
            }
            let patch = patch.as_str().to_string();
            self.same
                .entry(patch.clone())
                .or_default()
                .insert(id.clone());
            self.patches.insert(id, patch);
        }
        for id in ids {
            if without_text.contains(id) {
                self.leave_all(std::slice::from_ref(id), Obstacle::NoText, changes);
            } else if !self.patches.contains_key(id) {
                self.leave_all(std::slice::from_ref(id), Obstacle::NoPatch, changes);
            }
        }
        Ok(())
    }

    fn leave_all(&mut self, ids: &[CommitId], why: Obstacle, changes: &BTreeMap<CommitId, Change>) {
        for id in ids {
            let paths = changes.get(id).map(|one| one.paths.clone());
            self.leave(id.clone(), why, paths);
        }
    }
}

/// What the first of the two commands says of many commits.
enum Listed {
    /// Those that change the same paths as a commit that is asked about.
    Changes(BTreeMap<CommitId, Change>),
    /// Git lists the files of none.
    Nothing,
    /// This partial clone has not what Git needs to list them.
    LacksDirectories,
}

/// Those of these commits at which the history of a shallow clone ends. A real first commit is one of them too: Git tells no
/// difference.
fn ends<H: Host>(code: &mut Code<'_, H>, ids: &[CommitId]) -> Result<Vec<CommitId>, String> {
    if ids.is_empty() || !code.is_shallow()? {
        return Ok(Vec::new());
    }
    let without_parents = ["--no-walk", "--max-parents=0", "--stdin"];
    let printed = code.answer("rev-list", &without_parents, &lines(ids))?;
    let ends: Option<Vec<CommitId>> = printed.lines().map(CommitId::new).collect();
    ends.ok_or_else(|| not_understood("rev-list"))
}

fn is_partial<H: Host>(code: &mut Code<'_, H>) -> Result<bool, String> {
    let is_partial = is_partial_clone(code.machine());
    is_partial.map_err(|error| advice::of_host(&error, code.program()))
}
