//! Every Git command that the store runs, with its arguments. A new one, or a new option, shows up here.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::CommitId;
use register_core::plan::StorePlan;
use register_core::sync::sign::Settings;
use register_core::verify::Contents;
use register_host::{Limits, Locked, Store};

use crate::make::{self, adding, at, link, redacted, session, snapshot};
use crate::watched::Watched;
use crate::{Fixture, host, moves};

/// The arguments with the IDs and the names that depend on the case replaced by a word.
fn shape(args: &[String]) -> String {
    let word = |arg: &String| {
        if arg.len() == 40 && arg.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            "<id>".to_string()
        } else if arg.len() == 41 && arg.starts_with('^') {
            "^<id>".to_string()
        } else if arg.starts_with("refs/register/sessions/") {
            "<session ref>".to_string()
        } else if arg.contains("/objects/pack/tmp_idx_pack-7-") {
            "<new index>".to_string()
        } else if arg.contains("/objects/pack/pack-") && arg.ends_with(".pack") {
            "<pack>".to_string()
        } else if arg.starts_with("gitregister.in=") {
            "gitregister.in=<run>".to_string()
        } else if arg.starts_with("../signing/") {
            assert!(arg.ends_with("/pack/pack"));
            "../signing/<run>/pack/pack".to_string()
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
    let layout = &fixture.layout;
    let (of, text) = (session(1), redacted("text"));
    let mut plan = adding(None, vec![link(1, 1, 0)]);
    plan.replace_session(&of, None, vec![snapshot(&of, 1, &text)])
        .unwrap();
    let first = moves(watched.apply(layout, &plan, Locked::Held));
    let first = first.ledger.unwrap();
    let next = adding(Some(first.clone()), vec![link(2, 1, 0)]);
    let second = moves(watched.apply(layout, &next, Locked::Held));
    let second = second.ledger.unwrap();
    let mut store = Store::new(&mut watched, layout, Limits::default());
    let ledger = store.read_ledger(&first).unwrap();
    let late = StorePlan::merge(Some(first.clone()), at(0), second, &ledger);
    moves(watched.apply(layout, &late, Locked::Held));
    let mut store = Store::new(&mut watched, layout, Limits::default());
    store.ledger_head().unwrap();
    store.session_refs().unwrap();
    store.ledger_paths(&first).unwrap();
    let packs = format!("{}/objects/pack", layout.store());
    std::fs::create_dir_all(&packs).unwrap();
    std::fs::write(format!("{packs}/pack-7.pack"), "PACK").unwrap();
    store.tidy(Locked::Unsupported).unwrap();
    store.tidy_undisturbed().unwrap();
    store.leftovers(Locked::Held).unwrap();
    store
        .read_ledger_part(&first, &[make::commit(1)], &[])
        .unwrap();
    store.read_session_content(&of, None).unwrap().unwrap();
    let mut plan = adding(Some(first), vec![]);
    plan.delete_session(&of, make::commit(1)).unwrap();
    store.apply(&plan, Locked::Unsupported).unwrap();

    // `verify` and `repair`.
    let heads = store.heads().unwrap();
    let head = heads.ledger.clone().unwrap().unwrap();
    let structure = store.check_ledger(&head, None).unwrap();
    store
        .check_sessions(&heads, &mut Contents::new(&structure))
        .unwrap();
    store.earlier(&head, &head).unwrap();
    store.check_history(&head, None).unwrap();
    store.check_history(&head, Some(&head)).unwrap();
    store.strangers().unwrap();
    // A file that is no object, in the place of one that nothing needs.
    let single = format!("{}/objects/12/{}", layout.store(), "3".repeat(38));
    std::fs::create_dir_all(format!("{}/objects/12", layout.store())).unwrap();
    std::fs::write(single, "garbage").unwrap();
    assert_eq!(store.remove_no_objects().unwrap().removed, 1);
    store.unreadable(&mut BTreeSet::new()).unwrap();
    let published = BTreeMap::from([("origin".to_string(), Some(head.clone()))]);
    let accepted = BTreeSet::from([head.clone()]);
    for from in [
        BTreeMap::new(),
        BTreeMap::from([("origin".to_string(), head.clone())]),
    ] {
        store
            .signatures(&published, &from, &accepted)
            .unwrap()
            .unwrap();
    }
    store.published_ledgers().unwrap();
    store.pack(Locked::Unsupported).unwrap();
    // A single object makes the next pack necessary too. Only with a lock may we prune.
    let extra = adding(Some(head.clone()), vec![link(3, 1, 0)]);
    moves(store.apply(&extra, Locked::Held));
    store.pack(Locked::Held).unwrap();
    // The commands after this one need a key: `signing/commands.rs` of the tests of the transport has them.
    let tree = store.tree_id(&head).unwrap();
    let key = Settings::read(b"").key();
    store
        .prepare_to_sign(tree, vec![head], at(0), key, Locked::Held)
        .unwrap();
    // The packs are asked when an object is lost.
    let lost = format!("{}/refs/heads/lost", layout.store());
    std::fs::create_dir_all(format!("{}/refs/heads", layout.store())).unwrap();
    std::fs::write(lost, format!("{}\n", "4".repeat(40))).unwrap();
    let mut whole = BTreeSet::new();
    let unread = store.unreadable(&mut whole).unwrap();
    assert_eq!(unread.objects.len(), 1);
    let lost = CommitId::new(&"4".repeat(40)).unwrap();
    let ids = BTreeSet::from([lost.as_str().to_string()]);
    assert_eq!(store.lost_below(&lost, &ids), Ok(ids.clone()));
    std::fs::write(format!("{packs}/pack-7.pack"), "PACK").unwrap();
    std::fs::write(format!("{packs}/pack-7.idx"), "").unwrap();
    assert_eq!(store.bad_packs(&ids).unwrap().indexes.len(), 1);
    for entry in std::fs::read_dir(&packs).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().unwrap() == "pack" {
            std::fs::remove_file(&path).unwrap();
            std::fs::write(&path, "PACK").unwrap();
        }
    }
    store.bad_packs(&ids).unwrap();

    let seen: BTreeSet<String> = watched.git.iter().map(|(args, _)| shape(args)).collect();
    let expected = [
        "-c core.filesRefLockTimeout=1000 -c core.packedRefsTimeout=1000 update-ref --stdin",
        "-c core.commitGraph=false rev-list --objects --no-object-names --stdin",
        "-c core.commitGraph=false rev-list --max-count=1 <id> ^<id>",
        "-c core.commitGraph=false rev-list --parents <id>",
        "-c core.commitGraph=false rev-list <id>",
        "-c core.commitGraph=false rev-list <id> ^<id>",
        "-c core.commitGraph=false rev-list --parents <id> ^<id>",
        "-c core.fsync=loose-object -c pack.compression=1 fast-import --depth=0 --quiet",
        "--git-dir=/dev/null index-pack --object-format=sha1 --no-rev-index -o <new index> <pack>",
        "--git-dir=/dev/null index-pack --verify --object-format=sha1 --no-rev-index <pack>",
        "-c gc.cruftPacks=true -c rerere.enabled=false -c gc.writeCommitGraph=false -c repack.packKeptObjects=true -c gc.packRefs=true gc --quiet --prune=2.weeks.ago",
        "-c gc.cruftPacks=true -c rerere.enabled=false -c gc.writeCommitGraph=false -c repack.packKeptObjects=true -c gc.packRefs=true gc --quiet --prune=never",
        "Loose: cat-file --batch-check --buffer",
        "Packs: cat-file --batch-check --buffer",
        "cat-file --batch --buffer",
        "cat-file --batch-check --buffer",
        "count-objects -v",
        "diff-tree --stdin --always -r -z --no-renames --name-status --diff-filter=a",
        "diff-tree -r -z --raw --no-renames <id> <id>",
        "for-each-ref --format=%(refname) %(objectname) refs",
        "for-each-ref --format=%(objectname) %(objecttype) <session ref>",
        "for-each-ref --format=%(objectname) %(objecttype) refs/register/ledge[r]",
        "for-each-ref --format=%(refname) %(objectname) refs/register/remotes",
        "for-each-ref --format=%(refname) %(objectname) refs/register/sessions",
        "for-each-ref --format=%(refname) %(objectname) refs/register/tmp",
        "for-each-ref --format=%(refname) %(objectname) refs/register/tmp refs/register/ledger",
        "for-each-ref --format=%(refname) %(objectname) refs/register/tmp refs/register/ledger <session ref>",
        "index-pack --no-rev-index -o <new index> <pack>",
        "ls-tree -r -z -l <id>",
        "ls-tree -r -z <id>",
        "show-index --object-format=sha1",
        "pack-objects -q ../signing/<run>/pack/pack",
    ];
    assert_eq!(seen, expected.map(str::to_string).into());
}
