//! What commits are made from and what they change, for `stats` and `export` (ARCHITECTURE sections 5.7 and 7.1). Git is asked
//! about many commits at once, and about fewer when it fails for them together or says too much.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::CommitId;
use register_host::{Host, HostError, Repo};

use super::{Code, NO_FETCH, Subject, not_understood};
use crate::advice;
use crate::place::there;

/// Who made a commit, when, and from what.
const FACTS: [&str; 8] = [
    "rev-list",
    "--no-walk=unsorted",
    "--ignore-missing",
    NO_FETCH,
    "--no-commit-header",
    "--encoding=UTF-8",
    "--format=%H%x00%P%x00%ct%x00%ae%x00",
    "--stdin",
];

/// The files and directories of the top directory that each commit on standard input changes. The host allows this form alone.
const TOP_PATHS: [&str; 9] = [
    "-c",
    "core.fsmonitor=false",
    "diff-tree",
    "--stdin",
    "--root",
    "-z",
    "--name-status",
    "--no-renames",
    "--ignore-submodules=none",
];

/// The lines that each commit on standard input adds to the one behind it. The host allows this form alone, on the store, which
/// finds the objects of the user's repository for it: there no attribute and no setting says what is binary.
const ADDED_LINES: [&str; 23] = [
    "-c",
    "core.attributesFile=/dev/null",
    "-c",
    "attr.tree=",
    "diff-tree",
    "--stdin",
    "--root",
    "-r",
    "-p",
    "--unified=0",
    "--inter-hunk-context=0",
    "--find-renames=50%",
    "-l1000",
    "--diff-algorithm=myers",
    "--indent-heuristic",
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--no-relative",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--submodule=short",
    "--ignore-submodules=none",
];

/// How often in a row Git can fail before it is not asked any more. Each time it is started again, and it can refuse every
/// commit, for a setting or in a clone that lacks the directories. One commit that it refuses costs a few, because it is first
/// asked about with others.
pub const MOST_FAILURES: usize = 200;

/// The most bytes of an answer that are read. What is kept of them takes more memory than they do.
const MOST_PRINTED: usize = 64 * 1024 * 1024;

/// What a commit says beside its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub parents: Vec<CommitId>,
    /// The time of the committer in seconds since 1970. Zero when the commit has none that is one.
    pub committed: u64,
    /// The address of the author as the commit has it, as far as it is kept.
    pub author: Subject,
    /// Whether the history of a shallow clone ends here: the commit was made from others that are not here.
    pub is_end: bool,
}

/// What Git says of the commits that it was asked about.
pub enum Given {
    Printed(Vec<u8>),
    /// It gives no answer about this one commit, or one that is too large.
    Nothing,
    /// It failed too often in a row, so it was not asked about these.
    NotAsked,
}

/// A command that is given commits on standard input, one a line, and how it went so far.
pub struct Question {
    repo: Repo,
    command: &'static [&'static str],
    /// How many commits an answer has room for, as far as is known.
    room: usize,
    /// How often it failed since it last gave an answer, and how often it can.
    failures: usize,
    most_failures: usize,
}

impl Question {
    fn new(repo: Repo, command: &'static [&'static str]) -> Question {
        Question {
            repo,
            command,
            room: usize::MAX,
            failures: 0,
            most_failures: MOST_FAILURES,
        }
    }

    /// What commits change in the top directory. It is given their IDs.
    pub fn top_paths() -> Question {
        Question::new(Repo::Code, &TOP_PATHS)
    }

    /// What commits add to files. It is given their IDs, each with that of the commit to compare it with if there is one.
    pub fn added_lines() -> Question {
        Question::new(Repo::Store, &ADDED_LINES)
    }

    /// Notes that an answer about so many commits was too much, or none.
    pub fn ask_for_less(&mut self, count: usize) {
        self.room = (count / 2).max(1);
    }
}

impl<H: Host> Code<'_, H> {
    /// Asks about the first of these commits, and gives the answer with the number of them that it is about.
    pub fn some_of(
        &mut self,
        question: &mut Question,
        lines: &[String],
    ) -> Result<(usize, Given), String> {
        while !lines.is_empty() && question.failures < question.most_failures {
            let count = question.room.clamp(1, lines.len());
            let asked = lines.iter().take(count).flat_map(|line| [line, "\n"]);
            let asked: String = asked.collect();
            let output = self
                .machine
                .git(question.repo, question.command, asked.as_bytes());
            match output {
                Ok(output) if output.status == 0 && output.stdout.len() <= MOST_PRINTED => {
                    question.room = count.saturating_mul(2);
                    question.failures = 0;
                    return Ok((count, Given::Printed(output.stdout)));
                }
                Ok(output) => question.failures += usize::from(output.status != 0),
                Err(HostError::OutputTooLarge { .. }) => {}
                Err(error) => return Err(advice::of_host(&error, self.program)),
            }
            question.ask_for_less(count);
            if count == 1 {
                return Ok((1, Given::Nothing));
            }
        }
        Ok((lines.len(), Given::NotAsked))
    }

    /// The commits at which this clone says that its history ends, or none when it is not shallow.
    pub fn listed_ends(&mut self) -> Result<Option<BTreeSet<CommitId>>, String> {
        if !self.is_shallow()? {
            return Ok(None);
        }
        let path = format!("{}/shallow", self.layout.common_dir);
        let listed = there(self.machine.read_file(&path, MOST_PRINTED as u64));
        let listed = listed.map_err(|error| advice::of_host(&error, self.program))?;
        let listed = String::from_utf8_lossy(&listed.unwrap_or_default()).into_owned();
        Ok(Some(listed.lines().filter_map(CommitId::new).collect()))
    }

    /// Whether the object of a commit names one that it was made from. The other commands do not say so where a shallow clone
    /// ends, and its list also has a commit that was made from none when that one is as deep as the clone.
    fn was_made_from_another(&mut self, id: &CommitId) -> Result<bool, String> {
        let (status, printed) = self.ask(&["cat-file", "commit", id.as_str()], b"")?;
        let lines = printed.split(|byte| *byte == b'\n');
        let mut headers = lines.take_while(|line| !line.is_empty());
        Ok(status != 0 || headers.any(|line| line.starts_with(b"parent ")))
    }

    /// What each of these commits says, but for those of which nothing can be read. It is given what [`Code::listed_ends`]
    /// says.
    pub fn facts(
        &mut self,
        ids: &[CommitId],
        ends: &BTreeSet<CommitId>,
    ) -> Result<BTreeMap<CommitId, Facts>, String> {
        let lines: Vec<String> = ids.iter().map(|id| id.as_str().to_string()).collect();
        let mut question = Question::new(Repo::Code, &FACTS);
        // These were read before, so Git fails for a few at most.
        question.most_failures = usize::MAX;
        let mut found = BTreeMap::new();
        let mut left = &lines[..];
        while !left.is_empty() {
            let (count, printed) = self.some_of(&mut question, left)?;
            left = &left[count..];
            if let Given::Printed(printed) = printed {
                found.extend(facts(&printed).ok_or_else(|| not_understood("rev-list"))?);
            }
        }
        for (id, facts) in &mut found {
            if facts.parents.is_empty() && ends.contains(id) {
                facts.is_end = self.was_made_from_another(id)?;
            }
        }
        Ok(found)
    }
}

/// Reads what `rev-list` prints in the format above.
fn facts(printed: &[u8]) -> Option<BTreeMap<CommitId, Facts>> {
    let text = |field| std::str::from_utf8(field).ok();
    let mut found = BTreeMap::new();
    let mut rest = printed;
    while !rest.is_empty() {
        let mut fields = rest.splitn(5, |byte| *byte == 0);
        let id = CommitId::new(text(fields.next()?)?)?;
        let parents = text(fields.next()?)?.split_terminator(' ');
        let parents: Option<Vec<CommitId>> = parents.map(CommitId::new).collect();
        let committed = text(fields.next()?).and_then(|time| time.parse().ok());
        let facts = Facts {
            parents: parents?,
            committed: committed.unwrap_or_default(),
            author: Subject::new(fields.next()?),
            is_end: false,
        };
        found.insert(id, facts);
        rest = fields.next()?.strip_prefix(b"\n")?;
    }
    Some(found)
}

/// Reads what [`Question::top_paths`] is answered: the ID of each commit that changes something, and then a letter and a name for
/// each change, all with a NUL behind them. A letter is no ID, so a file with the name of a commit is none.
pub fn top_paths(printed: &[u8]) -> Result<BTreeMap<CommitId, BTreeSet<&[u8]>>, String> {
    read_top_paths(printed).ok_or_else(|| not_understood("diff-tree"))
}

fn read_top_paths(printed: &[u8]) -> Option<BTreeMap<CommitId, BTreeSet<&[u8]>>> {
    let mut found = BTreeMap::new();
    let mut last: Option<&mut BTreeSet<&[u8]>> = None;
    if printed.is_empty() {
        return Some(found);
    }
    let mut fields = printed.strip_suffix(b"\0")?.split(|byte| *byte == 0);
    while let Some(field) = fields.next() {
        match field {
            [_letter] => {
                last.as_mut()?.insert(fields.next()?);
            }
            id => {
                let id = CommitId::new(std::str::from_utf8(id).ok()?)?;
                last = Some(found.entry(id).or_default());
            }
        }
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn id(text: &str) -> CommitId {
        CommitId::new(text).unwrap()
    }

    // REQ-QUERY-007, REQ-QUERY-008, REQ-NFR-008
    #[test]
    fn what_git_prints_of_a_commit() {
        let long = "x".repeat(5_000);
        let printed = [
            format!("{A}\0{A} {A}\x001766430000\0a@example.com\0\n").as_bytes(),
            // Nothing keeps a commit from having any bytes there.
            &[
                format!("{B}\0\0-5\0").as_bytes(),
                b"\xff ",
                long.as_bytes(),
                b"\0\n",
            ]
            .concat(),
        ]
        .concat();
        let found = facts(&printed).unwrap();
        let one = &found[&id(A)];
        assert_eq!(one.parents, [id(A), id(A)]);
        assert_eq!(
            (one.committed, one.author.as_ref()),
            (1_766_430_000, "a@example.com")
        );
        let other = &found[&id(B)];
        assert_eq!((other.parents.len(), other.committed), (0, 0));
        assert!(other.author.as_ref().starts_with("\u{fffd} x") && other.author.is_cut());
        assert_eq!(facts(b""), Some(BTreeMap::new()));
        for wrong in [
            &printed[..printed.len() - 1],
            b"\0\0\0\0\n",
            format!("{A}\0nothing\x001\0a\0\n").as_bytes(),
            format!("{A}\0\x001\0a\0{B}\0").as_bytes(),
        ] {
            assert_eq!(facts(wrong), None);
        }
    }

    // REQ-QUERY-008: a file can have the name of a commit, or that of a letter, and can become a directory.
    #[test]
    fn what_git_prints_of_the_top_directory() {
        let printed = format!("{A}\0A\0{B}\0M\0D\0D\0x\0A\0x\0{B}\0T\0a\nb\0");
        let expected = BTreeMap::from([
            (id(A), BTreeSet::from([B.as_bytes(), &b"D"[..], b"x"])),
            (id(B), BTreeSet::from([&b"a\nb"[..]])),
        ]);
        assert_eq!(top_paths(printed.as_bytes()), Ok(expected));
        assert_eq!(top_paths(b""), Ok(BTreeMap::new()));
        for wrong in [
            &printed.as_bytes()[..printed.len() - 1],
            b"A\0x\0",
            format!("{A}\0A\0").as_bytes(),
            format!("{A}\0name\0").as_bytes(),
        ] {
            assert!(top_paths(wrong).is_err());
        }
    }
}
