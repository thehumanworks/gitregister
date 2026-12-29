//! Whole local ledger reads when a push returns to step 4 (M7-8).

use super::*;

fn one_link(program: PathBuf) -> Two {
    let two = Two::sharing("ledger", program);
    two.a.ok(&["link", "HEAD", "perf-agent:initial"]);
    two.sync(&two.a, &[], 0);
    two.a.ok(&["link", "HEAD", "perf-agent:sync-1"]);
    two
}

fn tree(store: &str) -> String {
    let root = format!("{LEDGER_REF}^{{tree}}");
    git(store, &["rev-parse", &root]).trim().to_string()
}

/// The full tree listing that precedes reading all the record blobs.
/// Looking just at paths to find a cut merge is a separate check.
fn full_reads(calls: &[String], tree: &str) -> usize {
    let listing = format!("ls-tree -r -z -l {tree}");
    calls.iter().filter(|call| call.ends_with(&listing)).count()
}

fn after_push(machine: &Disturbed) -> &[String] {
    let last = machine.git.iter().rposition(|git| git.contains(" push "));
    &machine.git[last.expect("pushed a ledger") + 1..]
}

// REQ-NFR-005 (workload), REQ-LEDGER-001, REQ-STORE-007. This ledger
// remains exactly the one that step 4 read before the push. Repeat the
// check of its ref after pushing, without reading all of its blobs again.
#[test]
fn a_one_link_sync_reads_the_same_local_ledger_once() {
    for program in gits() {
        let two = one_link(program);
        let a = &two.a;
        let own = tree(&a.store());
        let before = a.ledger();
        let mut machine = two.machine(a);
        let answer = two.sync_on(&mut machine, &[], 0);
        assert_eq!(sent(&answer), [1, 0, 0, 0]);
        assert_eq!(number(&answer, "tries"), 1);
        assert_eq!(full_reads(&machine.git, &own), 1, "{:#?}", machine.git);
        let after = after_push(&machine);
        assert_eq!(full_reads(after, &own), 0);
        assert!(
            after.iter().any(
                |call| call.contains("for-each-ref") && call.contains("refs/register/ledge[r]")
            )
        );
        assert_eq!(a.ledger(), before);
        assert_eq!(a.kept(), two.refs());
        assert_eq!(tree(&two.remote), own);
        assert_eq!(two.records_on_remote().len(), 2);
        let verified = two.run(a, &["verify", "--full"]);
        assert_eq!(verified.status, 0, "{verified:?}");
    }
}

// REQ-STORE-007. Do not skip any check when there is no exclusion.
#[test]
fn without_locks_the_whole_ledger_is_read_again_after_the_push() {
    let two = one_link(gits()[0].clone());
    let own = tree(&two.a.store());
    let mut machine = two.machine(&two.a);
    machine.without_locks = true;
    let answer = two.sync_on(&mut machine, &[], 0);
    assert_eq!(sent(&answer), [1, 0, 0, 0]);
    assert_eq!(full_reads(after_push(&machine), &own), 1);
    assert_eq!(two.a.kept(), two.refs());
}

// REQ-STORE-007, REQ-LEDGER-001. The first push either lands or loses to
// another clone. Just as the successful push goes out, another command in
// this clone changes the local ref. The new record must be read and kept.
#[test]
fn a_link_added_during_a_push_requires_another_read_even_on_retry() {
    for program in gits() {
        for retry in [false, true] {
            let two = one_link(program.clone());
            let a = &two.a;
            let mut machine = two.machine(a);
            let mut local = two.machine(a);
            let mut other = two.machine(&two.b);
            let mut race = retry;
            machine.before_push = Some(Box::new(move || {
                if std::mem::take(&mut race) {
                    let linked = run_on(&["link", "HEAD", "perf-agent:other"], &mut other);
                    assert_eq!(linked.status, 0, "{linked:?}");
                    let synced = run_on(&["sync", "origin"], &mut other);
                    assert_eq!(synced.status, 0, "{synced:?}");
                } else {
                    let linked = run_on(&["link", "HEAD", "perf-agent:late"], &mut local);
                    assert_eq!(linked.status, 0, "{linked:?}");
                }
            }));
            let answer = two.sync_on(&mut machine, &[], 0);
            assert_eq!(number(&answer, "tries"), if retry { 2 } else { 1 });
            let own = tree(&a.store());
            assert_eq!(
                full_reads(after_push(&machine), &own),
                1,
                "{:#?}",
                machine.git
            );
            assert_eq!(a.ledger().len(), if retry { 4 } else { 3 });
            assert_eq!(a.kept(), two.refs());
            assert_ne!(tree(&two.remote), own);
            let next = two.sync(a, &[], 0);
            assert_eq!(sent(&next), [1, 0, 0, 0]);
            assert_eq!(tree(&two.remote), own);
        }
    }
}
