//! What the link decision looks at in the output of a call.

use std::collections::BTreeSet;
use std::fmt;

/// The words of an output that can be the start of a commit ID, in small letters, sorted and each once: the longest runs
/// of ASCII hexadecimal digits that have 7 to 64 of them. Of the rest of the output only [`HexWords::names_commits`] is
/// kept.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct HexWords {
    /// One text for all of them, each with a space after it, so that it is about as long as the output at most.
    words: String,
    count: usize,
    is_cut: bool,
    names_commits: bool,
}

impl HexWords {
    /// The most different words of one output. Those that come after them in the output are left out.
    pub const MAX: usize = 4096;
    /// How many digits of a commit ID an output has to have. It is what Git prints at least by default.
    const SHORTEST: usize = 7;
    /// The digits of a whole commit ID in a repository with SHA-256.
    const LONGEST: usize = 64;

    /// The words of an output.
    pub fn of(output: &str) -> HexWords {
        let mut found = BTreeSet::new();
        let mut is_cut = false;
        let words = output.split(|c: char| !c.is_ascii_hexdigit());
        for word in words.filter(|word| (Self::SHORTEST..=Self::LONGEST).contains(&word.len())) {
            let word = word.to_ascii_lowercase();
            if found.contains(&word) {
                continue;
            }
            if found.len() >= Self::MAX {
                is_cut = true;
                break;
            }
            found.insert(word);
        }
        let mut made = output.lines().filter_map(new_commit).peekable();
        let names_commits =
            made.peek().is_some() && made.all(|id| found.contains(&id.to_ascii_lowercase()));
        HexWords {
            count: found.len(),
            words: found
                .into_iter()
                .flat_map(|word| [word, " ".to_string()])
                .collect(),
            is_cut,
            names_commits,
        }
    }

    /// The words that an earlier [`HexWords::iter`] gave, or none when these are not the words of any output: each has 7
    /// to 64 digits in small letters, they are sorted without repeats, and there are at most [`HexWords::MAX`].
    pub fn from_words<'a>(words: impl IntoIterator<Item = &'a str>) -> Option<HexWords> {
        let is_word = |word: &str| {
            (Self::SHORTEST..=Self::LONGEST).contains(&word.len())
                && word
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        };
        let mut found = HexWords::default();
        let mut last = "";
        for word in words {
            if !is_word(word) || word <= last || found.count >= Self::MAX {
                return None;
            }
            found.words.push_str(word);
            found.words.push(' ');
            found.count = found.count.saturating_add(1);
            last = word;
        }
        Some(found)
    }

    /// How many words there are.
    pub fn count(&self) -> usize {
        self.count
    }

    /// The words.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.words.split_ascii_whitespace()
    }

    /// These words as those of an output that says which commits its call made: see [`HexWords::names_commits`]. None when
    /// there is no word, because then no ID is among them.
    pub fn naming_commits(self) -> Option<HexWords> {
        (self.count > 0).then_some(HexWords {
            names_commits: true,
            ..self
        })
    }

    /// Whether the output has a line that Git prints for a new commit, and the ID of every such line is among the words.
    pub fn names_commits(&self) -> bool {
        self.names_commits
    }

    /// Whether the output has other words than these.
    pub fn is_cut(&self) -> bool {
        self.is_cut
    }
}

/// The ID in the line that Git prints for a new commit: `[`, the branch or `detached HEAD`, one pair of round brackets with
/// words when there is something to say, a space, the ID, `]`. Then comes the subject, which can have any text.
fn new_commit(line: &str) -> Option<&str> {
    let line = line.strip_prefix('[')?;
    let rest = match line.strip_prefix("detached HEAD ") {
        Some(rest) => rest,
        // The name of a branch has no space, but it can have a square or a round bracket.
        None => line.split_once(' ').filter(|(at, _)| !at.is_empty())?.1,
    };
    let rest = match rest.strip_prefix('(') {
        Some(rest) => rest.split_once(") ")?.1,
        None => rest,
    };
    let digits = rest.bytes().take_while(u8::is_ascii_hexdigit).count();
    let (id, rest) = rest.split_at_checked(digits)?;
    let is_id = (HexWords::SHORTEST..=HexWords::LONGEST).contains(&digits);
    (is_id && rest.starts_with(']')).then_some(id)
}

/// The number of words, which are text of a transcript.
impl fmt::Debug for HexWords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("HexWords").field(&self.count).finish()
    }
}
