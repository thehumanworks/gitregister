//! Unpacking a file that `zstd` has compressed (ARCHITECTURE section 5.10, DECISIONS D36). This is the only place that starts
//! `zstd`.
//!
//! The program gets the bytes on its standard input, so the path of the file is not looked at a second time, and its name is no
//! argument of a program. What it writes to standard error is not read.

use std::time::Duration;

use crate::forge::Bounds;
use crate::{Host, HostError};

/// How long a file may take. A transcript of the largest size takes a second or two.
const TIME: Duration = Duration::from_secs(120);

/// What became of a packed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unpacked {
    /// What was in it, whole.
    Bytes(Vec<u8>),
    /// There is no `zstd` on `PATH`.
    NoProgram,
    /// There is more in it than the limit.
    TooLarge,
    /// The file is damaged or cut short, or the program did not come to its end.
    Failed,
}

/// Unpacks a file of which `packed` are the bytes. At most `limit` bytes come out. The program has ended when this returns.
pub fn unpack(host: &mut impl Host, packed: &[u8], limit: u64) -> Unpacked {
    let bounds = Bounds {
        bytes: limit,
        time: TIME,
    };
    match host.run_within("zstd", &["-dc"], packed, bounds) {
        // What it wrote before it found the damage is a part of the file, and nobody may take it for the whole.
        Ok(output) if output.status == 0 => Unpacked::Bytes(output.stdout),
        Err(HostError::ProgramNotFound { .. }) => Unpacked::NoProgram,
        Err(HostError::OutputTooLarge { .. }) => Unpacked::TooLarge,
        Ok(_) | Err(_) => Unpacked::Failed,
    }
}
