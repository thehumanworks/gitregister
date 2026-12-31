//! Drains start inside one another at a chosen machine call or run one after the other.
//! Killing at a call means resuming from the image before that call. Nothing later can affect it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use register_core::drain::{Parsed, SessionState};
use register_core::event::{Body, Event, Phase, Session};
use register_host::Host;
use register_host::fake::FakeHost;

use super::super::{NOW, spoke};
use super::{CLAUDE_ID, HOUR, claude, name};
use crate::machines::{Writes, fake, layout, printed};

/// Independent choices of arrival, death and sleep for up to three commands.
#[derive(Clone, Copy)]
struct Schedule {
    arrived: u64,
    killed: Option<u64>,
    sleep: u64,
}

fn plan(mut seed: u64) -> Vec<Schedule> {
    let mut draw = |limit: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 32) % limit
    };
    (0..2 + draw(2))
        .map(|_| Schedule {
            arrived: draw(70),
            killed: (draw(2) == 0).then(|| draw(65)),
            sleep: match draw(3) {
                0 => 0,
                1 => HOUR,
                _ => HOUR + 1,
            },
        })
        .collect()
}

fn path(number: u64) -> String {
    format!("{}/events/{}", layout().register(), name(number))
}

/// All events name the same session. Only the union of their working directories can account for them.
fn event(number: u64) -> Session {
    let cwd = format!("/code/d{number}");
    let body = spoke(
        &cwd,
        NOW + number,
        Phase::Start,
        &claude(CLAUDE_ID),
        "/transcript",
    );
    let Body::Session(session) = body else {
        unreachable!()
    };
    session
}

fn known(host: &FakeHost) -> Option<SessionState> {
    let key = claude(CLAUDE_ID);
    let id = key.id();
    let here = format!("{}/state/sessions/{}", layout().register(), id.as_str());
    let bytes = host.file(&here)?;
    let Parsed::Known(state) = SessionState::parse(bytes).unwrap() else {
        unreachable!()
    };
    Some(state)
}

/// A writer killed after the replacement but before removal has done both. The reverse loses the event.
fn check(host: &FakeHost, count: u64, seed: u64) {
    let state = known(host);
    for number in 0..count {
        if host.file(&path(number)).is_some() {
            continue;
        }
        let cwd = event(number).cwd;
        assert!(
            state
                .as_ref()
                .is_some_and(|s| s.directories().any(|d| d == &cwd)),
            "seed {seed}, event {number} missing: {state:?}"
        );
    }
}

fn drain(host: &mut FakeHost, mut rest: Vec<Schedule>, count: u64, seed: u64) {
    let next = rest.pop();
    if let Some(next) = next {
        host.now += next.sleep;
        let coming = Event::new(Body::Session(event(count))).unwrap();
        host.write_file_atomic(&path(count), coming.encode())
            .unwrap();
    }
    let count = if next.is_some() { count + 1 } else { count };
    let mut machine = fake(std::mem::take(host), Ok(layout()));
    machine.without_locks = true;
    machine.writes = Writes::Kept;
    machine.instead = vec![
        ("config", printed("").unwrap()),
        ("for-each-ref", printed("").unwrap()),
    ];

    let after = Rc::new(RefCell::new(None));
    let entered = Rc::new(Cell::new(false));
    if let Some(next) = next {
        let kept = Rc::clone(&after);
        let nested = Rc::clone(&entered);
        let mut inside = rest.clone();
        let mut call = 0;
        machine.before_call = Some(Box::new(move |host, _| {
            if kept.borrow().is_some() {
                return;
            }
            if next.killed == Some(call) {
                kept.replace(Some(host.clone()));
                return;
            }
            if !inside.is_empty() && next.arrived == call {
                nested.set(true);
                drain(host, std::mem::take(&mut inside), count, seed);
            }
            call += 1;
        }));
    }
    let ran = crate::run_on(&["drain"], &mut machine);
    assert_eq!(ran.status, 0, "seed {seed}: {ran:?}");
    *host = after.take().unwrap_or(machine.host);
    let total = count + if entered.get() { rest.len() as u64 } else { 0 };
    check(host, total, seed);
    if !entered.get() && !rest.is_empty() {
        drain(host, rest, count, seed);
    }
}

pub fn run(seed: u64) {
    let mut host = FakeHost::new();
    host.now = 1_800_000_000_000_000_000;
    host.write_file_atomic(
        &format!("{}/HEAD", layout().store()),
        b"ref: refs/heads/main\n",
    )
    .unwrap();
    let schedule = plan(seed);
    let count = schedule.len() as u64;
    drain(&mut host, schedule, 0, seed);
    host.now += HOUR + 1;
    drain(&mut host, Vec::new(), count, seed);
    let events: Vec<_> = (0..count).map(event).collect();
    assert_eq!(
        known(&host),
        SessionState::fold(None, &events),
        "seed {seed}"
    );
    for n in 0..count {
        assert_eq!(host.file(&path(n)), None, "seed {seed}, waiting {n}");
    }
}
