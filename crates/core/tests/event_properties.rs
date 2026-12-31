//! Properties of `register_core::event` over generated events and bytes.

mod support;

use std::collections::BTreeMap;

use register_core::event::{
    AbsolutePath, Body, Commit, Event, EventName, Pairs, Parsed, Phase, Pushed, RemoteName,
    Rewrite, Session, Updates, parse,
};
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::marker::Markers;
use register_core::record;
use support::{Rng, check};

const CASES: u64 = 5000;
const MAX_SIZE: usize = 40;

/// One to `max` of the given characters.
fn word(rng: &mut Rng, alphabet: &[char], max: usize) -> String {
    let len = 1 + rng.below(max);
    (0..len).map(|_| *rng.pick(alphabet)).collect()
}

/// The number of digits of an ID in one of the two object formats.
fn format(rng: &mut Rng) -> usize {
    *rng.pick(&[40, 64])
}

fn commit(rng: &mut Rng, len: usize) -> CommitId {
    let digits: Vec<char> = "0123456789abcdef".chars().collect();
    let text: String = (0..len).map(|_| *rng.pick(&digits)).collect();
    CommitId::new(&text).unwrap()
}

fn path(rng: &mut Rng, size: usize) -> AbsolutePath {
    let odd = [
        'a',
        '/',
        '.',
        ' ',
        '"',
        '\\',
        '\n',
        '\u{1}',
        '\u{7f}',
        '\u{e9}',
        '\u{1f600}',
    ];
    AbsolutePath::new(&format!("/{}", word(rng, &odd, size))).unwrap()
}

fn native(rng: &mut Rng) -> String {
    word(rng, &['a', 'Z', '0', '.', '_', '-'], 128)
}

fn body(rng: &mut Rng, size: usize) -> Body {
    let at = Time::new(rng.next() % 100_000_000_000).unwrap();
    match rng.below(4) {
        0 => {
            let markers = (0..rng.below(4)).map(|_| {
                let name = (rng.below(2) == 0).then(|| native(rng));
                (word(rng, &['a', 'z', '0'], 32), name)
            });
            let markers: BTreeMap<_, _> = markers.collect();
            let len = format(rng);
            Body::Commit(Commit {
                at,
                commit: commit(rng, len),
                worktree: path(rng, size),
                markers: Markers::new(markers).unwrap(),
            })
        }
        1 => {
            let len = format(rng);
            let pairs = (0..1 + rng.below(size)).map(|_| (commit(rng, len), commit(rng, len)));
            let pairs = Pairs::new(pairs.collect()).unwrap();
            Body::Rewrite(Rewrite {
                at,
                worktree: path(rng, size),
                how: *rng.pick(&[record::Rewrite::Amend, record::Rewrite::Rebase]),
                pairs,
            })
        }
        2 => Body::Session(Session {
            at,
            session: SessionKey::new(&format!("codex:{}", native(rng))).unwrap(),
            phase: *rng.pick(&[Phase::Start, Phase::Stop, Phase::End]),
            transcript: path(rng, size),
            cwd: path(rng, size),
            also: Vec::new(),
            is_outside: rng.below(2) == 0,
        }),
        _ => Body::Pushed(Pushed {
            updates: if rng.below(2) == 0 {
                None
            } else {
                let mut ids: Vec<_> = (0..1 + rng.below(4))
                    .map(|_| commit(rng, 64).as_str().to_string())
                    .collect();
                ids.sort();
                ids.dedup();
                Some(Updates::new(ids).unwrap())
            },
            pusher: std::num::NonZeroU32::new(rng.below(10) as u32),
            at,
            remote: RemoteName::new(&word(rng, &['a', 'Z', '0', '_'], 64)).unwrap(),
        }),
    }
}

// REQ-CAPTURE-009
#[test]
fn an_event_is_read_back_as_it_was_written() {
    check(CASES, MAX_SIZE, body, |body| {
        let event = Event::new(body.clone()).unwrap();
        event.body() == body && parse(event.encode()) == Ok(Parsed::Known(event))
    });
}

// REQ-CAPTURE-009, REQ-NFR-008: a damaged file is refused, or is another event with exactly these bytes.
#[test]
fn damaged_bytes_are_never_read_as_something_they_do_not_say() {
    let generate = |rng: &mut Rng, size: usize| {
        let mut bytes = Event::new(body(rng, size)).unwrap().encode().to_vec();
        for _ in 0..1 + rng.below(3) {
            let at = rng.below(bytes.len());
            match rng.below(3) {
                0 => bytes[at] = (rng.next() >> 20) as u8,
                1 => drop(bytes.remove(at)),
                _ => bytes.insert(at, *rng.pick(b"\"{}[],:09az\\/")),
            }
        }
        bytes
    };
    check(CASES, MAX_SIZE, generate, |bytes| match parse(bytes) {
        Ok(Parsed::Known(event)) => event.encode() == bytes,
        Ok(Parsed::Newer) | Err(_) => true,
    });
}

// REQ-CAPTURE-009
#[test]
fn names_are_read_back_and_sort_like_their_numbers() {
    let number = |rng: &mut Rng, max: u64| (rng.next() >> rng.below(64)).min(max);
    let one = |rng: &mut Rng| {
        let time = number(rng, u64::MAX);
        let pid = number(rng, u32::MAX.into()) as u32;
        (time, pid, number(rng, 999_999) as u32)
    };
    let generate = |rng: &mut Rng, _| (one(rng), one(rng));
    check(CASES, MAX_SIZE, generate, |(a, b)| {
        let name = |(time, pid, n): (u64, u32, u32)| EventName::new(time, pid, n).unwrap();
        let (first, second) = (name(*a).to_string(), name(*b).to_string());
        first.as_bytes().cmp(second.as_bytes()) == a.cmp(b)
            && EventName::parse(&first) == Some(name(*a))
    });
}

// REQ-CAPTURE-004, REQ-PRIV-004 (D107): one event folds every workspace. If a drain was killed
// after its state write and the event comes back, it has the same effect.
// model: Workspaces.OnlyWholeEvents
#[test]
fn the_directories_of_a_hook_are_one_event() {
    use register_core::drain::SessionState;

    let make = |rng: &mut Rng, size| {
        let mut session = Session {
            at: Time::new(1).unwrap(),
            session: SessionKey::new("antigravity:one").unwrap(),
            phase: *rng.pick(&[Phase::Start, Phase::Stop]),
            transcript: path(rng, size),
            cwd: AbsolutePath::new("/0").unwrap(),
            also: Vec::new(),
            is_outside: rng.below(2) == 0,
        };
        let count = 1 + rng.below(7);
        for i in 1..=count {
            let text = format!("/{i}{}", path(rng, size).as_str());
            session.also.push(AbsolutePath::new(&text).unwrap());
        }
        session
    };
    check(CASES, MAX_SIZE, make, |session| {
        let file = Event::new(Body::Session(session.clone())).unwrap();
        let Ok(Parsed::Known(read)) = parse(file.encode()) else {
            return false;
        };
        let Body::Session(one) = read.body() else {
            return false;
        };
        let state = SessionState::fold(None, [one]).unwrap();
        let again = SessionState::fold(Some(state.clone()), [one]).unwrap();
        state == again
            && state.directories().eq(session.directories())
            && state.is_outside() == session.is_outside
    });
}
