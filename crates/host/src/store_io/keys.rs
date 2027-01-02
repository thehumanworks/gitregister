//! The settings in the store's own `config` for a Git that gitregister does not start (ARCHITECTURE section 5.1, "Packing";
//! DECISIONS D72, D96 point 10, D102). No command of ours reads them (D27): it gives its values on the command line.
//!
//! They are written without `git config`: one that is killed leaves `config.lock`, and every later one then refuses.

use std::collections::BTreeMap;
use std::io::ErrorKind;

use super::{Store, StoreError};
use crate::{Host, HostError};

const CONFIG: &str = "config";

/// The section, the name and the value of each. Those of one section are together.
const KEYS: [(&str, &str, &str); 6] = [
    ("gc", "pruneExpire", "never"),
    ("gc", "packRefs", "false"),
    ("gc", "bigPackThreshold", "0"),
    ("gc", "auto", "0"),
    ("repack", "packKeptObjects", "true"),
    ("maintenance", "strategy", "gc"),
];

/// More than any `config` of a store has: 1 MiB.
const MAX_CONFIG: u64 = 1 << 20;

/// How often the file is read again when somebody else changes it at that moment.
const TRIES: usize = 3;

impl<H: Host> Store<'_, H> {
    /// Whether the `config` of the store lacks one of the keys, for whoever asks for the lock only then.
    pub fn lacks_keys(&mut self) -> Result<bool, StoreError> {
        let config = self.host.read_file(&self.path(CONFIG), MAX_CONFIG)?;
        Ok(with_keys(&config).is_some())
    }

    /// Gives the `config` of the store the keys that it lacks, all in one replacement of the file. False, and nothing is written,
    /// when it lacks none. Its other lines stay as they are. The caller has the lock of the store, if there are locks.
    pub fn write_keys(&mut self) -> Result<bool, StoreError> {
        let path = self.path(CONFIG);
        for _ in 0..TRIES {
            let old = self.host.read_file(&path, MAX_CONFIG)?;
            let Some(new) = with_keys(&old) else {
                return Ok(false);
            };
            let mode = self.host.metadata(&path)?.mode;
            if self.host.exchange(&path, Some(&old), &new, mode)? {
                return Ok(true);
            }
        }
        let failed = HostError::io("change", &path);
        Err(failed(ErrorKind::WouldBlock.into()).into())
    }
}

/// This `config` with the keys that it lacks after its last line, or none when it lacks none. A key with another value counts as
/// one that it lacks, and so does each one before an include: Git takes the last value that it finds, also in such a file.
pub(crate) fn with_keys(config: &[u8]) -> Option<Vec<u8>> {
    let there = settings(config);
    let is_missing = |(section, name, value): &(&str, &str, &str)| {
        let key = format!("{section}.{}", name.to_ascii_lowercase());
        there.get(key.as_bytes()).map(Vec::as_slice) != Some(value.as_bytes())
    };
    let mut lines = String::new();
    let mut of = "";
    for (section, name, value) in KEYS.into_iter().filter(is_missing) {
        if of != section {
            lines.push_str(&format!("[{section}]\n"));
            of = section;
        }
        lines.push_str(&format!("\t{name} = {value}\n"));
    }
    (!lines.is_empty()).then(|| [config, end_of_line(config), lines.as_bytes()].concat())
}

/// What ends the last line, so that nothing that follows is taken for a part of it.
fn end_of_line(config: &[u8]) -> &'static [u8] {
    let line = config.strip_suffix(b"\n").unwrap_or(config);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    if line.ends_with(b"\\") {
        // The backslash can take the first one for itself.
        b"\n\n"
    } else if config.is_empty() || config.ends_with(b"\n") {
        b""
    } else {
        b"\n"
    }
}

/// The last value of each key, by section and name in small letters with a dot between, as Git reads them. At a mistake Git stops,
/// and this goes on with the next line: no Git works in such a store.
fn settings(config: &[u8]) -> BTreeMap<Vec<u8>, Vec<u8>> {
    let mut settings = BTreeMap::new();
    let mut section = Vec::new();
    let config = config.strip_prefix(b"\xef\xbb\xbf").unwrap_or(config);
    // One break of a line has two forms.
    let mut ahead = config.iter().copied().skip(1).chain([0]);
    let is_kept = |byte: &u8| ahead.next() != Some(b'\n') || *byte != b'\r';
    let config: Vec<u8> = config.iter().copied().filter(is_kept).collect();
    let mut rest = config.as_slice();
    while let Some((&first, after)) = rest.split_first() {
        match first {
            b'[' => match section_name(after) {
                Some((name, after)) => (section, rest) = (name, after),
                None => rest = next_line(after),
            },
            letter if letter.is_ascii_alphabetic() => {
                let is_part = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'-';
                let end = rest.iter().position(|byte| !is_part(byte));
                let (name, after) = rest.split_at(end.unwrap_or(rest.len()));
                let blank = after.iter().take_while(|byte| b" \t".contains(byte));
                let after = after.get(blank.count()..).unwrap_or_default();
                // A name alone is a yes, and of these keys one that needs a word has it.
                let (value, after) = match after.strip_prefix(b"=") {
                    Some(after) => value(after),
                    None => (Vec::new(), next_line(after)),
                };
                let key = [&section, b".".as_slice(), name].concat();
                let key = key.to_ascii_lowercase();
                if is_include(&key) {
                    // What the other file says counts from here on, and it is not read.
                    settings.clear();
                }
                settings.insert(key, value);
                rest = after;
            }
            blank if blank.is_ascii_whitespace() => rest = after,
            // A remark or a mistake.
            _ => rest = next_line(after),
        }
    }
    settings
}

/// Whether this key names another file that Git reads in its place, always or on a condition.
fn is_include(key: &[u8]) -> bool {
    key == b"include.path" || (key.starts_with(b"includeif.") && key.ends_with(b".path"))
}

/// The name of a section after its first bracket, and what follows the last one. That of a section below another one has a dot
/// and can be of no key that is looked for.
fn section_name(rest: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let mut is_quoted = false;
    let mut is_escaped = false;
    let end = rest.iter().position(|&byte| {
        let is_end = !is_quoted && byte == b']';
        if is_escaped {
            is_escaped = false;
        } else {
            is_quoted ^= byte == b'"';
            is_escaped = is_quoted && byte == b'\\';
        }
        is_end || byte == b'\n'
    })?;
    let (name, after) = rest.split_at(end);
    let after = after.strip_prefix(b"]")?;
    let name = match name.iter().position(|byte| b" \t".contains(byte)) {
        Some(end) => [name.get(..end)?, b".", name.get(end..)?].concat(),
        None => name.to_vec(),
    };
    Some((name, after))
}

/// A value after its `=`, and what follows its line.
fn value(rest: &[u8]) -> (Vec<u8>, &[u8]) {
    let mut value = Vec::new();
    // Blanks count between two other bytes.
    let mut blanks = Vec::new();
    let (mut is_quoted, mut is_remark) = (false, false);
    let mut bytes = rest.iter().copied().enumerate();
    while let Some((at, byte)) = bytes.next() {
        match byte {
            b'\n' => return (value, rest.get(at..).unwrap_or_default()),
            _ if is_remark => {}
            b'#' | b';' if !is_quoted => is_remark = true,
            blank if blank.is_ascii_whitespace() && !is_quoted => {
                blanks.extend((!value.is_empty()).then_some(blank));
            }
            _ => {
                // Also before a quote, and before a backslash, whatever comes after it.
                value.append(&mut blanks);
                let byte = match byte {
                    b'"' => {
                        is_quoted = !is_quoted;
                        continue;
                    }
                    b'\\' => match bytes.next().map(|(_, byte)| byte) {
                        // The value goes on in the next line.
                        None | Some(b'\n') => continue,
                        Some(b't') => b'\t',
                        Some(b'n') => b'\n',
                        Some(b'b') => 8,
                        Some(byte) => byte,
                    },
                    byte => byte,
                };
                value.push(byte);
            }
        }
    }
    (value, b"")
}

/// What follows the end of this line.
fn next_line(rest: &[u8]) -> &[u8] {
    let end = rest.iter().position(|byte| *byte == b'\n');
    end.and_then(|end| rest.get(end..)).unwrap_or_default()
}
