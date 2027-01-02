//! What a failure that is remembered does: which one stays, what takes it away, and when the key is left alone.

use std::cell::Cell;
use std::rc::Rc;

use register_core::ids::Time;
use register_core::sync::Reason;
use register_core::sync::transport::RemoteRef;

use super::world::{NOW, commits, follow_on, machine, nested};
use super::*;

/// The bytes that another run leaves for a failure of this kind, about this ref.
fn failure(reason: Reason, name: RemoteRef) -> Vec<u8> {
    let error = RemoteError::new(Time::new(NOW - 1).unwrap(), reason);
    error.about(name).encode().unwrap()
}

fn remember(two: &Two, reason: Reason) {
    let path = two.a.error_path();
    fs::create_dir_all(path.strip_suffix("/error").unwrap()).unwrap();
    fs::write(path, failure(reason, RemoteRef::ledger())).unwrap();
}

/// A machine whose command meets what another run remembers at its first look, so after it has begun with the remote.
fn beside_a_failure(two: &Two, bytes: Vec<u8>) -> Disturbed {
    let mut machine = machine(two);
    let path = two.a.error_path();
    let is_there = Rc::new(Cell::new(false));
    machine.before_look = Some(Box::new(move || {
        if !is_there.replace(true) {
            fs::write(&path, &bytes).unwrap();
        }
    }));
    machine
}

/// How often an automatic sync looked at a remote or pushed.
fn network(machine: &Disturbed) -> usize {
    let words = ["ls-remote", " push ", " fetch "];
    let is_it = |line: &&String| words.iter().any(|word| line.contains(word));
    machine.git.iter().filter(is_it).count()
}

// REQ-SYNC-005, REQ-SYNC-008: a remote that refuses is tried once. After that each push starts a sync that ends before it asks the
// remote anything. A person's `sync` tries again, and then all of them are there.
#[test]
fn a_refusal_is_not_tried_again_at_each_push() {
    for git_program in gits() {
        let two = without_key("ledger", git_program);
        two.hook(
            "pre-receive",
            "while read a b name; do case $name in refs/register/*) exit 1;; esac; done",
        );
        let mut pushes = vec![Push::is_made(&two, "origin", 1)];
        follow(&two, "origin", &pushes[0]);
        assert_eq!(
            (two.a.error(), log_of(&two)),
            (Some("refused"), vec!["refused".into()])
        );
        let remembered = fs::read(two.a.error_path()).unwrap();
        for number in 2..5 {
            let push = Push::is_made(&two, "origin", number);
            let mut machine = machine(&two);
            follow_on(&mut machine, "origin", Some(push.id()));
            assert_eq!(network(&machine), 0, "{:?}", machine.git);
            pushes.push(push);
        }
        assert_eq!(log_of(&two), ["refused"; 4]);
        assert_eq!(fs::read(two.a.error_path()).unwrap(), remembered);
        assert_eq!(markers_of(&two, "origin"), 4);
        fs::remove_file(format!("{}/hooks/pre-receive", two.remote)).unwrap();
        // Nobody has told this clone, so it is as before.
        follow(&two, "origin", &pushes[0]);
        assert_eq!(two.refs(), []);
        person(&two, "origin", 0);
        assert!(
            pushes
                .iter()
                .all(|push| links_to(&two.remote, &push.commit))
        );
        assert_eq!((two.a.error(), markers_of(&two, "origin")), (None, 0));
    }
}

// REQ-SYNC-005, REQ-LEDGER-004, model: Signing.AnAutomaticSyncDoesNotAskAgain, AutoSync.AnAutomaticSyncDoesNotAskAgain,
// AutoSync.APersonIsNeverTurnedAway: in four pushes the key is asked once when it says no, however it says it.
#[test]
fn an_automatic_sync_leaves_the_key_alone_after_a_failure() {
    for (at, says) in [Says::No, Says::Nothing, Says::Rubbish]
        .into_iter()
        .enumerate()
    {
        let gits = gits();
        let (two, signer) = Two::signing("ledger", &gits[at % gits.len()]);
        sets_auto(&two, "origin", "true");
        signer.says(says);
        let pushes: Vec<Push> = (1..5)
            .map(|number| {
                let push = Push::is_made(&two, "origin", number);
                follow(&two, "origin", &push);
                push
            })
            .collect();
        assert_eq!(signer.asked().len(), 1);
        assert_eq!((two.a.error(), two.refs()), (Some("unsigned"), vec![]));
        assert_eq!(log_of(&two), ["not-signed"; 4]);
        assert_eq!(markers_of(&two, "origin"), 4);
        // The key would sign now, and only a person may ask it.
        signer.says(Says::Yes);
        follow(&two, "origin", &pushes[3]);
        assert_eq!(signer.asked().len(), 1);
        a_person_asks_again(&two, &signer, &pushes);
    }
}

/// `a_sync_by_hand_asks_the_key_again`: model: Signing.APersonCanTryAgain, AutoSync.APersonIsNeverTurnedAway.
fn a_person_asks_again(two: &Two, signer: &Signer, pushes: &[Push]) {
    let before = signer.asked().len();
    person(two, "origin", 0);
    assert_eq!(signer.asked().len(), before + 1);
    assert!(
        pushes
            .iter()
            .all(|push| links_to(&two.remote, &push.commit))
    );
    assert_eq!((two.a.error(), markers_of(two, "origin")), (None, 0));
}

// REQ-SYNC-005, REQ-LEDGER-004, model: AutoSync.APersonIsNeverTurnedAway: a `sync` that a person typed asks again at once after a
// no, and as often as it is typed.
#[test]
fn a_sync_by_hand_asks_the_key_again() {
    let (two, signer) = Two::signing("ledger", &gits()[0]);
    sets_auto(&two, "origin", "true");
    let push = Push::is_made(&two, "origin", 1);
    signer.says(Says::No);
    for number in 1..3 {
        person(&two, "origin", 2);
        assert_eq!(
            (signer.asked().len(), two.a.error()),
            (number, Some("unsigned"))
        );
    }
    signer.says(Says::Yes);
    a_person_asks_again(&two, &signer, &[push]);
}

/// What another run remembered while a sync that a person typed was on its way, and what is left of it when that sync published the
/// ledger and signed nothing.
const AFTER_A_PUSH: [(Reason, bool); 6] = [
    (Reason::Unsigned, true),
    (Reason::Refused, false),
    (Reason::Invalid, false),
    (Reason::Replaced, false),
    (Reason::Missing, false),
    (Reason::Incomplete, false),
];

// REQ-SYNC-005, model: AutoSync.NoFailureIsStale, AutoSync.ANoIsKept: each kind goes with the success that disproves it, and with no
// other: a signature, a push of that ref, or steps 1 to 4 without a fault.
#[test]
fn a_failure_goes_with_the_success_that_disproves_it() {
    let words = |reason: Reason, stays: bool| stays.then_some(reason.as_str());
    for (reason, stays) in AFTER_A_PUSH {
        // A push of the ledger, without a signature.
        let two = without_key("ledger", gits()[0].clone());
        Push::is_made(&two, "origin", 1);
        let mut one = beside_a_failure(&two, failure(reason, RemoteRef::ledger()));
        two.sync_on(&mut one, &[], 0);
        assert_eq!(two.a.error(), words(reason, stays), "push, {reason:?}");

        // A look and nothing to send, by a person and by a `fetch`.
        for command in ["sync", "fetch"] {
            let mut one = beside_a_failure(&two, failure(reason, RemoteRef::ledger()));
            let ran = run_on(&[command, "origin"], &mut one);
            assert_eq!(ran.status, 0, "{}", ran.err);
            let stays = matches!(reason, Reason::Unsigned | Reason::Refused);
            assert_eq!(two.a.error(), words(reason, stays), "{command}, {reason:?}");
        }

        // The refusal of another ref than the one that was pushed.
        if reason == Reason::Refused {
            two.a.did("codex:9", "nine", 1, "HEAD");
            let name = RemoteRef::session(key("codex:9").id()).unwrap();
            let mut one = beside_a_failure(&two, failure(reason, name));
            two.sync_on(&mut one, &[], 0);
            assert_eq!(two.a.error(), Some("refused"));
            // The push of that one takes it away.
            two.a.ok(&["share", "origin", "all"]);
            let name = RemoteRef::session(key("codex:9").id()).unwrap();
            let mut one = beside_a_failure(&two, failure(reason, name));
            two.sync_on(&mut one, &[], 0);
            assert!(two.session_on_remote("codex:9").is_some());
            assert_eq!(two.a.error(), None);
        }

        // A signature.
        let (two, signer) = Two::signing("ledger", &gits()[0]);
        two.a.did("codex:1", "one", 1, "HEAD");
        let mut one = beside_a_failure(&two, failure(reason, RemoteRef::ledger()));
        two.sync_on(&mut one, &[], 0);
        assert_eq!(
            (signer.asked().len(), two.a.error()),
            (1, None),
            "{reason:?}"
        );
    }
}

// REQ-SYNC-005, model: AutoSync.NoFailureIsStale: what cannot be read counts as a refusal of nobody knows what. No success disproves
// that, so it stays until a person runs `sync`.
#[test]
fn a_damaged_failure_waits_for_a_person() {
    let two = without_key("ledger", gits()[0].clone());
    let push = Push::is_made(&two, "origin", 1);
    remember(&two, Reason::Missing);
    fs::write(two.a.error_path(), "x").unwrap();
    follow(&two, "origin", &push);
    two.a.ok(&["fetch", "origin"]);
    assert_eq!(fs::read(two.a.error_path()).unwrap(), b"x");
    assert_eq!((two.refs(), log_of(&two)), (vec![], vec!["refused".into()]));
    person(&two, "origin", 0);
    assert_eq!((two.a.error(), markers_of(&two, "origin")), (None, 0));
}

// REQ-SYNC-005, model: AutoSync.NoFailureIsStale: a run writes its failure once, and not over one that stands before it. The one
// kind that passes by itself keeps no automatic sync away.
#[test]
fn a_failure_is_written_once() {
    for is_typed in [true, false] {
        for there in Reason::ALL {
            let two = without_key("ledger", gits()[0].clone());
            let push = Push::is_made(&two, "origin", 1);
            two.hook("pre-receive", "exit 1");
            let mut one = beside_a_failure(&two, failure(there, RemoteRef::ledger()));
            let writes = Rc::new(Cell::new(0));
            let counted = Rc::clone(&writes);
            one.before_write = Some(Box::new(move |path| {
                counted.set(counted.get() + usize::from(path.ends_with("/error")));
            }));
            match is_typed {
                true => drop(two.sync_on(&mut one, &[], 2)),
                false => follow_on(&mut one, "origin", Some(push.id())),
            }
            let is_kept = there == Reason::Unsigned;
            let left = if is_kept { "unsigned" } else { "refused" };
            assert_eq!(two.a.error(), Some(left), "{there:?}");
            assert_eq!(writes.get(), usize::from(!is_kept), "{there:?}");
        }
    }
    let two = without_key("ledger", gits()[0].clone());
    let push = Push::is_made(&two, "origin", 1);
    remember(&two, Reason::Incomplete);
    follow(&two, "origin", &push);
    assert_eq!((two.a.error(), log_of(&two)), (None, vec!["done".into()]));
    assert!(links_to(&two.remote, &push.commit));
}

// REQ-SYNC-005, REQ-LEDGER-004, model: AutoSync.ANoIsKept: a no that comes while another run is at work is there when that one ends,
// whether it finishes, fails otherwise, has its signature already or is a `fetch`. A run that signs after it takes it away.
#[test]
fn a_no_is_not_lost_to_another_run() {
    let unsigned = || failure(Reason::Unsigned, RemoteRef::ledger());
    for git_program in gits() {
        for way in ["finishes", "fetches", "is refused", "has signed"] {
            let (two, signer) = Two::signing("ledger", &git_program);
            two.a.did("codex:1", "one", 1, "HEAD");
            let mut other = match way {
                "has signed" => {
                    let mut machine = machine(&two);
                    let path = two.a.error_path();
                    machine.before_push = Some(Box::new(move || {
                        fs::write(&path, failure(Reason::Unsigned, RemoteRef::ledger())).unwrap();
                    }));
                    machine
                }
                _ => {
                    git(&two.a.code, &["config", "register.sign", "false"]);
                    beside_a_failure(&two, unsigned())
                }
            };
            let status = match way {
                "is refused" => {
                    two.hook("pre-receive", "exit 1");
                    2
                }
                _ => 0,
            };
            let command = if way == "fetches" { "fetch" } else { "sync" };
            let ran = run_on(&[command, "origin"], &mut other);
            assert_eq!(ran.status, status, "{way}: {}", ran.err);
            assert_eq!(two.a.error(), Some("unsigned"), "{way}");
            assert_eq!(signer.asked().len(), usize::from(way == "has signed"));
        }
    }
}

// REQ-SYNC-008, REQ-LEDGER-004, model: AutoSync.OneAutomaticQuestion, AutoSync.EveryPushIsFollowed, AutoSync.EverySignatureGoes:
// while a run waits for the key of a remote, the sync of a push leaves the remote to it, and asks for that of another remote all
// the same. The signature that the first run gets is sent, whatever was pushed meanwhile, and its further round follows the push.
#[test]
fn one_automatic_sync_asks_the_key_at_a_time() {
    for git_program in gits() {
        for is_typed in [true, false] {
            let (two, signer) = Two::signing("ledger", &git_program);
            let other = two.a.dir.at("other.git");
            git("/", &["init", "-q", "--bare", &other]);
            git(&two.a.code, &["remote", "add", "other", &other]);
            two.a.ok(&["share", "other", "ledger"]);
            sets_auto(&two, "origin", "true");
            sets_auto(&two, "other", "true");
            let mut commits = commits(&two, 1..4).into_iter();
            let mut made = |remote: &str, number| {
                Push::is_made_of(&two, remote, number, commits.next().unwrap())
            };
            let first = made("origin", 1);
            let mut meanwhile = Vec::new();
            let mut skipped = 0;
            let id = first.id().to_string();
            let arguments = match is_typed {
                true => vec!["sync", "origin"],
                false => vec!["sync", "--after-push", "origin", "--pid", &id],
            };
            let ran = signer.run_beside(&mut machine(&two), &arguments, |number| {
                if number == 1 {
                    let push = made("origin", 2);
                    // It would wait for an answer of its own if it asked, so there is one.
                    let asked = nested(&signer, || follow(&two, "origin", &push));
                    assert_eq!(asked, 0);
                    assert_eq!((signer.asked().len(), two.refs()), (1, vec![]));
                    assert_eq!(log_of(&two), ["left-to-another"]);
                    assert!(push.is_marked(&two));
                    let elsewhere = made("other", 3);
                    skipped = nested(&signer, || follow(&two, "other", &elsewhere));
                    assert_eq!(skipped, 1);
                    assert!(links_to(&other, &elsewhere.commit));
                    meanwhile.push(push);
                }
                Says::Yes
            });
            assert_eq!(ran.status, 0, "{}", ran.err);
            // One for the push, one for that of the other remote, and one for the further round.
            assert_eq!(signer.asked().len(), 3);
            assert!(links_to(&two.remote, &first.commit));
            assert!(links_to(&two.remote, &meanwhile[0].commit));
            assert_eq!(two.published().len(), 2);
            for remote in ["origin", "other"] {
                assert_eq!(markers_of(&two, remote), 0, "{remote}");
            }
            let own: &[&str] = if is_typed {
                &["done"]
            } else {
                &["done", "done"]
            };
            assert_eq!(log_of(&two), [&["left-to-another", "done"], own].concat());
            assert!(no_directory(&two.a) && two.a.error().is_none());
        }
    }
}

// REQ-SYNC-005, REQ-LEDGER-004, model: AutoSync.AnAutomaticSyncDoesNotAskAgain, rule 6: a no, a refusal, or a person who switches
// `auto` off, all after the run has begun with the remote: it asks once more just before the key, and leaves that alone.
#[test]
fn an_automatic_sync_asks_whether_it_may_just_before_the_key() {
    for (reason, word) in [
        (Some(Reason::Unsigned), "not-signed"),
        (Some(Reason::Refused), "refused"),
        (None, "not-tried"),
    ] {
        let (two, signer) = Two::signing("ledger", &gits()[0]);
        sets_auto(&two, "origin", "true");
        let push = Push::is_made(&two, "origin", 1);
        let mut machine = match reason {
            Some(reason) => beside_a_failure(&two, failure(reason, RemoteRef::ledger())),
            None => machine(&two),
        };
        if reason.is_none() {
            let code = two.a.code.clone();
            machine.before_look = Some(Box::new(move || {
                git(&code, &["config", "register.origin.auto", "false"]);
            }));
        }
        let asked = nested(&signer, || {
            follow_on(&mut machine, "origin", Some(push.id()));
        });
        assert_eq!(asked, 0, "{word}");
        assert_eq!(log_of(&two), [word]);
        assert!(push.is_marked(&two) && two.refs().is_empty());
        assert_eq!(two.a.error(), reason.map(Reason::as_str));
        assert!(no_directory(&two.a));
    }
}

// REQ-SYNC-008, REQ-LEDGER-004, model: AutoSync (AutoSync.unlocked.cfg), rule 14: without locks nobody can tell that a run waits for
// the key, so the sync of a push asks it too. Each push is followed all the same, and nothing is left.
#[test]
fn without_locks_nobody_steps_back() {
    let (two, signer) = Two::signing("ledger", &gits()[0]);
    sets_auto(&two, "origin", "true");
    let commits = commits(&two, 1..3);
    let _first = Push::is_made_of(&two, "origin", 1, commits[0].clone());
    let unlocked = || {
        let mut machine = machine(&two);
        machine.without_locks = true;
        machine
    };
    let mut asked = 0;
    let ran = signer.run_beside(&mut unlocked(), &["sync", "origin"], |number| {
        if number == 1 {
            let push = Push::is_made_of(&two, "origin", 2, commits[1].clone());
            asked = nested(&signer, || {
                follow_on(&mut unlocked(), "origin", Some(push.id()));
            });
        }
        Says::Yes
    });
    assert_eq!((ran.status, asked), (0, 1), "{}", ran.err);
    assert!(commits.iter().all(|commit| links_to(&two.remote, commit)));
    assert_eq!(markers_of(&two, "origin"), 0);
    assert_eq!(log_of(&two), ["done"]);
    assert!(no_directory(&two.a) && two.a.error().is_none());
}

// REQ-SYNC-008, model: AutoSync.OneAutomaticQuestion, rule 7: the directory of a run that was killed while it waited says nothing,
// because nobody holds its lock. Neither does one that names another remote, or one of a purge, which names none.
#[test]
fn a_killed_run_is_nobody() {
    for (named, is_held, is_in_the_way) in [
        (Some("origin"), false, false),
        (Some("other"), true, false),
        (None, true, false),
        (Some("origin"), true, true),
    ] {
        let (two, signer) = Two::signing("ledger", &gits()[0]);
        sets_auto(&two, "origin", "true");
        let push = Push::is_made(&two, "origin", 1);
        let directory = format!("{}/signing/{}", two.a.register(), "1766430000000000000-2-3");
        fs::create_dir_all(&directory).unwrap();
        fs::write(format!("{directory}/lock"), "").unwrap();
        if let Some(named) = named {
            fs::write(format!("{directory}/remote"), named).unwrap();
        }
        let mut holder = real(&two.a.code);
        if is_held {
            crate::take(&mut holder, &format!("{directory}/lock"));
        }
        follow(&two, "origin", &push);
        let word = if is_in_the_way {
            "left-to-another"
        } else {
            "done"
        };
        assert_eq!(log_of(&two), [word], "{named:?} {is_held}");
        assert_eq!(signer.asked().len(), usize::from(!is_in_the_way));
        assert_eq!(push.is_marked(&two), is_in_the_way);
    }
}

// REQ-SYNC-008, REQ-LEDGER-004, model: AutoSync.APersonIsNeverTurnedAway: a `sync` that a person typed asks the key while another run
// waits for it, and whatever is remembered.
#[test]
fn a_sync_by_hand_never_steps_back() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        sets_auto(&two, "origin", "true");
        let push = Push::is_made(&two, "origin", 1);
        let id = push.id().to_string();
        let arguments = ["sync", "--after-push", "origin", "--pid", &id];
        let mut asked = 0;
        signer.run_beside(&mut machine(&two), &arguments, |number| {
            if number == 1 {
                remember(&two, Reason::Unsigned);
                asked = nested(&signer, || drop(person(&two, "origin", 0)));
                assert!(links_to(&two.remote, &push.commit));
            }
            Says::Yes
        });
        assert_eq!(asked, 1);
        assert_eq!((two.a.error(), markers_of(&two, "origin")), (None, 0));
        assert!(no_directory(&two.a));
    }
}

// REQ-SYNC-005, REQ-LEDGER-004, model: AutoSync.EverySignatureGoes: what the key signed is sent as it is, whatever the user pushed
// while the key waited. The pushes go with a further round of their own.
#[test]
fn a_signature_is_sent_whatever_is_pushed_meanwhile() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        sets_auto(&two, "origin", "true");
        two.a.did("codex:1", "one", 1, "HEAD");
        let commits = commits(&two, 1..4);
        let mut pushes = Vec::new();
        let one = signer.run_beside(
            &mut machine(&two),
            &["sync", "origin", "--json"],
            |number| {
                if number == 1 {
                    for (commit, number) in commits.iter().zip(1..) {
                        let push = Push::is_made_of(&two, "origin", number, commit.clone());
                        let asked = nested(&signer, || follow(&two, "origin", &push));
                        assert_eq!(asked, 0);
                        pushes.push(push);
                    }
                }
                Says::Yes
            },
        );
        assert_eq!(one.status, 0, "{}", one.err);
        assert_eq!(number(&about(&one, "origin"), "tries"), 1);
        // One further round does for all three.
        assert_eq!((signer.asked().len(), two.published().len()), (2, 2));
        assert!(
            pushes
                .iter()
                .all(|push| links_to(&two.remote, &push.commit))
        );
        assert_eq!(markers_of(&two, "origin"), 0);
    }
}
