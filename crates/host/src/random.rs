//! The random source of the system.

use std::fs::File;
use std::io::Read;

use crate::HostError;

/// Linux and macOS both have it, and it never waits for more to come once the system has started.
const SOURCE: &str = "/dev/urandom";

/// Bytes that nobody can guess, for a key.
pub fn random_bytes() -> Result<[u8; 16], HostError> {
    from(SOURCE)
}

fn from(path: &str) -> Result<[u8; 16], HostError> {
    let mut bytes = [0; 16];
    let mut source = File::open(path).map_err(HostError::io("open", path))?;
    let read = source.read_exact(&mut bytes);
    read.map_err(HostError::io("read", path))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-SERVE-003: the bytes are others each time, and there are none when the source gives too few.
    #[test]
    fn nobody_can_guess_them() {
        let [one, other] = [random_bytes().unwrap(), random_bytes().unwrap()];
        assert!(one != other && one != [0; 16]);
        assert!(from("/no/such/source").unwrap_err().is_not_found());
        assert!(from("/dev/null").is_err());
    }
}
