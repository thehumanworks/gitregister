//! What the link decision looks at in the output of a call.

use std::collections::BTreeSet;
use std::fmt;

/// The words of an output that can be the start of a commit ID, in small letters, sorted and each once: the longest runs
/// of ASCII hexadecimal digits that have 7 to 64 of them. Nothing else of the output is kept.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct HexWords {
    /// One text for all of them, each with a space after it, so that it is about as long as the output at most.
    words: String,
    count: usize,
    is_cut: bool,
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
        HexWords {
            count: found.len(),
            words: found
                .into_iter()
                .flat_map(|word| [word, " ".to_string()])
                .collect(),
            is_cut,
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

    /// Whether the output has other words than these.
    pub fn is_cut(&self) -> bool {
        self.is_cut
    }
}

/// The number of words, which are text of a transcript.
impl fmt::Debug for HexWords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("HexWords").field(&self.count).finish()
    }
}
