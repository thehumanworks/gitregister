//! The sharing state of a session.

use register_core::sync::{FileError, Parsed, Sharing, State, StateFile, States, effective};

use crate::world::*;

const SHARED: Sharing = Sharing::Default { shared: true };
const NOT_SHARED: Sharing = Sharing::Default { shared: false };

fn states(states: &[(&str, State)]) -> States {
    let id = |session: &str| key(session).id().clone();
    states
        .iter()
        .map(|(session, state)| (id(session), *state))
        .collect()
}

// REQ-PRIV-004
#[test]
fn a_state_file_reads_back() {
    for (state, word) in [(State::Never, "never"), (State::Allow, "allow")] {
        let file = StateFile { at: time(9), state };
        let bytes = file.encode().unwrap();
        let text = format!(r#"{{"at":9,"state":"{word}","t":"sharing","v":1}}"#);
        assert_eq!(std::str::from_utf8(&bytes), Ok(&*text));
        assert_eq!(StateFile::parse(&bytes), Ok(Parsed::Known(file)));
        assert_eq!(StateFile::state_in(&bytes), state);
    }
}

// REQ-PRIV-004, REQ-NFR-007
#[test]
fn a_state_file_that_cannot_be_read_keeps_the_session_private() {
    let bad = |key| Err(FileError::BadField(key));
    let rows = [
        (
            r#"{"state":"allow","t":"sharing","v":2}"#,
            Ok(Parsed::Newer),
        ),
        (
            r#"{"at":9,"state":"allow","t":"sharing-of-teams","v":1}"#,
            Ok(Parsed::Newer),
        ),
        (
            r#"{"at":9,"state":"always","t":"sharing","v":1}"#,
            bad("state"),
        ),
        (r#"{"at":9,"t":"sharing","v":1}"#, bad("state")),
        (r#"{"state":"allow","t":"sharing","v":1}"#, bad("at")),
        (r#"{"at":9,"state":"allow","v":1}"#, bad("t")),
        (
            r#"{"at":9,"more":1,"state":"allow","t":"sharing","v":1}"#,
            Err(FileError::NotExact),
        ),
    ];
    for (text, expected) in rows {
        assert_eq!(StateFile::parse(text.as_bytes()), expected, "{text}");
        assert_eq!(StateFile::state_in(text.as_bytes()), State::Never, "{text}");
    }
    assert_eq!(StateFile::state_in(b""), State::Never);
}

// REQ-PRIV-004
#[test]
fn the_nearest_state_counts() {
    let ledger = ledger([
        &entry(ROOT, 1),
        &Entry::new(SUB, 2).under(ROOT).record(),
        &Entry::new(DEEP, 3).under(SUB).record(),
    ]);
    use State::{Allow, Never};
    /// What is set, and what follows for each of the three.
    type Row<'a> = (&'a [(&'a str, State)], [Sharing; 3]);
    let rows: &[Row<'_>] = &[
        (&[], [SHARED; 3]),
        (&[(ROOT, Never)], [Sharing::Never; 3]),
        (&[(ROOT, Allow)], [Sharing::Allow; 3]),
        (&[(SUB, Never)], [SHARED, Sharing::Never, Sharing::Never]),
        (&[(DEEP, Never)], [SHARED, SHARED, Sharing::Never]),
        (
            &[(ROOT, Never), (SUB, Allow)],
            [Sharing::Never, Sharing::Allow, Sharing::Allow],
        ),
        (
            &[(ROOT, Allow), (SUB, Never)],
            [Sharing::Allow, Sharing::Never, Sharing::Never],
        ),
        (
            &[(ROOT, Never), (DEEP, Allow)],
            [Sharing::Never, Sharing::Never, Sharing::Allow],
        ),
        (&[(OTHER, Never)], [SHARED; 3]),
    ];
    for (set, expected) in rows {
        let states = states(set);
        let seen = [ROOT, SUB, DEEP].map(|session| effective(&key(session), &ledger, &states));
        assert_eq!(seen, *expected, "{set:?}");
    }
}

// REQ-PRIV-004
#[test]
fn a_session_without_entries_has_its_own_state_or_is_shared() {
    let ledger = ledger([&link('a', ROOT)]);
    let of = |set: &[(&str, State)]| effective(&key(ROOT), &ledger, &states(set));
    assert_eq!(of(&[]), SHARED);
    assert_eq!(of(&[(ROOT, State::Never)]), Sharing::Never);
}

// REQ-PRIV-004
#[test]
fn any_entry_makes_a_session_mixed_and_what_it_started() {
    let mixed = Entry::new(ROOT, 1).mixed().record();
    let later = Entry::new(ROOT, 2).replacing(1).record();
    let sub = Entry::new(SUB, 3).under(ROOT).record();
    let deep = Entry::new(DEEP, 4).under(SUB).record();
    let ledger = ledger([&mixed, &later, &sub, &deep]);
    let of = |session, set: &[(&str, State)]| effective(&key(session), &ledger, &states(set));
    for session in [ROOT, SUB, DEEP] {
        assert_eq!(of(session, &[]), NOT_SHARED);
        assert_eq!(of(session, &[(ROOT, State::Allow)]), Sharing::Allow);
    }
    assert_eq!(of(DEEP, &[(SUB, State::Allow)]), Sharing::Allow);
}

// REQ-PRIV-004
#[test]
fn a_mixed_sub_session_does_not_hold_back_its_root() {
    let ledger = ledger([
        &entry(ROOT, 1),
        &Entry::new(SUB, 2).under(ROOT).mixed().record(),
    ]);
    assert_eq!(effective(&key(ROOT), &ledger, &States::new()), SHARED);
    assert_eq!(effective(&key(SUB), &ledger, &States::new()), NOT_SHARED);
}
