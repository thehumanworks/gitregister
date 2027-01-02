//! What a `sync` makes of the marker of a push (ARCHITECTURE section 5.5, "Auto").

use register_core::event::{ProcessId, Pushed, RemoteName};
use register_core::sync::pushes::{FIXED_WAIT, UserPush};

use crate::world::time;

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

fn at_age(age: u64, pusher: Option<u32>, is_running: Option<bool>) -> UserPush {
    let marker = Pushed {
        at: time(1000),
        remote: RemoteName::new("origin").unwrap(),
        pusher: pusher.and_then(ProcessId::new),
    };
    UserPush::of(&marker, time(1000 + age), is_running)
}

// REQ-SYNC-008, model: AutoSync.ShownAsDoneIsDone
#[test]
fn a_push_is_over_when_its_git_is_gone() {
    for age in [0, 1, FIXED_WAIT, HOUR, HOUR + 1, DAY] {
        assert_eq!(at_age(age, Some(7), Some(true)), UserPush::UnderWay);
        assert_eq!(at_age(age, Some(7), Some(false)), UserPush::Over);
    }
    // The number can belong to another program by then.
    assert_eq!(at_age(DAY + 1, Some(7), Some(true)), UserPush::Over);
}

// REQ-SYNC-008, model: AutoSync.ShownAsDoneIsDone
#[test]
fn a_push_that_nobody_can_look_at_is_judged_by_its_age() {
    for pusher in [None, Some(7)] {
        for (age, push) in [
            (0, UserPush::UnderWay),
            (FIXED_WAIT - 1, UserPush::UnderWay),
            (FIXED_WAIT, UserPush::ProbablyOver),
            (HOUR, UserPush::ProbablyOver),
            (HOUR + 1, UserPush::Over),
            (DAY + 1, UserPush::Over),
        ] {
            assert_eq!(at_age(age, pusher, None), push, "{age}");
        }
    }
    // What is said of a process says nothing of a marker that names none.
    assert_eq!(at_age(1, None, Some(false)), UserPush::UnderWay);
}

// REQ-NFR-008: the clock went back.
#[test]
fn a_marker_from_the_future_is_of_a_push_under_way() {
    let marker = Pushed {
        at: time(1000),
        remote: RemoteName::new("origin").unwrap(),
        pusher: None,
    };
    assert_eq!(UserPush::of(&marker, time(1), None), UserPush::UnderWay);
}
