//! What a person reads while a key waits for them (ARCHITECTURE section 5.5, "Signing"). The tests say how long is long, so none of
//! them waits for a real time to pass.

use std::time::Duration;

use super::*;
use crate::install::drained::wait_until;

const HOUR: Duration = Duration::from_secs(3600);

fn line(remote: &str) -> String {
    format!("gitregister: {remote}: waiting for your key to sign the ledger commit\n")
}

/// A machine in the first clone, for which a Git that takes longer than this waits for a person.
fn patient(two: &Two, patience: Duration) -> Disturbed {
    let host = Counted::new(&two.a, &two.git).host();
    Disturbed::on(host.with_patience(patience))
}

// REQ-LEDGER-004, REQ-NFR-004: the line is there while Git still waits, once for each signature that is asked for, with the name of the
// remote and with nothing that Git or the program says. A document on standard output is not disturbed.
#[test]
fn a_person_is_told_while_the_key_waits() {
    for git_program in gits() {
        for more in [&[][..], &["--json"]] {
            let (two, signer) = Two::signing("ledger", &git_program);
            let other = two.a.dir.at("other.git");
            git("/", &["init", "-q", "--bare", &other]);
            git(&two.a.code, &["remote", "add", "other", &other]);
            two.a
                .ok(&["share", "other", "ledger", "--commits", "origin"]);
            two.a.did("codex:1", "one", 1, "HEAD");
            // The second question comes of a ledger that moved, the third is for the other remote, whose key says no.
            let remotes = ["origin", "origin", "other"];
            let expected =
                |count: usize| -> String { remotes[..count].iter().map(|one| line(one)).collect() };
            let mut machine = patient(&two, Duration::ZERO);
            let said = machine.said.clone();
            let ran = signer.run_beside(&mut machine, &[&["sync"], more].concat(), |number| {
                wait_until("the line", || said.text().len() >= expected(number).len());
                assert_eq!(said.text(), expected(number));
                match number {
                    1 => two.a.did("codex:2", "two", 1, "HEAD"),
                    2 => {}
                    _ => return Says::No,
                }
                Says::Yes
            });
            assert_eq!((ran.status, signer.asked().len()), (2, 3), "{}", ran.err);
            assert_eq!(said.text(), expected(3));
            assert!(!ran.err.contains("waiting") && !ran.out.contains("waiting"));
            if more.is_empty() {
                continue;
            }
            assert_eq!(list(&ran.json(), "remotes").len(), 2);
        }
    }
}

// REQ-LEDGER-004: nobody is told of a key that answers in time, of a run that asks for none, or of a signature that is there already.
#[test]
fn nobody_is_told_where_no_key_waits() {
    let (two, signer) = Two::signing("ledger", &gits()[0]);
    let run = |patience, more: &[&str], status| {
        let mut machine = patient(&two, patience);
        let one = two.sync_on(&mut machine, more, status);
        assert_eq!(machine.said.text(), "", "{more:?}");
        text(&one, "published")
    };
    two.a.did("codex:1", "one", 1, "HEAD");
    assert_eq!(run(Duration::ZERO, &["--dry-run"], 0), "not sent");
    signer.set("register.sign", "perhaps");
    assert_eq!(run(Duration::ZERO, &[], 2), "not signed");
    signer.unset("register.sign");
    assert_eq!(run(HOUR, &[], 0), "done");
    assert_eq!(run(Duration::ZERO, &[], 0), "nothing to send");
    assert_eq!(signer.asked().len(), 1);
    signer.set("register.sign", "false");
    two.a.did("codex:2", "two", 1, "HEAD");
    assert_eq!(run(Duration::ZERO, &[], 0), "done");
    super::super::history::mirror(&two);
    signer.set("register.sign", "true");
    assert_eq!(run(Duration::ZERO, &["--restore"], 0), "done");
    assert_eq!(signer.asked().len(), 1);
}

// REQ-LEDGER-004, model: Signing.TheSameIsSignedOnce. The run starts again and has its signature still, so it waits for nobody.
#[test]
fn a_signature_that_is_used_again_is_waited_for_once() {
    let (two, signer) = Two::signing("ledger", &gits()[0]);
    // No ledger that this clone ever had is the one that goes.
    two.a.did("codex:2", "two", 1, "HEAD");
    two.a.did("codex:1", "one", 1, "HEAD");
    does(&two, &two.a, &["private", "codex:2"]);
    let mut machine = patient(&two, Duration::ZERO);
    let said = machine.said.clone();
    let arguments = ["sync", "origin", "--json"];
    let ran = signer.run_beside(&mut machine, &arguments, |_| {
        wait_until("the line", || !said.text().is_empty());
        remove_unreachable(&two.a);
        Says::Yes
    });
    assert_eq!(number(&about(&ran, "origin"), "tries"), 2);
    assert_eq!((said.text(), signer.asked().len()), (line("origin"), 1));
}
