//! The six settings of the private bare repository, for a Git which we did not
//! start (D72, D76, D102). GitRegister supplies its own packing options.

use super::leftovers::Others;
use super::{Store, StoreError};
use crate::{Host, Locked};

const SETTINGS: [(&str, &str, &str); 6] = [
    ("gc", "pruneExpire", "never"),
    ("gc", "packRefs", "false"),
    ("gc", "bigPackThreshold", "0"),
    ("gc", "auto", "0"),
    ("repack", "packKeptObjects", "true"),
    ("maintenance", "strategy", "gc"),
];

impl<H: Host> Store<'_, H> {
    /// Upgrade a store created before the keys were installed. The caller has the store
    /// lock. The file is replaced whole, never via a config.lock left by a killed Git.
    pub fn protect(&mut self, lock: Locked) -> Result<(), StoreError> {
        Others::with(lock)?;
        let path = format!("{}/config", self.directory);
        let old = self.host.read_file(&path, 1024 * 1024)?;
        if let Some(new) = protected(&old) {
            self.host.write_file_atomic(&path, &new)?;
        }
        Ok(())
    }
}

/// The last value of each key counts. Preserve every byte of every other line,
/// including non-UTF8 comments. Append overrides only for missing or changed values.
/// This recognises the plain sections Git writes. A subsection is a different section.
pub(crate) fn protected(old: &[u8]) -> Option<Vec<u8>> {
    let mut section = b"".as_slice();
    let mut correct = [false; SETTINGS.len()];
    for line in old.split(|b| *b == b'\n') {
        let body = line
            .split(|b| matches!(b, b'#' | b';'))
            .next()
            .unwrap_or_default()
            .trim_ascii();
        if let Some(after) = body.strip_prefix(b"[") {
            section = after.strip_suffix(b"]").unwrap_or_default().trim_ascii();
            continue;
        }
        let mut assignment = body.splitn(2, |b| *b == b'=');
        let key = assignment.next().unwrap_or_default().trim_ascii();
        let value = assignment.next().unwrap_or_default().trim_ascii();
        let value = value
            .strip_prefix(b"\"")
            .and_then(|v| v.strip_suffix(b"\""))
            .unwrap_or(value);
        for (i, (group, setting, desired)) in SETTINGS.iter().enumerate() {
            if section.eq_ignore_ascii_case(group.as_bytes())
                && key.eq_ignore_ascii_case(setting.as_bytes())
            {
                correct[i] = value.eq_ignore_ascii_case(desired.as_bytes());
            }
        }
    }
    if correct.iter().all(|ok| *ok) {
        return None;
    }
    let mut new = old.to_vec();
    if !old.ends_with(b"\n") {
        new.push(b'\n');
    }
    let mut last = "";
    for ((group, key, value), ok) in SETTINGS.into_iter().zip(correct) {
        if !ok {
            if group != last {
                new.extend_from_slice(format!("[{group}]\n").as_bytes());
                last = group;
            }
            new.extend_from_slice(format!("\t{key} = {value}\n").as_bytes());
        }
    }
    Some(new)
}
