//! The way through the commits of a range, in pieces (ARCHITECTURE section 5.7, "`log`"). The range is turned into IDs once,
//! so every piece goes on where the one before ended, whatever becomes of the branches meanwhile.

use std::collections::{BTreeMap, BTreeSet};
use std::vec::IntoIter;

use register_core::ids::CommitId;
use register_host::Host;

use super::{Code, NO_FETCH, Told, cannot_list, is_never_asked, no_commit, not_understood};

/// How many commits the first piece of a walk has, and how many are described at once.
const PIECE: usize = 1_000;

/// How many commits a piece of a walk can grow to.
const LARGEST_PIECE: usize = 100_000;

/// How far the commits of a range were listed and read.
pub struct Walk {
    /// What `rev-list` is given: the IDs to start from, and with a `^` those to leave out.
    ends: String,
    /// How many commits were listed.
    place: usize,
    /// How many the next piece has.
    piece: usize,
    /// How many commits were read.
    read: usize,
    /// The commits that are not listed yet, when one was found missing. Git is not asked for them any more.
    rest: Option<IntoIter<CommitId>>,
    /// Whether there are no more.
    pub is_over: bool,
    /// Whether this clone lacks a commit of the range, so that it and those behind it are left out.
    pub is_cut: bool,
}

/// What `rev-list` said of a walk.
#[derive(Default)]
struct Listed {
    /// The commits, each with its parents when those were asked for.
    commits: Vec<(CommitId, Vec<CommitId>)>,
    /// Whether it came to one that is not here.
    is_cut: bool,
}

impl<H: Host> Code<'_, H> {
    /// Turns a range into the IDs that every piece of its walk starts from. It is one argument, of the forms that
    /// [`Code::range`] takes.
    pub fn walk(&mut self, range: &str) -> Result<Walk, String> {
        if is_never_asked(range) {
            return Err(no_commit(range));
        }
        // `rev-parse` has no option that keeps an old Git from fetching a commit that a name leads through.
        if self.can_fetch {
            self.first(range)?;
        }
        let ends = self.ends(range)?;
        let commits = self.commits_of(&ends)?;
        // `rev-parse` prints nothing for names that Git does not know, and for a range that is empty by itself.
        if ends.is_empty() || commits.is_none() {
            let first = self.first(range)?;
            if commits.is_some() && !first.is_empty() {
                return Err(not_understood("rev-parse"));
            }
        }
        let mut ends = commits.ok_or_else(|| no_commit(range))?;
        // `rev-list A...B` starts from A, which decides the order of commits of the same second. `rev-parse` prints B first.
        if range.contains("...") {
            ends.reverse();
        }
        Ok(Walk {
            is_over: ends.iter().all(|end| end.starts_with('^')),
            ends: ends.iter().map(|end| format!("{end}\n")).collect(),
            place: 0,
            piece: PIECE,
            read: 0,
            rest: None,
            is_cut: false,
        })
    }

    /// The next commits of a walk, at most `most`. When [`Code::read`] gives less than these, one is not here: the others are
    /// forgotten, and what comes next goes on after those that were read.
    pub fn next(&mut self, walk: &mut Walk, most: usize) -> Result<Vec<CommitId>, String> {
        let size = walk.piece.min(most);
        if walk.is_over || size == 0 {
            return Ok(Vec::new());
        }
        walk.piece = walk.piece.saturating_mul(2).min(LARGEST_PIECE);
        if let Some(rest) = &mut walk.rest {
            let ids = rest.by_ref().take(size).collect();
            walk.is_over = rest.len() == 0;
            return Ok(ids);
        }
        let place = format!("--skip={}", walk.place);
        let count = format!("--max-count={size}");
        let Listed { commits, is_cut } = self.listed(walk, &[&place, &count])?;
        walk.is_cut |= is_cut;
        walk.is_over = commits.len() < size;
        walk.place = walk.place.saturating_add(commits.len());
        Ok(commits.into_iter().map(|(id, _)| id).collect())
    }

    /// Reads the subject lines and the messages of commits that [`Code::next`] gave. When one of them is not here, these are
    /// the ones before it, and the walk goes on after them with those that do not lie behind it.
    pub fn read(&mut self, walk: &mut Walk, ids: &[CommitId]) -> Result<Vec<Told>, String> {
        let mut found = Vec::new();
        for ids in ids.chunks(PIECE) {
            let here = self.told(ids)?;
            let is_whole = here.len() == ids.len();
            walk.read = walk.read.saturating_add(here.len());
            found.extend(here);
            if !is_whole {
                walk.is_cut = true;
                // Whoever takes commits away while this runs does not make it start again and again.
                let rest = match walk.rest {
                    Some(_) => Vec::new(),
                    None => self.beside_the_missing(walk)?,
                };
                walk.is_over = rest.is_empty();
                walk.rest = Some(rest.into_iter());
                break;
            }
        }
        Ok(found)
    }

    /// The commits of a walk that were not read and are here, without those that only a missing commit leads to. Git lists
    /// these when a commit-graph tells it the way.
    fn beside_the_missing(&mut self, walk: &Walk) -> Result<Vec<CommitId>, String> {
        let listed = self.listed(walk, &["--parents"])?.commits;
        let mut here = BTreeSet::new();
        for listed in listed.chunks(LARGEST_PIECE) {
            let ids: Vec<CommitId> = listed.iter().map(|(id, _)| id.clone()).collect();
            here.extend(self.here(&ids)?);
        }
        let ways = listed.iter().filter(|(id, _)| here.contains(id));
        let ways: BTreeMap<&CommitId, &Vec<CommitId>> =
            ways.map(|(id, parents)| (id, parents)).collect();
        let starts: Vec<CommitId> = walk.ends.lines().filter_map(CommitId::new).collect();
        let mut to_see: Vec<&CommitId> = starts.iter().collect();
        let mut reached = BTreeSet::new();
        while let Some(id) = to_see.pop() {
            if let Some(parents) = ways.get(id)
                && reached.insert(id)
            {
                to_see.extend(parents.iter());
            }
        }
        let ids = listed.iter().map(|(id, _)| id);
        let ids = ids.filter(|id| reached.contains(id));
        Ok(ids.skip(walk.read).cloned().collect())
    }

    /// Those of these commits that are here.
    fn here(&mut self, ids: &[CommitId]) -> Result<Vec<CommitId>, String> {
        if !self.can_fetch {
            let found = self.objects(ids.iter().map(|id| id.as_str().to_string()))?;
            return Ok(found.into_iter().flatten().collect());
        }
        // `cat-file` would fetch. An old `rev-list` leaves out what it cannot describe.
        let asked: String = ids.iter().map(|id| format!("{}\n", id.as_str())).collect();
        let options = [
            "--no-walk=unsorted",
            "--ignore-missing",
            NO_FETCH,
            "--no-commit-header",
            "--format=%H",
            "--stdin",
        ];
        let printed = self.answer("rev-list", &options, asked.as_bytes())?;
        let ids = printed.split_terminator('\n').map(CommitId::new);
        let ids: Option<Vec<CommitId>> = ids.collect();
        ids.ok_or_else(|| not_understood("rev-list"))
    }

    /// The commits that `rev-list` gives for a walk.
    fn listed(&mut self, walk: &Walk, options: &[&str]) -> Result<Listed, String> {
        let args = [&["--missing=print"], options, &["--stdin"]].concat();
        let printed = self.answer("rev-list", &args, walk.ends.as_bytes())?;
        let mut listed = Listed::default();
        for line in printed.split_terminator('\n') {
            let missing = line.strip_prefix('?');
            let ids = missing.unwrap_or(line).split(' ').map(CommitId::new);
            let ids: Option<Vec<CommitId>> = ids.collect();
            let mut ids = ids.ok_or_else(|| not_understood("rev-list"))?.into_iter();
            let id = ids.next().ok_or_else(|| not_understood("rev-list"))?;
            match missing {
                Some(_) => listed.is_cut = true,
                None => listed.commits.push((id, ids.collect())),
            }
        }
        Ok(listed)
    }

    /// How many commits a walk has from its beginning to its end.
    pub(super) fn count(&mut self, walk: &Walk) -> Result<u64, String> {
        if let Some(rest) = &walk.rest {
            return Ok(walk.read.saturating_add(rest.len()) as u64);
        }
        let args = ["--count", NO_FETCH, "--stdin"];
        let printed = self.answer("rev-list", &args, walk.ends.as_bytes())?;
        let count = printed.trim_end().parse();
        count.map_err(|_| not_understood("rev-list"))
    }

    /// The IDs that a range stands for, with a `^` before those that it leaves out.
    pub(super) fn ends(&mut self, range: &str) -> Result<Vec<String>, String> {
        let args = ["--revs-only", "--end-of-options", range];
        let printed = self.answer("rev-parse", &args, b"")?;
        let ends: Vec<String> = printed.split_terminator('\n').map(str::to_string).collect();
        let is_id = |end: &String| CommitId::new(end.strip_prefix('^').unwrap_or(end)).is_some();
        match ends.iter().all(is_id) {
            true => Ok(ends),
            false => Err(not_understood("rev-parse")),
        }
    }

    /// The same with the commit that each of them is or leads to, or none when one leads to no commit. `rev-list` takes the
    /// name of a file or a directory too: it lists nothing for it, and the whole history for a range that excludes it.
    pub(super) fn commits_of(&mut self, ends: &[String]) -> Result<Option<Vec<String>>, String> {
        let ids = ends.iter().map(|end| end.strip_prefix('^').unwrap_or(end));
        let found = self.objects(ids.map(|id| format!("{id}^{{commit}}")))?;
        let commits = ends.iter().zip(found).map(|(end, commit)| {
            let sign = if end.starts_with('^') { "^" } else { "" };
            commit.map(|commit| format!("{sign}{}", commit.as_str()))
        });
        Ok(commits.collect())
    }

    /// What `rev-list` prints for the first commit of a range. The error is that it does not take the range.
    fn first(&mut self, range: &str) -> Result<Vec<u8>, String> {
        let listed = self.rev_list(&[NO_FETCH, "--max-count=1"], range, &[])?;
        listed.ok_or_else(|| cannot_list(range, false))
    }
}
