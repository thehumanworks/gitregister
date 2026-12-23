//! The digests of several beginnings of one text, in one pass over it.

use std::collections::{BTreeMap, BTreeSet};

use register_kernel::hex;
use register_kernel::sha256::Sha256;

/// The SHA-256 of the first `length` bytes for each of `lengths`, by length. One that is longer than the text has none.
pub(super) fn digests(text: &[u8], lengths: &BTreeSet<u64>) -> BTreeMap<u64, String> {
    let mut found = BTreeMap::new();
    let mut hash = Sha256::new();
    let mut done = 0;
    for length in lengths {
        let Some(part) = usize::try_from(*length)
            .ok()
            .and_then(|end| Some((text.get(done..end)?, end)))
        else {
            break;
        };
        hash.update(part.0);
        done = part.1;
        found.insert(*length, hex::encode(&hash.clone().finish()));
    }
    found
}
