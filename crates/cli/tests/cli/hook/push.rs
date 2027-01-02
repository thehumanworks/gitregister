//! What `pre-push` leaves and starts, by the settings of the remotes (ARCHITECTURE section 5.5, "Auto").

use register_core::event::ProcessId;

use super::inside::{log, machine, name, run, settings};
use crate::machines::{START, Writes};

/// The settings of the configuration as Git prints them, with a remote for each of these names.
fn printed(remotes: &[&str], ours: &[&str]) -> String {
    let remotes = remotes.iter().map(|name| format!("remote.{name}.url\nx\0"));
    let ours = ours.iter().map(|entry| format!("{entry}\0"));
    remotes.chain(ours).collect()
}

/// What stands about remotes in the events of one push.
fn event(remote: &str, pusher: &str) -> String {
    format!("{{\"at\":1800000000,{pusher}\"remote\":\"{remote}\",\"t\":\"pushed\",\"v\":1}}")
}

// REQ-SYNC-008, model: AutoSync.EveryPushIsFollowed: each remote that takes its commits from the pushed one gets a marker, and
// one process is started for all of them when one is to be followed. For the others none is, whatever they share.
#[test]
fn a_push_starts_one_sync_where_one_is_wanted() {
    let sync: &[&str] = &["sync", "--after-push", "origin", "--pid", "4711"];
    let cases: [(&[&str], &[&str], &[&str]); 9] = [
        (&[], &["origin"], &[]),
        (&["register.origin.share\nall"], &["origin"], &[]),
        (&["register.origin.auto\nfalse"], &["origin"], &[]),
        (&["register.origin.auto\ntrue"], &["origin"], sync),
        // A key without a value is true for Git.
        (&["register.origin.auto"], &["origin"], sync),
        (
            &[
                "register.records.commits\norigin",
                "register.records.auto\nyes",
            ],
            &["origin", "records"],
            sync,
        ),
        (
            &[
                "register.origin.auto\ntrue",
                "register.records.commits\norigin",
                "register.records.auto\ntrue",
            ],
            &["origin", "records"],
            sync,
        ),
        // Of a remote that follows another one a push says nothing.
        (
            &[
                "register.origin.commits\nrecords",
                "register.origin.auto\ntrue",
            ],
            &[],
            &[],
        ),
        (&["register.records.auto\ntrue"], &["origin"], &[]),
    ];
    for (ours, marked, started) in cases {
        let mut machine = machine(Writes::Kept);
        let remotes = printed(&["origin", "records"], ours);
        machine.instead = vec![("config --get-regexp", settings(0, &remotes))];
        machine.pusher = ProcessId::new(4711);
        run(&mut machine, &["pre-push", "origin", "../bare"]);
        let there = (0..4).filter_map(|number| machine.host.file(&name(number)));
        let there: Vec<&str> = there
            .map(|event| std::str::from_utf8(event).unwrap())
            .collect();
        let expected = marked
            .iter()
            .map(|remote| event(remote, "\"pusher\":4711,"));
        assert_eq!(there, expected.collect::<Vec<_>>(), "{ours:?}");
        let expected: &[&[&str]] = if started.is_empty() { &[] } else { &[started] };
        assert_eq!(machine.host.spawned, expected, "{ours:?}");
        assert_eq!(log(&machine), "");
        // The markers are there before the process that looks for them.
        let calls = machine.calls.iter();
        let calls: Vec<&String> = calls
            .filter(|call| call.starts_with("create") || call.starts_with("start"))
            .collect();
        assert_eq!(
            calls.len(),
            usize::from(!marked.is_empty()) + expected.len()
        );
        assert!(calls.first().is_none_or(|call| call.starts_with("create")));
    }
}

// REQ-SYNC-008: a hook that cannot find the Git that pushes says so by leaving it out, in the marker and in what it starts.
#[test]
fn a_push_whose_git_is_not_found_has_none() {
    let mut machine = machine(Writes::Kept);
    let remotes = printed(&["origin"], &["register.origin.auto\ntrue"]);
    machine.instead = vec![("config --get-regexp", settings(0, &remotes))];
    run(&mut machine, &["pre-push", "origin", "../bare"]);
    let there = machine.host.file(&name(0)).unwrap();
    assert_eq!(there, event("origin", "").as_bytes());
    assert_eq!(machine.host.spawned, [["sync", "--after-push", "origin"]]);
}

// REQ-SYNC-008, REQ-SYNC-001: a push to an address is one to no remote, and one that Git says no more of changes nothing. A
// name that gitregister can keep no state for has no marker either.
#[test]
fn a_push_to_no_remote_leaves_nothing() {
    for arguments in [["../bare", "../bare"], ["a/b", "../bare"], ["", "x"]] {
        let mut machine = machine(Writes::Kept);
        let remotes = printed(&["origin"], &["register.origin.auto\ntrue"]);
        machine.instead = vec![("config --get-regexp", settings(0, &remotes))];
        run(&mut machine, &["pre-push", arguments[0], arguments[1]]);
        assert_eq!(machine.host.file(&name(0)), None, "{arguments:?}");
        assert!(machine.host.spawned.is_empty(), "{arguments:?}");
        assert_eq!(log(&machine), "");
    }
}

// REQ-SYNC-008, REQ-CAPTURE-008: a sync that cannot be started, because the program is gone, leaves the marker and a line in the
// log. The hook ends as always.
#[test]
fn a_sync_that_cannot_be_started_leaves_the_marker() {
    let mut machine = machine(Writes::Kept);
    let remotes = printed(&["origin"], &["register.origin.auto\ntrue"]);
    machine.instead = vec![("config --get-regexp", settings(0, &remotes))];
    machine.refused = START.to_string();
    run(&mut machine, &["pre-push", "origin", "../bare"]);
    let there = machine.host.file(&name(0)).unwrap();
    assert_eq!(there, event("origin", "").as_bytes());
    assert_eq!(
        log(&machine),
        "1800000000 hook-pre-push program-not-found\n"
    );
}

// REQ-SYNC-008, REQ-CAPTURE-008: without the settings nobody knows what is wanted. Nothing is published then, and the push is
// marked all the same.
#[test]
fn settings_that_cannot_be_read_start_nothing() {
    let mut machine = machine(Writes::Kept);
    machine.instead = vec![("config --get-regexp", settings(128, ""))];
    machine.pusher = ProcessId::new(7);
    run(&mut machine, &["pre-push", "origin", "../bare"]);
    let there = machine.host.file(&name(0)).unwrap();
    assert_eq!(there, event("origin", "\"pusher\":7,").as_bytes());
    assert!(machine.host.spawned.is_empty());
    assert_eq!(
        log(&machine),
        "1800000000 hook-pre-push program-failed status=128\n"
    );
}
