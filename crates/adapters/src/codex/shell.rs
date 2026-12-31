//! A command as a shell would be given it.

pub(super) use crate::file_url::path;

/// The command with these words, separated by spaces.
pub(super) fn command(words: &[String]) -> String {
    let words: Vec<String> = words.iter().map(|word| quoted(word)).collect();
    words.join(" ")
}

/// A word in single quotes, unless a shell takes each of its characters for itself.
fn quoted(word: &str) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "_-./:,+=@%".contains(c);
    if !word.is_empty() && word.chars().all(is_plain) {
        word.to_string()
    } else {
        // A single quote cannot stand between single quotes: they end before it and begin again after it.
        ["'", &word.replace('\'', r"'\''"), "'"].concat()
    }
}
