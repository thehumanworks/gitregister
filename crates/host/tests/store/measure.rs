//! The two measurements for REQ-NFR-005. They run only on request, because they take a while and their result is a
//! number to read and not to check:
//!
//! `GITREGISTER_MEASURE=1 cargo test --release -p register-host --test store measure -- --nocapture`

use std::time::{Duration, Instant};

use register_host::{Limits, Locked, Store, Tidied};
use register_kernel::names::LEDGER_REF;

use crate::make::{self, adding, link, session};
use crate::plant::{self, File, file, ledger_format};
use crate::watched::Watched;
use crate::{Fixture, host, moves};

const LINKS: u64 = 100_000;
const TIMES: u64 = 30;

fn report(name: &str, mut times: Vec<Duration>) {
    times.sort();
    let of = |part: usize| times[(times.len() - 1) * part / 100].as_secs_f64() * 1000.0;
    println!(
        "{name}: median {:.1} ms, 95th percentile {:.1} ms",
        of(50),
        of(95)
    );
}

// REQ-NFR-005
#[test]
fn measure() {
    if std::env::var_os("GITREGISTER_MEASURE").is_none() {
        return;
    }
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let records = (0..LINKS).map(|number| link(number, number / 50, number));
    let files: Vec<File> = records
        .map(|record| file(record.path(), record.encode()))
        .chain([ledger_format()])
        .collect();
    let commit = plant::commit(&store, &files);
    plant::point(&store, LEDGER_REF, commit.as_str());
    println!("{}", fixture.git(&["count-objects", "-v"]));

    let time = |job: &mut dyn FnMut(u64)| {
        let one = |number| {
            let start = Instant::now();
            job(number);
            start.elapsed()
        };
        (0..TIMES).map(one).collect::<Vec<_>>()
    };
    report(
        "ledger_head",
        time(&mut |_| assert_eq!(fixture.head().as_ref(), Some(&commit))),
    );
    report(
        "read_ledger_part, one commit",
        time(&mut |number| {
            let commits = [make::commit(number * 997)];
            let part = fixture.store().read_ledger_part(&commit, &commits, &[]);
            assert_eq!(part.unwrap().ledger.len(), 1);
        }),
    );
    report(
        "read_ledger_part, one commit and one session",
        time(&mut |number| {
            let commits = [make::commit(number * 997)];
            let sessions = [session(number).id().clone()];
            let part = fixture
                .store()
                .read_ledger_part(&commit, &commits, &sessions);
            assert_eq!(part.unwrap().ledger.len(), 1);
        }),
    );
    let mut head = commit.clone();
    report(
        "apply, one new link",
        time(&mut |number| {
            let plan = adding(Some(head.clone()), vec![link(number, LINKS, 0)]);
            let new = moves(fixture.apply(&plan)).ledger.unwrap();
            assert_ne!(new, head);
            head = new;
        }),
    );
    report(
        "tidy, nothing to remove",
        time(&mut |_| {
            let tidied = fixture.store().tidy_undisturbed().unwrap();
            assert_eq!(tidied, Tidied::default());
        }),
    );
    let start = Instant::now();
    assert_eq!(
        fixture.store().read_ledger(&commit).unwrap().len() as u64,
        LINKS
    );
    println!("read_ledger, all: {:?}", start.elapsed());

    let mut watched = Watched::new(host(&fixture.code));
    let plan = adding(Some(head), vec![link(1, LINKS + 1, 0)]);
    moves(watched.apply(&fixture.layout, &plan, Locked::Held));
    Store::new(&mut watched, &fixture.layout, Limits::default())
        .read_ledger_part(&commit, &[make::commit(1)], &[])
        .unwrap();
    for (args, input) in watched.git {
        let input = input.len();
        println!("{} ({input} bytes of input)", args.join(" "));
    }
}
