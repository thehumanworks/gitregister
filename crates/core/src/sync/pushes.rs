//! What a `sync` may make of the marker of a push (ARCHITECTURE section 5.5, "Auto"; model `AutoSync`, rule 3).
//!
//! The hook writes the marker when the push begins, and nobody tells when it ends. So it is asked whether the Git that pushes
//! still runs. Of a marker that names none, or one that nobody can look at, only its age says something.

use crate::event::Pushed;
use crate::ids::Time;

/// For how many seconds a push is waited for that nobody can look at.
pub const FIXED_WAIT: u64 = 5;

/// From which age in seconds on the marker of such a push may be cleared. Before that a push can still be under way.
const CLEARED_AFTER: u64 = 60 * 60;

/// From which age in seconds on a push counts as over whatever its marker says: the ID can belong to another program by then.
const OVER_AFTER: u64 = 24 * 60 * 60;

/// How a push stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserPush {
    /// It can still be under way, so no sync has seen all of it.
    UnderWay,
    /// It counts as over, and nobody can tell for sure. A sync follows it, and its marker stays.
    ProbablyOver,
    /// It is over, and a sync that saw it may clear the marker.
    Over,
}

impl UserPush {
    /// Whether a sync that begins now sees what the push brought.
    pub fn is_over(self) -> bool {
        self != UserPush::UnderWay
    }

    /// How the push of a marker stands at `now`. `is_running` is what the system says of the process that the marker names, and
    /// none when it names none or nobody can tell.
    pub fn of(marker: &Pushed, now: Time, is_running: Option<bool>) -> UserPush {
        let age = now.seconds().saturating_sub(marker.at.seconds());
        match marker.pusher.and(is_running) {
            _ if age > OVER_AFTER => UserPush::Over,
            Some(true) => UserPush::UnderWay,
            Some(false) => UserPush::Over,
            None if age > CLEARED_AFTER => UserPush::Over,
            // The time in a marker has no parts of a second. Whoever waited for all of them finds the push over.
            None if age >= FIXED_WAIT => UserPush::ProbablyOver,
            None => UserPush::UnderWay,
        }
    }
}
