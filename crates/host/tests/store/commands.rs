//! Every Git command that the store runs, with its arguments. A new one, or a new option, shows up here.

use std::collections::BTreeSet;

use register_core::plan::StorePlan;
use register_host::{Limits, Locked, Store};

use crate::make::{self, adding, at, link, redacted, session, snapshot};
use crate::watched::Watched;
use crate::{Fixture, host, moves};

/// The arguments with the IDs and the names that depend on the case replaced by a word.
fn shape(args: &[String]) -> String {
    let word = |arg: &String| {
        if arg.len() == 40 && arg.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            "<id>".to_string()
        } else if arg.starts_with("refs/register/sessions/") {
            "<session ref>".to_string()
        } else {
            arg.clone()
        }
    };
    args.iter().map(word).collect::<Vec<_>>().join(" ")
}

// REQ-STORE-004, REQ-PRIV-001: a closed list. None of them reaches the network, and all of them run on the store.
#[test]
fn the_store_runs_these_commands_and_no_other() {
    let fixture = Fixture::new("sha1");
    let mut watched = Watched::new(host(&fixture.code));
    let mut store = Store::new(&mut watched, &fixture.layout, Limits::default());
    let (of, text) = (session(1), redacted("text"));
    let mut plan = adding(None, vec![link(1, 1, 0)]);
    plan.replace_session(&of, None, vec![snapshot(&of, 1, &text)])
        .unwrap();
    let first = moves(store.apply(&plan, Locked::Held)).ledger.unwrap();
    let second = moves(store.apply(
        &adding(Some(first.clone()), vec![link(2, 1, 0)]),
        Locked::Held,
    ));
    let second = second.ledger.unwrap();
    let ledger = store.read_ledger(&first).unwrap();
    let late = StorePlan::merge(Some(first.clone()), at(0), second, &ledger);
    moves(store.apply(&late, Locked::Held));
    store.ledger_head().unwrap();
    store
        .read_ledger_part(&first, &[make::commit(1)], &[])
        .unwrap();
    store.read_session_content(&of, None).unwrap().unwrap();
    let mut plan = adding(Some(first), vec![]);
    plan.delete_session(&of, make::commit(1)).unwrap();
    store.apply(&plan, Locked::Unsupported).unwrap();

    let seen: BTreeSet<String> = watched.git.iter().map(|(args, _)| shape(args)).collect();
    let expected = [
        "-c core.filesRefLockTimeout=1000 -c core.packedRefsTimeout=1000 update-ref --stdin",
        "-c core.fsync=loose-object fast-import --quiet",
        "cat-file --batch",
        "cat-file --batch-check",
        "diff-tree -r -z --raw --no-renames <id> <id>",
        "for-each-ref --format=%(objectname) %(objecttype) <session ref>",
        "for-each-ref --format=%(objectname) %(objecttype) refs/register/ledger",
        "for-each-ref --format=%(refname) %(objectname) refs/register/ledger refs/register/tmp",
        "for-each-ref --format=%(refname) %(objectname) refs/register/ledger refs/register/tmp <session ref>",
        "ls-tree -r -z -l <id>",
    ];
    assert_eq!(seen, expected.map(str::to_string).into());
}
