//! A fetch can leave its outputs with another program, or close them and keep the lock.

use super::*;
use std::time::Duration;

// REQ-STORE-007, REQ-NFR-008. The one deadline holds for all three ways of failing to end.
#[test]
fn a_fetch_cannot_hold_the_lock_by_holding_or_closing_a_stream() {
    for script in [
        "exec sleep 8",
        "exec >&- 2>&-; exec sleep 8",
        "sleep 8 & exit 0",
        "exec 1>&-; sleep 8 & exit 0",
    ] {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", script])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap());
        let mut printed = Vec::new();
        let before = Instant::now();
        let error = capture_into(
            command,
            "git",
            b"",
            Lent::Nothing,
            None,
            (Capture::All, &mut printed),
            Some(Fetch {
                time: Duration::from_millis(150),
                foreground: false,
            }),
        );
        assert!(
            matches!(
                error,
                Err(HostError::Io {
                    kind: ErrorKind::TimedOut,
                    ..
                })
            ),
            "{script}"
        );
        assert!(before.elapsed() < Duration::from_secs(5), "{script}");
    }
}

// REQ-STORE-007. A zero budget never starts a writer.
#[test]
fn a_fetch_with_no_time_left_does_not_start() {
    let mut out = vec![1];
    let error = capture_into(
        Command::new("/no-program"),
        "git",
        b"",
        Lent::Nothing,
        None,
        (Capture::All, &mut out),
        Some(Fetch {
            time: Duration::ZERO,
            foreground: false,
        }),
    );
    assert!(matches!(
        error,
        Err(HostError::Io {
            kind: ErrorKind::TimedOut,
            ..
        })
    ));
    assert!(out.is_empty());
}

// REQ-STORE-007. With a terminal a user program can share the foreground group. A grandchild
// can then outlive Git and keep both its pipes open. We must not wait on the readers after expiry.
#[test]
fn a_fetch_can_leave_a_foreground_helper_with_both_pipes() {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "sleep 6 & exit 0"]);
    let mut out = Vec::new();
    let before = Instant::now();
    let error = capture_into(
        command,
        "git",
        b"",
        Lent::Nothing,
        None,
        (Capture::All, &mut out),
        Some(Fetch {
            time: Duration::from_millis(150),
            foreground: true,
        }),
    );
    assert!(matches!(
        error,
        Err(HostError::Io {
            kind: ErrorKind::TimedOut,
            ..
        })
    ));
    assert!(before.elapsed() < Duration::from_secs(4));
}
