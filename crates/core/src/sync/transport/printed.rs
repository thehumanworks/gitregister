//! How the name in a URL stands in the words of a program that was given it (ARCHITECTURE section 5.5). OpenSSH writes a
//! host in lower case, and only the start of a long one.

/// OpenSSH prints so many bytes of a host.
const MOST_PRINTED: usize = 100;

/// The name with its `@`, alone, and as much of it as a program can print. The case of its letters is for [`without`] and
/// [`has`].
pub(super) fn forms(name: &str) -> [String; 3] {
    let start = name.get(..MOST_PRINTED).unwrap_or(name);
    [[name, "@"].concat(), name.to_string(), start.to_string()]
}

/// The words without a part, whatever the case of its ASCII letters is.
pub(super) fn without(words: &str, part: &str) -> String {
    let mut left = String::new();
    let mut from = 0;
    // The offsets are the same in both.
    for (at, found) in lower(words).match_indices(&lower(part)) {
        left.push_str(words.get(from..at).unwrap_or_default());
        from = at.saturating_add(found.len());
    }
    left.push_str(words.get(from..).unwrap_or_default());
    left
}

/// Whether the words have a part, whatever the case of its ASCII letters is.
pub(super) fn has(words: &str, part: &str) -> bool {
    lower(words).contains(&lower(part))
}

fn lower(text: &str) -> String {
    text.to_ascii_lowercase()
}
