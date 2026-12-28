//! Whom `export` leaves out whatever a register holds, and what it says when a session becomes private while it runs (REQ-PRIV-004,
//! DECISIONS D97).

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use register_core::ids::{CommitId, SessionKey};
use register_core::record::{Body, Record, Void};
use register_core::sync::{State, StateFile};
use register_kernel::names::LEDGER_REF;

use crate::changes::{EXPORT, LINE, add, many, named, started, url};
use crate::exported::entry;
use crate::machines::watched;
use crate::random::Rng;
use crate::recorded::{at, key, linked, tombstone};
use crate::{Fixture, Ran, git, real, run_on, write};

/// The sessions of a register that is made up. Nobody has an entry of the last two.
const SESSIONS: usize = 9;
const WITH_ENTRIES: usize = 7;

fn name(session: usize) -> String {
    format!("a:s{session}")
}

/// A register that is made up: who is said to have started whom, and what the user said of each.
struct MadeUp {
    fixture: Fixture,
    records: Vec<Record>,
    parents: BTreeMap<usize, BTreeSet<usize>>,
    marks: BTreeMap<usize, State>,
}

/// Commits with a file for each session that wrote in it, sessions that started each other in any way, also in a circle and also by
/// entries that disagree, and links that were made and withdrawn as it came.
fn made_up(rng: &mut Rng) -> MadeUp {
    let fixture = Fixture::with_store("sha1");
    let mut wrote = vec![String::new(); SESSIONS];
    let mut commits = Vec::new();
    for commit in 0..3 {
        for (session, calls) in wrote.iter_mut().enumerate() {
            let file = format!("c{commit}/s{session}.txt");
            let content = format!("{LINE} {commit} {session}");
            write(
                &format!("{}/{file}", fixture.code),
                format!("{content}\n").as_bytes(),
            );
            *calls += &format!(
                "{{\"kind\":\"tool\",\"at\":1000000000,\"tool\":{{\"name\":\"Write\",\"args\":{{\"content\":\"{content}\"}}}},\"files\":[\"/work/{file}\"]}}\n"
            );
        }
        let directory = format!("c{commit}");
        git(&fixture.code, &["add", &directory]);
        git(
            &fixture.code,
            &["commit", "-q", "-m", "x", "--", &directory],
        );
        commits.push(fixture.id("HEAD"));
    }
    let mut records = Vec::new();
    let mut parents: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (session, calls) in wrote.iter().enumerate().take(WITH_ENTRIES) {
        let mut parent = |rng: &mut Rng| {
            let other = rng.below(SESSIONS);
            let is_other = other != session && rng.below(4) > 0;
            is_other.then(|| parents.entry(session).or_default().insert(other));
            is_other.then_some(other)
        };
        let more = parent(rng).map(|parent| format!(",\"parent\":\"s{parent}\""));
        fixture.imported(&format!(
            "{{\"gitregister\":\"transcript\",\"v\":1,\"provider\":\"a\",\"session\":\"s{session}\"{}}}\n{calls}",
            more.unwrap_or_default()
        ));
        if rng.below(4) == 0
            && let Some(parent) = parent(rng)
        {
            records.push(entry(&name(session), &name(parent)));
        }
    }
    for id in &commits {
        for session in 0..SESSIONS {
            if rng.below(3) == 0 {
                records.push(linked(id, &name(session), &["env:a"], None));
            }
            if rng.below(8) == 0 {
                let id = CommitId::new(id).unwrap();
                let void = Void::new(id, key(&name(session)), at(1_800_000_000));
                records.push(Record::new(Body::Void(void)).unwrap());
            }
        }
    }
    if rng.below(3) == 0 {
        records.push(tombstone(&name(rng.below(SESSIONS)), None));
    }
    fixture.add(records);
    let ledger = fixture.ledger();
    let records = ledger.records_under("");
    let records = records.map(|(_, stored)| stored.known().unwrap().clone());
    let mut marks = BTreeMap::new();
    for session in 0..SESSIONS {
        match rng.below(8) {
            0 | 1 => marks.insert(session, State::Never),
            2 => marks.insert(session, State::Allow),
            _ => None,
        };
    }
    MadeUp {
        records: records.collect(),
        fixture,
        parents,
        marks,
    }
}

impl MadeUp {
    /// Whether a session is private: by what the user said of it, and else by any session that is said to be above it.
    fn is_private(&self, session: usize) -> bool {
        let mut seen = BTreeSet::from([session]);
        let mut waiting = vec![session];
        while let Some(one) = waiting.pop() {
            match self.marks.get(&one) {
                Some(State::Never) => return true,
                Some(State::Allow) => {}
                None => {
                    let above = self.parents.get(&one).into_iter().flatten();
                    waiting.extend(above.filter(|above| seen.insert(**above)));
                }
            }
        }
        false
    }

    fn mark(&self, rng: &mut Rng) {
        for (session, state) in &self.marks {
            let file = StateFile {
                at: at(1),
                state: *state,
            };
            let mut bytes = file.encode().unwrap();
            if *state == State::Never && rng.below(3) == 0 {
                // What cannot be read can have been that.
                bytes.pop();
            }
            write(&sharing(&self.fixture, *session), &bytes);
        }
    }
}

fn sharing(fixture: &Fixture, session: usize) -> String {
    let id = key(&name(session));
    format!("{}/state/sharing/{}", fixture.register(), id.id().as_str())
}

fn session_of(record: &Record) -> &SessionKey {
    match record.body() {
        Body::Link(link) => link.session(),
        Body::Void(void) => void.session(),
        Body::Session(entry) => entry.body().session(),
        Body::Tombstone(tombstone) => tombstone.session(),
    }
}

/// Whether the output or a note has the key or the ID of a session.
fn names(ran: &Ran, session: usize) -> bool {
    let key = key(&name(session));
    let mut names = [key.as_str(), key.id().as_str()].into_iter();
    names.any(|name| ran.out.contains(name) || ran.err.contains(name))
}

// REQ-PRIV-004, DECISIONS D97: whatever the register holds and whatever the user said of the sessions, the output is byte for byte that
// of a clone which never had a record of those that are private, and neither it nor a note names one. The same when the
// register is too large to be read whole.
#[test]
fn the_output_is_that_of_a_clone_without_the_private_sessions() {
    let (mut withheld, mut others) = (0, 0);
    for seed in 0..24 {
        let rng = &mut Rng::new(seed);
        let made = made_up(rng);
        let fixture = &made.fixture;
        let is_too_large = seed % 4 == 3;
        if is_too_large {
            fixture.overfill();
        }
        let before = fixture.run(&EXPORT);
        made.mark(rng);
        let marked = fixture.run(&EXPORT);
        let private: BTreeSet<usize> = (0..SESSIONS).filter(|it| made.is_private(*it)).collect();
        for session in &private {
            assert!(!names(&marked, *session), "seed {seed}: {session}");
            withheld += usize::from(names(&before, *session));
        }

        let keys: BTreeSet<SessionKey> = private.iter().map(|it| key(&name(*it))).collect();
        let mut left = made.records.clone();
        left.retain(|record| !keys.contains(session_of(record)));
        git(fixture.store(), &["update-ref", "-d", LEDGER_REF]);
        fixture.add(left);
        if is_too_large {
            fixture.overfill();
        }
        std::fs::remove_dir_all(format!("{}/state/sharing", fixture.register())).ok();
        let without = fixture.run(&EXPORT);
        assert_eq!(marked.out, without.out, "seed {seed}");
        let (said, notes): (Vec<&str>, Vec<&str>) = marked
            .err
            .lines()
            .partition(|line| line.contains(" left out, "));
        assert_eq!(
            notes,
            without.err.lines().collect::<Vec<_>>(),
            "seed {seed}"
        );
        assert!(marked.out == before.out || said.len() == 1, "seed {seed}");
        others += without.out.lines().count();
    }
    assert!(withheld > 20 && others > 20, "{withheld} and {others}");
}

/// Exports on a machine on which somebody keeps `codex:gone` or `a:main` private before Git is asked for a patch, after so many
/// others.
fn marked_after(fixture: &Rc<Fixture>, session: &'static str, patches: usize) -> Ran {
    let mut machine = watched(real(&fixture.code));
    let (theirs, mut seen) = (fixture.clone(), 0);
    machine.meanwhile = Some(Box::new(move |args| {
        if args.contains(&"--unified=0") {
            if seen == patches {
                theirs.ok(&["private", session]);
            }
            seen += 1;
        }
    }));
    let ran = run_on(&EXPORT, &mut machine);
    assert_eq!(ran.status, 0, "{}", ran.err);
    ran
}

// REQ-PRIV-004, REQ-NFR-009, DECISIONS D97: a session that becomes private while the records are written is in none of the next
// hundreds. What was written before names it, and the command says that, and not only that it left the session out.
#[test]
fn a_session_that_becomes_private_meanwhile() {
    let (fixture, _) = many(250);
    let fixture = Rc::new(fixture);
    let whole = fixture.run(&EXPORT);
    for (patches, records) in [(0, 100), (1, 200), (2, 250)] {
        let ran = marked_after(&fixture, "codex:gone", patches);
        let named = whole.out.split_inclusive('\n').take(records);
        assert_eq!(ran.out, named.collect::<String>(), "{patches}");
        let says = "gitregister: 1 session that these records name became private here after they were written: run the command again for records without it.\n";
        assert!(ran.err.contains(says), "{patches}: {}", ran.err);
        let is_left_out = ran.err.contains("gitregister: 1 session was left out, ");
        assert_eq!(is_left_out, records < 250, "{patches}: {}", ran.err);
        fixture.ok(&["allow", "codex:gone"]);
        assert_eq!(fixture.run(&EXPORT), whole);
    }
}

// REQ-PRIV-004, FORMATS section 9 (`startedSessions`): the same for what the session started, which has no link.
#[test]
fn a_family_that_becomes_private_meanwhile() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let id = add(&fixture, "f.txt", LINE);
    started(&fixture, "sub", "main");
    fixture.add(vec![linked(&id, "a:main", &["env:a"], None)]);
    let ran = marked_after(&fixture, "a:main", 0);
    assert_eq!(named(&ran), [url("a:sub")]);
    let says = "gitregister: 2 sessions that these records name became private here after they were written: run the command again for records without them.\n";
    assert!(ran.err.contains(says), "{}", ran.err);
}
