//! The start of the JSON of a string, whose end was cut.

/// The text that it stands for, without the quote at its start. Each escape is read as in a string of JSON.
///
/// An escape that the cut broke is left away, and so is half of a surrogate pair without the other half, wherever it
/// stands, because it is no character. A backslash before something that JSON knows no escape for stays as it stands.
pub(super) fn unescaped(text: &str) -> String {
    let mut read = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, escape)) = rest.split_once('\\') {
        read.push_str(before);
        let mut chars = escape.chars();
        let name = chars.next();
        rest = chars.as_str();
        match name {
            Some(name @ ('"' | '\\' | '/')) => read.push(name),
            Some('b') => read.push('\u{8}'),
            Some('f') => read.push('\u{c}'),
            Some('n') => read.push('\n'),
            Some('r') => read.push('\r'),
            Some('t') => read.push('\t'),
            Some('u') => {
                let (character, after) = unicode(rest);
                read.extend(character);
                rest = after;
            }
            Some(other) => read.extend(['\\', other]),
            None => {}
        }
    }
    read.push_str(rest);
    read
}

/// The character of the escape whose `\u` was read, if it is a whole one, and what comes after it.
fn unicode(text: &str) -> (Option<char>, &str) {
    let Some((first, after)) = unit(text) else {
        // As many digits as there are belong to it.
        let digits = |c: char| c.is_ascii_hexdigit();
        return (None, text.trim_start_matches(digits));
    };
    if let Some(character) = char::from_u32(u32::from(first)) {
        return (Some(character), after);
    }
    let second = after.strip_prefix("\\u").and_then(unit);
    let pair = second.and_then(|(second, after)| {
        let character = char::decode_utf16([first, second]).next()?.ok()?;
        Some((character, after))
    });
    // What stands after half of a pair is read by itself.
    pair.map_or((None, after), |(character, after)| (Some(character), after))
}

/// The four digits at the start, and what comes after them.
fn unit(text: &str) -> Option<(u16, &str)> {
    let (digits, after) = text.split_at_checked(4)?;
    // `from_str_radix` alone would take a plus sign.
    let is_whole = digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    let unit = u16::from_str_radix(digits, 16).ok();
    Some((unit.filter(|_| is_whole)?, after))
}
