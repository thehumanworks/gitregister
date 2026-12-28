//! Words of a command that a person copies into a shell (DECISIONS D101).

use register_core::ids::CommitId;
use register_host::Layout;
use register_render::terminal::Safe;

/// One word for a shell that stands for exactly these bytes. Git allows `$`, `;`, a backtick and `'` in the name of a ref.
pub fn quoted(word: &[u8]) -> String {
    match std::str::from_utf8(word) {
        // In single quotes everything but a single quote stands for itself.
        Ok(text) if Safe::escape(text).as_str() == text => {
            format!("'{}'", text.replace('\'', "'\\''"))
        }
        // What is printed would be other bytes.
        _ => in_octal(word),
    }
}

/// The same for the name of a ref, or a path that ends in one. Whoever made the ref chose it, so nothing of it that is not ASCII goes
/// to a terminal.
fn quoted_name(name: &[u8]) -> String {
    match name.is_ascii() {
        true => quoted(name),
        false => in_octal(name),
    }
}

fn in_octal(word: &[u8]) -> String {
    let mut octal = String::new();
    for byte in word {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' => {
                octal.push(char::from(*byte));
            }
            _ => octal.push_str(&format!("\\{byte:03o}")),
        }
    }
    format!("\"$(printf '{octal}')\"")
}

/// The name of a ref in a sentence: as it is, or as a shell takes it.
pub fn shown(name: &[u8]) -> String {
    match std::str::from_utf8(name) {
        Ok(text) if text.is_ascii() && Safe::escape(text).as_str() == text => text.to_string(),
        _ => in_octal(name),
    }
}

/// The path of the file of a ref.
pub fn file_of_ref(layout: &Layout, name: &[u8]) -> String {
    quoted_name(&[layout.store().as_bytes(), b"/", name].concat())
}

/// `git` on the store.
pub fn git(layout: &Layout) -> String {
    format!("git --git-dir={}", quoted(layout.store().as_bytes()))
}

/// The command that deletes a ref of the store. With the ID that it holds, only while it still holds that.
pub fn delete_ref(layout: &Layout, name: &[u8], id: Option<&CommitId>) -> String {
    let id = id.map_or(String::new(), |id| format!(" {}", id.as_str()));
    format!(
        "{} update-ref --no-deref -d {}{id}",
        git(layout),
        quoted_name(name)
    )
}

/// The command that writes what a ref leads to into a file, from which Git can fetch it.
pub fn keep_ref(layout: &Layout, name: &[u8]) -> String {
    format!("{} bundle create <file> {}", git(layout), quoted_name(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-INST-006, DECISIONS D101: `sh` gives the same bytes back, whatever is in them.
    #[test]
    fn a_shell_reads_the_same_bytes() {
        let every: Vec<u8> = (1..=255).filter(|byte| *byte != b'\n').collect();
        let words: [&[u8]; 6] = [
            b"refs/heads/main",
            b"a'b; $(touch x) `id` \\",
            b"refs/x/\xff1\\377%s",
            "refs/\u{e9}\u{1f600}".as_bytes(),
            "refs/\u{202e}x".as_bytes(),
            &every,
        ];
        for (word, quoted) in words
            .map(|word| [(word, quoted(word)), (word, quoted_name(word))])
            .concat()
        {
            assert_eq!(Safe::escape(&quoted).as_str(), quoted);
            let script = format!("printf %s {quoted}");
            let ran = std::process::Command::new("sh")
                .args(["-c", &script])
                .output();
            assert_eq!(ran.unwrap().stdout, word, "{quoted}");
        }
        assert_eq!(quoted(b"a'b"), "'a'\\''b'");
        assert_eq!(quoted(b"s/a\xff"), "\"$(printf 's/a\\377')\"");
    }

    // DECISIONS D101: a name of a ref reaches a terminal in ASCII alone. A path of the user stays readable.
    #[test]
    fn a_name_that_is_not_ascii_is_never_shown_as_it_is() {
        let name = "refs/\u{e9}".as_bytes();
        let octal = "\"$(printf 'refs/\\303\\251')\"";
        assert_eq!(
            (shown(name), quoted_name(name)),
            (octal.into(), octal.into())
        );
        assert_eq!(quoted(name), "'refs/\u{e9}'");
        assert_eq!(
            shown(b"refs/a\x1b[1m"),
            "\"$(printf 'refs/a\\033\\1331m')\""
        );
        assert_eq!(shown(b"refs/it's;$x"), "refs/it's;$x");
    }
}
