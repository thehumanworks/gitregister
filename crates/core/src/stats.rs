//! How many commits of a range are linked, by agent, author and top-level directory (REQ-QUERY-008, ARCHITECTURE section 5.7).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{SessionId, SessionKey};

/// How many of the paths are named. The others are counted together.
pub const MOST_PATHS: usize = 20;

/// The most bytes that the different addresses and paths of a range may have together. A repository can hold a name of any
/// length, and a new one in each commit.
pub const MOST_BYTES: usize = 16 * 1024 * 1024;

/// What a name takes beside its bytes, about.
const ENTRY: usize = 48;

/// What is counted of a commit.
#[derive(Debug, Clone, Default)]
pub struct Commit<'c> {
    /// The sessions with a link that counts.
    pub sessions: Vec<&'c SessionKey>,
    /// Whether its message names a session that no link of it records.
    pub names_one: bool,
    /// The address of the author, if it is known.
    pub author: Option<&'c str>,
    /// What it changes in the top directory: the files there and the directories. None for a merge.
    pub paths: BTreeSet<&'c [u8]>,
}

/// A number of commits, and how many of them have a link that counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Count {
    pub commits: u64,
    pub linked: u64,
}

/// The commits and the sessions of an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider<'s> {
    pub kind: &'s str,
    pub commits: u64,
    pub sessions: u64,
}

/// The paths with the most linked commits, and the others together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths<'s> {
    pub first: Vec<(&'s [u8], Count)>,
    /// How many others there are, and how many commits touch one of them.
    pub others: (u64, Count),
}

/// The names have more than [`MOST_BYTES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooManyNames;

/// What was counted so far.
#[derive(Debug, Clone, Default)]
pub struct Stats {
    all: Count,
    named_only: u64,
    /// The commits and the sessions of each kind.
    providers: BTreeMap<String, (u64, BTreeSet<SessionId>)>,
    authors: BTreeMap<String, Count>,
    paths: BTreeMap<Vec<u8>, Path>,
    /// How many commits touch exactly these paths, by their numbers. With it a commit that touches two of the paths that are
    /// not named is counted once. A repository has few such sets beside its commits.
    touched: BTreeMap<Vec<u32>, Count>,
    /// What the names and the sets take.
    bytes: usize,
}

#[derive(Debug, Clone, Copy)]
struct Path {
    number: u32,
    count: Count,
}

impl Count {
    fn add(&mut self, other: Count) {
        self.commits = self.commits.saturating_add(other.commits);
        self.linked = self.linked.saturating_add(other.linked);
    }
}

impl Stats {
    /// Counts a commit. After an error the numbers are not those of the commits that were given.
    pub fn add(&mut self, commit: &Commit<'_>) -> Result<(), TooManyNames> {
        let is_linked = !commit.sessions.is_empty();
        let one = Count {
            commits: 1,
            linked: u64::from(is_linked),
        };
        self.all.add(one);
        if commit.names_one && !is_linked {
            self.named_only = self.named_only.saturating_add(1);
        }
        self.sessions(&commit.sessions);
        if let Some(author) = commit.author {
            match self.authors.get_mut(author) {
                Some(count) => count.add(one),
                None => {
                    self.take(author.len())?;
                    self.authors.insert(author.to_string(), one);
                }
            }
        }
        let mut numbers = Vec::new();
        for name in &commit.paths {
            numbers.push(self.path(name, one)?);
        }
        numbers.sort_unstable();
        if numbers.is_empty() {
            return Ok(());
        }
        match self.touched.get_mut(&numbers) {
            Some(count) => count.add(one),
            None => {
                self.take(numbers.len().saturating_mul(size_of::<u32>()))?;
                self.touched.insert(numbers, one);
            }
        }
        Ok(())
    }

    fn sessions(&mut self, sessions: &[&SessionKey]) {
        let kinds: BTreeSet<&str> = sessions.iter().map(|key| key.provider()).collect();
        for kind in kinds {
            let (commits, _) = self.providers.entry(kind.to_string()).or_default();
            *commits = commits.saturating_add(1);
        }
        for key in sessions {
            if let Some((_, sessions)) = self.providers.get_mut(key.provider()) {
                sessions.insert(key.id().clone());
            }
        }
    }

    /// Counts a commit for a path, and gives the number of the path.
    fn path(&mut self, name: &[u8], one: Count) -> Result<u32, TooManyNames> {
        if let Some(path) = self.paths.get_mut(name) {
            path.count.add(one);
            return Ok(path.number);
        }
        self.take(name.len())?;
        let number = u32::try_from(self.paths.len()).map_err(|_| TooManyNames)?;
        let path = Path { number, count: one };
        self.paths.insert(name.to_vec(), path);
        Ok(number)
    }

    /// Makes room for a name of this length.
    fn take(&mut self, bytes: usize) -> Result<(), TooManyNames> {
        // A name of one byte takes more than that byte.
        self.bytes = self.bytes.saturating_add(bytes).saturating_add(ENTRY);
        if self.bytes > MOST_BYTES {
            return Err(TooManyNames);
        }
        Ok(())
    }

    /// All commits.
    pub fn all(&self) -> Count {
        self.all
    }

    /// The commits without a link that counts whose message names a session.
    pub fn named_only(&self) -> u64 {
        self.named_only
    }

    /// The agents, those with the most commits first. A commit counts here only if it is linked, so that is the order of
    /// FORMATS section 8 too.
    pub fn providers(&self) -> Vec<Provider<'_>> {
        let rows = self
            .providers
            .iter()
            .map(|(kind, (commits, sessions))| Provider {
                kind,
                commits: *commits,
                sessions: u64::try_from(sessions.len()).unwrap_or(u64::MAX),
            });
        let mut rows: Vec<Provider<'_>> = rows.collect();
        // Sorting keeps the order of those that are equal, and that is the one of their names.
        rows.sort_by_key(|row| Reverse(row.commits));
        rows
    }

    /// The addresses of the authors, those with the most linked commits first.
    pub fn authors(&self) -> Vec<(&str, Count)> {
        let rows = self.authors.iter();
        let mut rows: Vec<(&str, Count)> = rows.map(|(name, count)| (&**name, *count)).collect();
        rows.sort_by_key(|(_, count)| order(*count));
        rows
    }

    /// The paths, those with the most linked commits first.
    pub fn paths(&self) -> Paths<'_> {
        let mut rows: Vec<(&Vec<u8>, &Path)> = self.paths.iter().collect();
        rows.sort_by_key(|(_, path)| order(path.count));
        let (first, others) = rows.split_at_checked(MOST_PATHS).unwrap_or((&rows, &[]));
        let numbers: BTreeSet<u32> = others.iter().map(|(_, path)| path.number).collect();
        let mut touched = Count::default();
        for (paths, count) in &self.touched {
            if paths.iter().any(|number| numbers.contains(number)) {
                touched.add(*count);
            }
        }
        Paths {
            first: first
                .iter()
                .map(|(name, path)| (&***name, path.count))
                .collect(),
            others: (u64::try_from(others.len()).unwrap_or(u64::MAX), touched),
        }
    }
}

/// The rule of FORMATS section 8 (`stats`): by linked commits, then by commits, both falling. Names are in their order already.
fn order(count: Count) -> (Reverse<u64>, Reverse<u64>) {
    (Reverse(count.linked), Reverse(count.commits))
}
