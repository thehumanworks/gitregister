//! A command as a shell would be given it, and the path of a directory.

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

/// The path that `stated` names when it is a `file:` URL of this machine, else `stated` itself.
pub(super) fn path(stated: String) -> String {
    path_of_url(&stated).unwrap_or(stated)
}

fn path_of_url(url: &str) -> Option<String> {
    let path = url.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    let mut rest = path.strip_prefix('/')?.as_bytes();
    let mut bytes = vec![b'/'];
    while let [first, after @ ..] = rest {
        let escaped = match rest {
            [b'%', high, low, after @ ..] => byte(*high, *low).map(|byte| (byte, after)),
            _ => None,
        };
        let (byte, after) = escaped.unwrap_or((*first, after));
        bytes.push(byte);
        rest = after;
    }
    String::from_utf8(bytes).ok()
}

/// The byte that two hexadecimal digits stand for.
fn byte(high: u8, low: u8) -> Option<u8> {
    let digit = |digit: u8| char::from(digit).to_digit(16);
    let byte = digit(high)?.checked_mul(16)?.checked_add(digit(low)?)?;
    u8::try_from(byte).ok()
}
