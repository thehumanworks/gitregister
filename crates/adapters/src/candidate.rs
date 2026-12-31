//! Where a file may lie, for a caller that can look.

/// A place where the transcript of a session may lie: below `directory`, one name for each step down, of which the last
/// is the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub directory: String,
    pub names: Vec<Name>,
}

/// A name in a directory, as far as it is known.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Name {
    Exact(String),
    /// Any name with this beginning and this end, which do not overlap in it.
    Pattern {
        prefix: String,
        suffix: String,
    },
    /// Any name with this beginning, this end, and this somewhere between the two.
    Around {
        prefix: String,
        middle: String,
        suffix: String,
    },
    /// Any name of so many ASCII digits and nothing else.
    Digits(usize),
}

impl Name {
    /// True when a name found in the directory is this one.
    pub fn matches(&self, name: &str) -> bool {
        match self {
            Name::Exact(exact) => name == exact,
            Name::Pattern { prefix, suffix } => name
                .strip_prefix(prefix.as_str())
                .is_some_and(|rest| rest.ends_with(suffix.as_str())),
            Name::Around {
                prefix,
                middle,
                suffix,
            } => name
                .strip_prefix(prefix.as_str())
                .and_then(|rest| rest.strip_suffix(suffix.as_str()))
                .is_some_and(|rest| rest.contains(middle.as_str())),
            Name::Digits(count) => {
                name.len() == *count && name.bytes().all(|byte| byte.is_ascii_digit())
            }
        }
    }
}
