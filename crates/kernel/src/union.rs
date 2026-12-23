//! The union of two sorted maps, which is how ledgers merge: nothing is lost and nothing is chosen.

use std::fmt;

/// Why two maps have no union.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnionError<K> {
    /// An input is not strictly increasing by key. `second` says which input.
    Unsorted { second: bool },
    /// Both inputs have this key with different values. The smallest such key.
    Conflict(K),
}

impl<K: fmt::Debug> fmt::Display for UnionError<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnionError::Unsorted { second } => {
                let which = if *second { "second" } else { "first" };
                write!(
                    f,
                    "the {which} map is not sorted by key, so nothing was merged; this is a bug in gitregister, please report it"
                )
            }
            // `Debug` escapes control characters, which a key from elsewhere can have.
            UnionError::Conflict(key) => write!(
                f,
                "the two maps have different values for the key {key:?}, so nothing was merged; one of them is damaged or was not written by gitregister"
            ),
        }
    }
}

impl<K: fmt::Debug> std::error::Error for UnionError<K> {}

/// The entries of both inputs, sorted by key.
pub fn union<K: Ord + Clone, V: Eq + Clone>(
    a: &[(K, V)],
    b: &[(K, V)],
) -> Result<Vec<(K, V)>, UnionError<K>> {
    if !is_increasing(a) {
        return Err(UnionError::Unsorted { second: false });
    }
    if !is_increasing(b) {
        return Err(UnionError::Unsorted { second: true });
    }
    let mut all = Vec::new();
    let (mut a, mut b) = (a, b);
    // Each turn takes an entry from one input or from both, so the loop ends.
    while let ([first, rest_a @ ..], [second, rest_b @ ..]) = (a, b) {
        if first.0 < second.0 {
            all.push(first.clone());
            a = rest_a;
        } else if second.0 < first.0 {
            all.push(second.clone());
            b = rest_b;
        } else if first.1 == second.1 {
            all.push(first.clone());
            a = rest_a;
            b = rest_b;
        } else {
            return Err(UnionError::Conflict(first.0.clone()));
        }
    }
    // At most one of the two has entries left.
    all.extend_from_slice(a);
    all.extend_from_slice(b);
    Ok(all)
}

/// True when each key is greater than the one before it.
fn is_increasing<K: Ord, V>(entries: &[(K, V)]) -> bool {
    let mut rest = entries;
    while let [first, tail @ ..] = rest {
        if tail.first().is_some_and(|next| next.0 <= first.0) {
            return false;
        }
        rest = tail;
    }
    true
}
