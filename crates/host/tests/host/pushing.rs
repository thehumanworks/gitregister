//! Whether the Git that pushed has ended.

use std::num::NonZeroU32;
use std::process::Command;

use register_host::pushing::gone;

use crate::running::Running;
use crate::support::ceiling;
use crate::wait_until;

fn is_gone(pid: u32) -> bool {
    gone(NonZeroU32::new(pid).unwrap())
}

// REQ-SYNC-002: a marker whose process cannot be there any more must not wait for it, also when its number is none that this
// system gives.
#[test]
fn a_process_that_cannot_be_there_is_gone() {
    assert!(!is_gone(std::process::id()));
    for pid in [99_999_999, u32::MAX] {
        assert!(is_gone(pid), "{pid}");
    }
    let mut child = Running::start(
        Command::new("/bin/sh")
            .envs([ceiling()])
            .args(["-c", "exit 0"]),
    );
    let pid = child.id();
    // Also while nobody has waited for it.
    wait_until("its end", || is_gone(pid));
    child.wait().unwrap();
    assert!(is_gone(pid));
}
