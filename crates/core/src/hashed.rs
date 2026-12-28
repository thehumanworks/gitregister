//! A transcript with its SHA-256. A capture asks for it and for those of its beginnings at several places, and hashing is a
//! good part of what a large transcript costs, so it is done once.

use std::fmt;

use register_kernel::hex;
use register_kernel::redact::Redacted;
use register_kernel::sha256::Sha256;

/// After how many bytes the state of the hash is kept each time.
const STEP: usize = 64 * 1024;

/// A redacted text and its digest, which nobody but this module can put together.
#[derive(Clone)]
pub struct Hashed {
    text: Redacted,
    sha256: String,
    /// The state of the hash after 0, `STEP`, two times `STEP` bytes and so on, as far as the text goes.
    states: Vec<Sha256>,
}

impl Hashed {
    /// Hashes the text.
    pub fn new(text: Redacted) -> Hashed {
        let mut hash = Sha256::new();
        let mut states = vec![hash.clone()];
        let (steps, rest) = text.as_bytes().as_chunks::<STEP>();
        for step in steps {
            hash.update(step);
            states.push(hash.clone());
        }
        hash.update(rest);
        Hashed {
            sha256: hex::encode(&hash.finish()),
            text,
            states,
        }
    }

    /// The text.
    pub fn text(&self) -> &Redacted {
        &self.text
    }

    /// The bytes of the text.
    pub fn as_bytes(&self) -> &[u8] {
        self.text.as_bytes()
    }

    /// The SHA-256 of the text as lowercase hex.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    /// The SHA-256 of the first `length` bytes. None when the text is shorter. It hashes fewer than 64 KiB.
    pub fn sha256_of_first(&self, length: u64) -> Option<String> {
        let beginning = self.as_bytes().get(..usize::try_from(length).ok()?)?;
        let (steps, rest) = beginning.as_chunks::<STEP>();
        let mut hash = self.states.get(steps.len())?.clone();
        hash.update(rest);
        Some(hex::encode(&hash.finish()))
    }
}

/// Two that have the same text are equal, because everything else follows from it.
impl PartialEq for Hashed {
    fn eq(&self, other: &Hashed) -> bool {
        self.text == other.text
    }
}

impl Eq for Hashed {}

/// Shows what `Redacted` shows, which is no text.
impl fmt::Debug for Hashed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Hashed").field(&self.text).finish()
    }
}

#[cfg(test)]
mod tests {
    use register_kernel::redact::replace;
    use register_kernel::sha256::hex_digest;

    use super::*;

    // ARCHITECTURE section 5.3, step 6: the digests of a transcript and of its beginnings
    // are those of the bytes, on both sides of every place where a state is kept.
    #[test]
    fn a_beginning_has_the_digest_of_its_bytes() {
        for len in [0, 1, 63, STEP - 1, STEP, STEP + 1, 3 * STEP, 3 * STEP + 70] {
            let text: String = (0..len)
                .map(|n| char::from(b'a' + (n % 23) as u8))
                .collect();
            let hashed = Hashed::new(replace(&text, &[]).unwrap());
            assert_eq!(hashed.sha256(), hex_digest(text.as_bytes()));
            let near = (0..=3).flat_map(|n| [n * STEP, n * STEP + 1, (n * STEP).max(1) - 1]);
            for end in near.chain([len]) {
                let expected = text.get(..end).map(|part| hex_digest(part.as_bytes()));
                assert_eq!(
                    hashed.sha256_of_first(end as u64),
                    expected,
                    "{end} of {len}"
                );
            }
            assert_eq!(hashed.sha256_of_first(u64::MAX), None);
        }
    }
}
