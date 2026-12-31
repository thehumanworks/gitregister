//! What `repair` reads before it says that all is valid, and who waits meanwhile (REQ-INST-006, REQ-NFR-004).

use register_core::ids::SessionKey;

use super::*;
use crate::is_free;

/// Everything in one pack, so that there is nothing to pack.
fn in_one_pack(planted: Planted) -> Twice {
    let twice = Twice::new(planted, Second::Pack);
    git(&twice.planted.store, &["prune-packed"]);
    twice
}

/// The ID of the transcript of a session.
fn transcript_of(store: &str, session: &SessionKey) -> String {
    let name = session_ref(session.id().as_str()).unwrap();
    let inside = git(store, &["ls-tree", "-r", &name]);
    let line = inside.lines().find(|line| line.ends_with("/transcript"));
    let id = line.unwrap().split_whitespace().nth(2);
    id.unwrap().to_string()
}

/// How often this object was read before the lock was asked for, and how often after it.
fn reads_of(machine: &Disturbed, id: &str) -> (usize, usize) {
    let asked = machine.contents.iter().filter(|(_, ids)| ids.contains(id));
    let (before, after): (Vec<_>, Vec<_>) = asked.partition(|(locks, _)| *locks == 0);
    (before.len(), after.len())
}

// REQ-INST-006, DECISIONS D96 point 7: with nothing to pack no Git reads the pack for `repair`. The size of the damaged transcript is
// right, and still nobody is told that all is valid: `repair` reads what it says so of, and finds what `verify` finds.
#[test]
fn nothing_is_called_valid_that_was_not_read() {
    for program in gits() {
        for format in ["sha1", "sha256"] {
            let twice = in_one_pack(Planted::new(format));
            let planted = &twice.planted;
            let path = format!("{}.pack", twice.pack);
            let whole = fs::read(&path).unwrap();
            is_whole_after_one(planted, &program, format);
            let id = transcript_of(&planted.store, &session(1));
            let place = twice.objects.iter().position(|(one, _)| *one == id);
            twice.harm_in_pack(place.unwrap());
            for arguments in [&["repair"][..], &["repair", "--nothing-running"]] {
                let (ran, commands) = with_git(planted, &program, arguments);
                assert_eq!(ran.status, 2, "{}", ran.out);
                assert!(!commands.iter().any(|command| command.contains(" gc ")));
                // Both have the same transcript.
                assert_eq!(says(&ran, "sessions"), "2 sessions not valid");
                let start = format!("the pack {path:?} is damaged");
                assert!(remains(&ran).iter().any(|line| line.starts_with(&start)));
            }
            let checked = with_git(planted, &program, &["verify", "--full"]).0;
            assert_eq!(checked.status, 1, "{}", checked.out);
            put(&path, &whole);
            is_whole_after_one(planted, &program, format);
        }
    }
}

// REQ-INST-006: when the refs cannot be read, nothing is known of any session or capture, and no line says that they are in order.
#[test]
fn where_the_refs_cannot_be_read_no_session_is_called_valid() {
    let planted = Planted::new("sha1");
    let head = format!("{}/HEAD", planted.store);
    let whole = fs::read(&head).unwrap();
    for arguments in [&["repair"][..], &["repair", "--nothing-running"]] {
        put(&head, b"garbage\n");
        let ran = planted.fixture.run(arguments);
        assert_eq!(ran.status, 2, "{}", ran.out);
        let unread = "the refs of the store cannot be read";
        assert!(remains(&ran).iter().any(|line| line.starts_with(unread)));
        for step in ["captures", "sessions"] {
            let why = "not looked at, because the refs of the store cannot be read";
            assert_eq!(says(&ran, step), why, "{}", ran.out);
        }
        put(&head, &whole);
        let ran = planted.fixture.run(arguments);
        assert_eq!((ran.status, says(&ran, "sessions")), (0, "all valid"));
        assert_eq!(says(&ran, "captures"), "none was half done");
    }
}

// REQ-INST-006, DECISIONS D96 point 7: a transcript of which no command can read the content, because it is larger than an answer of Git
// may be, is there and has the right size. That does not make it valid.
#[test]
fn what_is_too_large_to_be_read_is_not_called_valid() {
    let planted = Planted::new("sha1");
    let text = vec![b' '; 256 * 1024 * 1024 - 1023];
    session_commit(&planted.store, &manifest(&session(3), 3, &text), &text);
    let ran = planted.fixture.run(&["repair"]);
    assert_eq!(ran.status, 2, "{}", ran.out);
    assert_eq!(says(&ran, "sessions"), "1 session not valid");
}

// REQ-INST-006, REQ-NFR-004: every transcript is read once, and before the lock is taken, so that no other command waits for that. With
// the lock only what came since is read.
#[test]
fn nobody_waits_while_the_transcripts_are_read() {
    let planted = Planted::new("sha1");
    let fixture = &planted.fixture;
    let first = transcript_of(&planted.store, &session(1));
    let mut machine = Disturbed::new(&fixture.code);
    let store = planted.store.clone();
    let text = b"{\"kind\":\"prompt\",\"text\":\"later\"}\n";
    machine.before_lock = Some(Box::new(move || {
        session_commit(&store, &manifest(&session(3), 3, text), text);
    }));
    let ran = run_on(&["repair"], &mut machine);
    assert_eq!((ran.status, says(&ran, "sessions")), (0, "all valid"));
    assert_eq!(reads_of(&machine, &first), (1, 0));
    let new = transcript_of(&planted.store, &session(3));
    let (before, after) = reads_of(&machine, &new);
    // Once for the look, and once because the capture had no entry in the ledger.
    assert_eq!((before, after), (0, 2), "{}", ran.out);
}

// REQ-INST-006, REQ-PRIV-002: a purge, a capture and a packing by others while `repair` reads without the lock, at every moment. What they
// took away is no loss, and what they brought is read.
// model: Store.RepairSaysInOrderOnlyWhenItIs
#[test]
fn what_others_do_while_repair_reads_is_no_loss() {
    let planted = Planted::new("sha1");
    let fixture = &planted.fixture;
    fixture.imported(EXAMPLE);
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let mut machine = Disturbed::new(&fixture.code);
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = calls.clone();
    let last = std::rc::Rc::new(std::cell::Cell::new(0));
    let (seen, at_lock) = (calls.clone(), last.clone());
    machine.before_each = Some(Box::new(move || counted.set(counted.get() + 1)));
    machine.before_lock = Some(Box::new(move || at_lock.set(seen.get())));
    assert_eq!(run_on(&["repair"], &mut machine).status, 0);
    drop(machine);
    assert!(last.get() > 5, "{}", last.get());
    for at in 1..=last.get() {
        copy(&start, &register);
        let mut machine = Disturbed::new(&fixture.code);
        let code = fixture.code.clone();
        let purges = move || {
            let mut other = Disturbed::new(&code);
            let key = crate::import::key();
            let ran = run_on(&["purge", key.as_str()], &mut other);
            assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
        };
        machine.before_call = Some((at, Box::new(purges)));
        let ran = run_on(&["repair"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{at}: {}", ran.out);
        assert_eq!(says(&ran, "sessions"), "all valid", "{at}");
        drop(machine);
        assert_eq!(planted.verify().status, 0, "{at}");

        copy(&start, &register);
        let mut machine = Disturbed::new(&fixture.code);
        let store = planted.store.clone();
        let captures = move || {
            let text = b"{\"kind\":\"prompt\",\"text\":\"meanwhile\"}\n";
            let commit = session_commit(&store, &manifest(&session(4), 4, text), text);
            git(&store, &["gc", "--quiet", "--prune=now"]);
            let id = git(
                &store,
                &["rev-parse", &format!("{}:snapshots", commit.as_str())],
            );
            assert!(!id.is_empty());
        };
        machine.before_call = Some((at, Box::new(captures)));
        let ran = run_on(&["repair"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{at}: {}", ran.out);
        assert_eq!(says(&ran, "sessions"), "all valid", "{at}");
        drop(machine);
        assert_eq!(planted.verify().status, 0, "{at}");
    }
}

// REQ-INST-003, REQ-NFR-004, REQ-PRIV-002: `doctor` reads everything too, and holds the lock of the store at no moment after it asked
// whether it is free. A purge at any moment is no damage to it either.
#[test]
fn doctor_reads_without_the_lock_and_beside_a_purge() {
    let twice = in_one_pack(Planted::new("sha1"));
    let planted = &twice.planted;
    let fixture = &planted.fixture;
    fixture.imported(EXAMPLE);
    let id = transcript_of(&planted.store, &session(1));
    let lock = format!("{}/lock", fixture.register());
    let machine_of = |code: &str| {
        let mut machine = Disturbed::new(code);
        machine.runs = true;
        machine
    };
    let mut machine = machine_of(&fixture.code);
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = calls.clone();
    machine.before_each = Some(Box::new(move || {
        counted.set(counted.get() + 1);
        assert!(is_free(&lock));
    }));
    let undisturbed = run_on(&["doctor"], &mut machine);
    let (before, after) = reads_of(&machine, &id);
    assert_eq!(before + after, 1);
    drop(machine);

    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let objects = crate::doctor::check(&undisturbed, "objects");
    assert_eq!(objects.0, "ok");
    for at in 1..=calls.get() {
        copy(&start, &register);
        let mut machine = machine_of(&fixture.code);
        let code = fixture.code.clone();
        machine.before_call = Some((
            at,
            Box::new(move || {
                let key = crate::import::key();
                let mut other = Disturbed::new(&code);
                assert_eq!(run_on(&["purge", key.as_str()], &mut other).status, 0);
            }),
        ));
        let ran = run_on(&["doctor"], &mut machine);
        assert_eq!(crate::doctor::check(&ran, "objects"), objects, "{at}");
    }
}

// REQ-NFR-004, REQ-NFR-005: what a person or an agent waits for reads no transcript.
#[test]
fn status_and_a_drain_read_no_transcript() {
    let planted = Planted::new("sha1");
    let fixture = &planted.fixture;
    let ids = [1, 2].map(|number| transcript_of(&planted.store, &session(number)));
    let mut status = Disturbed::new(&fixture.code);
    assert_eq!(run_on(&["status"], &mut status).status, 0);
    let mut drain = Disturbed::new(&fixture.code);
    fixture.stop(1, &claude(CLAUDE_ID), &fixture.place("p/s.jsonl", CLAUDE));
    fixture.drain_with(&mut drain);
    for machine in [status, drain] {
        for id in &ids {
            assert_eq!(reads_of(&machine, id), (0, 0));
        }
    }
}
