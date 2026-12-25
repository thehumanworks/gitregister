//! The reader of `push --porcelain`, and what became of a change. The lines are what Git 2.56.1 and 2.34.8 print
//! (`docs/plan/reports/M4-0-transport-spike.md`); the words in them are for a person, and decide nothing.

use std::collections::BTreeMap;

use register_core::sync::transport::{
    Answer, At, Change, Ending, Taken, ending, is_taken, moved_or_refused, read_push,
};

use super::{LEDGER, commit, ledger, session};

fn id(digit: char) -> String {
    digit.to_string().repeat(40)
}

/// What is read about the ref of a change in the only block.
fn read_of(change: &Change, line: &str) -> Option<Answer> {
    let output = format!("To file:///x\n{line}\nDone\n");
    let read = read_push(output.as_bytes(), std::slice::from_ref(change), &[]);
    let [at] = &read[..] else {
        panic!("one block");
    };
    assert_eq!(at.url, "file:///x");
    assert!(at.refs.keys().all(|name| name == change.name()));
    at.refs.get(change.name()).cloned()
}

/// The three kinds of changes: a ref that is new, one that is moved, and one that goes.
fn changes() -> [Change; 3] {
    [
        ledger(None, 'b'),
        ledger(Some('a'), 'b'),
        Change::delete(session('7'), commit('a')).unwrap(),
    ]
}

// REQ-SYNC-005: each flag means one thing, for the changes that it can be about.
#[test]
fn each_flag_has_its_meaning() {
    let [create, update, delete] = changes();
    let new = format!("{}^0", id('b'));
    let gone = session('7').as_str().to_string();
    let taken = Answer::Taken;
    let summary = "[new reference]".to_string();
    let no = |words: &str| Answer::NotTaken(Some(words.to_string()));
    for (line, of_create, of_update) in [
        (
            format!("*\t{new}:{LEDGER}\t[new reference]"),
            taken(Taken::Created),
            Answer::NotTaken(Some(summary)),
        ),
        (
            format!(" \t{new}:{LEDGER}\taaaaaaa..bbbbbbb"),
            no("aaaaaaa..bbbbbbb"),
            taken(Taken::Forwarded),
        ),
        (
            format!("+\t{new}:{LEDGER}\taaaaaaa...bbbbbbb (forced update)"),
            no("aaaaaaa...bbbbbbb (forced update)"),
            taken(Taken::Replaced),
        ),
        (
            format!("=\t{new}:{LEDGER}\t[up to date]"),
            taken(Taken::AlreadyThere),
            taken(Taken::AlreadyThere),
        ),
        // The lines of a ref that goes.
        (
            format!("-\t:{LEDGER}\t[deleted]"),
            no("[deleted]"),
            no("[deleted]"),
        ),
    ] {
        assert_eq!(read_of(&create, &line), Some(of_create), "{line}");
        assert_eq!(read_of(&update, &line), Some(of_update), "{line}");
        assert_eq!(read_of(&delete, &line), None);
    }
    let line = format!("-\t:{gone}\t[deleted]");
    assert_eq!(read_of(&delete, &line), Some(taken(Taken::Deleted)));
    // The words of both Gits, and some that none has.
    for words in [
        "[rejected] (fetch first)",
        "[rejected] (non-fast-forward)",
        "[rejected] (stale info)",
        "[remote rejected] (incorrect old value provided)",
        "[remote rejected] (reference already exists)",
        "[remote rejected] (reference does not exist)",
        "[remote rejected] (failed to update ref)",
        "[remote rejected] (pre-receive hook declined)",
        "[remote rejected] (deny updating a hidden ref)",
        "[new reference]",
        "a\tb",
        "",
    ] {
        for flag in ["!", "?", "", "**", "x", "  "] {
            for source in ["", "(delete)", &new] {
                let expected = Some(no(words));
                let line = format!("{flag}\t{source}:{LEDGER}\t{words}");
                assert_eq!(read_of(&update, &line), expected, "{line}");
                let line = format!("{flag}\t{source}:{gone}\t{words}");
                assert_eq!(read_of(&delete, &line), expected, "{line}");
            }
        }
    }
}

// REQ-SYNC-005, DECISIONS D51: a flag that says yes counts only on a line about what was asked.
#[test]
fn a_line_about_something_else_is_no_success() {
    let [create, update, delete] = changes();
    let (b, c) = (id('b'), id('c'));
    for (change, name) in [
        (&create, LEDGER),
        (&update, LEDGER),
        (&delete, session('7').as_str()),
    ] {
        let mut yes = 0;
        for flag in ["*", " ", "+", "-", "="] {
            for source in [
                "",
                "(delete)",
                &format!("{b}^0"),
                &b,
                &format!("{c}^0"),
                &format!("refs/heads/{b}"),
                "HEAD",
                "^0",
            ] {
                let line = format!("{flag}\t{source}:{name}\tx");
                let answer = read_of(change, &line).unwrap();
                let is_deletion = std::ptr::eq(change, &delete);
                let fits = match flag {
                    "*" => std::ptr::eq(change, &create),
                    "-" => is_deletion,
                    "=" => !is_deletion,
                    _ => std::ptr::eq(change, &update),
                };
                let own = if is_deletion { "" } else { &format!("{b}^0") };
                let is_yes = matches!(answer, Answer::Taken(_));
                assert_eq!(is_yes, fits && source == own, "{change:?} {line}");
                yes += usize::from(is_yes);
            }
        }
        // `*` and `=`; ` `, `+` and `=`; `-`.
        let expected = [(&create, 2), (&update, 3), (&delete, 1)];
        let expected = expected.iter().find(|(one, _)| std::ptr::eq(*one, change));
        assert_eq!(yes, expected.unwrap().1);
    }
}

// REQ-NFR-008
#[test]
fn a_line_that_is_not_whole_is_no_result() {
    let new = format!("{}^0", id('b'));
    let change = ledger(None, 'b');
    let all = [change.clone()];
    for line in [
        format!("*\t{new}:{LEDGER}"),
        format!("*\t{new} {LEDGER}\t[new reference]"),
        format!("*{new}:{LEDGER}\t[new reference]"),
        format!("*\t{new}:refs/heads/{LEDGER}\t[new reference]"),
        format!("*\t{new}:{LEDGER}/x\t[new reference]"),
        format!("*\t{new}:x:{LEDGER}\t[new reference]"),
        // Another ref of the register, which nobody asked for.
        format!("*\t{new}:{}\t[new reference]", session('7').as_str()),
        "Everything up-to-date".to_string(),
        String::new(),
    ] {
        assert_eq!(read_of(&change, &line), None, "{line}");
    }
    let whole = format!("To x\n*\t{new}:{LEDGER}\t[new reference]\n");
    for end in 0..whole.len() {
        let read = read_push(&whole.as_bytes()[..end], &all, &[]);
        assert!(read.iter().all(|at| at.refs.is_empty()), "{end}");
    }
    assert_eq!(read_push(whole.as_bytes(), &all, &[])[0].refs.len(), 1);
    // Without a URL a line belongs to nothing.
    assert_eq!(read_push(&whole.as_bytes()[5..], &all, &[]), []);
    assert_eq!(read_push(b"Done\n", &all, &[]), []);
}

// REQ-SYNC-005: words that are not UTF-8 stay readable.
#[test]
fn the_words_of_a_remote_can_be_anything() {
    let mut output = format!("To \x1b\n!\t{}:{LEDGER}\t", id('b')).into_bytes();
    output.extend_from_slice(b"\xff\x1b\n");
    let at = &read_push(&output, &[ledger(None, 'b')], &[])[0];
    assert_eq!(at.url, "\x1b");
    let words = at.refs.values().next();
    assert_eq!(
        words,
        Some(&Answer::NotTaken(Some("\u{fffd}\x1b".to_string())))
    );
}

fn at(url: &str, answers: &[(&Change, Answer)]) -> At {
    let refs = answers
        .iter()
        .map(|(change, answer)| (change.name().clone(), answer.clone()));
    At {
        url: url.to_string(),
        refs: BTreeMap::from_iter(refs),
    }
}

fn no() -> Answer {
    Answer::NotTaken(None)
}

// REQ-SYNC-005: every URL and every ref has its own result.
#[test]
fn each_url_has_its_own_block() {
    let (a, b) = (id('a'), id('b'));
    let s = session('7').as_str().to_string();
    let output = format!(
        "To one\n \t{b}^0:{LEDGER}\ta..b\n*\t{a}^0:{s}\t[new reference]\nDone\nTo two\n!\t{b}^0:{LEDGER}\t[remote rejected] (x)\n*\t{a}^0:{s}\t[new reference]\nDone\n"
    );
    let (one, two) = (
        ledger(Some('a'), 'b'),
        Change::write(session('7'), commit('a'), None),
    );
    let read = read_push(output.as_bytes(), &[two.clone(), one.clone()], &[]);
    let created = Answer::Taken(Taken::Created);
    assert_eq!(
        read,
        [
            at(
                "one",
                &[
                    (&one, Answer::Taken(Taken::Forwarded)),
                    (&two, created.clone())
                ]
            ),
            at(
                "two",
                &[
                    (
                        &one,
                        Answer::NotTaken(Some("[remote rejected] (x)".to_string()))
                    ),
                    (&two, created)
                ]
            ),
        ]
    );
    assert!(!is_taken(&one, &read, 2));
    assert!(is_taken(&two, &read, 2));
}

// REQ-SYNC-005: a push that did nothing ends with 0 as well, so what Git does not say was not done.
#[test]
fn a_change_is_taken_when_every_url_says_so() {
    let change = ledger(Some('a'), 'b');
    let other = Change::write(session('7'), commit('b'), None);
    let yes = || at("x", &[(&change, Answer::Taken(Taken::Forwarded))]);
    let refused = || at("x", &[(&change, no())]);
    for (report, urls, expected) in [
        (vec![yes()], 1, true),
        (vec![yes(), yes()], 2, true),
        (vec![], 1, false),
        (vec![], 0, false),
        (vec![yes()], 2, false),
        (vec![yes(), yes()], 1, false),
        (vec![refused()], 1, false),
        (vec![yes(), refused()], 2, false),
        (vec![refused(), yes()], 2, false),
        (vec![at("x", &[])], 1, false),
        (
            vec![at("x", &[(&other, Answer::Taken(Taken::Created))])],
            1,
            false,
        ),
    ] {
        assert_eq!(
            is_taken(&change, &report, urls),
            expected,
            "{report:?} {urls}"
        );
    }
    // Two lines about one ref are one too many; the one that says no counts.
    let (b, name) = (id('b'), LEDGER);
    for (flags, expected) in [
        ([" ", "!"], false),
        (["!", " "], false),
        ([" ", "-"], false),
        ([" ", " "], true),
    ] {
        let [one, two] = flags.map(|flag| format!("{flag}\t{b}^0:{name}\tx\n"));
        let output = format!("To x\n{one}{two}");
        let read = read_push(output.as_bytes(), std::slice::from_ref(&change), &[]);
        assert_eq!(is_taken(&change, &read, 1), expected, "{flags:?}");
    }
}

// REQ-SYNC-005
#[test]
fn moved_or_refused_is_what_the_remote_has_now() {
    let (a, b) = (commit('a'), commit('b'));
    for (expected, now, ending) in [
        (Some(&a), Some(&a), Ending::Refused),
        (Some(&a), Some(&b), Ending::Moved),
        (Some(&a), None, Ending::Moved),
        (None, None, Ending::Refused),
        (None, Some(&a), Ending::Moved),
    ] {
        assert_eq!(moved_or_refused(expected, now), ending);
    }
}

// REQ-SYNC-005: a look goes to one URL alone. When it took the change and another did not, nothing moved.
#[test]
fn our_own_change_is_not_a_move() {
    let (a, b, c) = (commit('a'), commit('b'), commit('c'));
    let change = ledger(Some('a'), 'b');
    let gone = Change::delete(session('7'), commit('a')).unwrap();
    let took = |change: &Change| at("x", &[(change, Answer::Taken(Taken::Forwarded))]);
    let refused = |change: &Change| at("y", &[(change, no())]);
    for (change, report, now, expected) in [
        (
            &change,
            vec![took(&change), refused(&change)],
            Some(&b),
            Ending::Refused,
        ),
        (&change, vec![took(&change)], Some(&b), Ending::Refused),
        (
            &change,
            vec![took(&change), refused(&change)],
            Some(&c),
            Ending::Moved,
        ),
        (
            &change,
            vec![refused(&change), took(&change)],
            Some(&a),
            Ending::Refused,
        ),
        // Somebody else made the same change.
        (&change, vec![refused(&change)], Some(&b), Ending::Moved),
        (&change, vec![refused(&change)], Some(&a), Ending::Refused),
        (&change, vec![], None, Ending::Moved),
        (
            &gone,
            vec![took(&gone), refused(&gone)],
            None,
            Ending::Refused,
        ),
        (&gone, vec![refused(&gone)], None, Ending::Moved),
        (&gone, vec![refused(&gone)], Some(&a), Ending::Refused),
    ] {
        assert_eq!(
            ending(change, &report, now),
            expected,
            "{change:?} {report:?} {now:?}"
        );
    }
}
