//! The evidence `env:<provider>`, and the families that the marker goes to.

use register_core::link::{Call, Observer, decide};

use crate::case::{CLAUDE, Case, SHOWN, call, edit, key, say, time, words};

const ONE: &str = "claude-code:one";
const TWO: &str = "claude-code:two";
const ENV: &str = "agent env:claude-code";
const BOTH: &str = "agent env:claude-code tool-commit";
const NOT_ROOT: &str = "NotRunning NotRoot NoEdit";
/// A file here that the commit did not change.
const OTHER: &str = "/work/project/notes.md";

fn case<'a>() -> Case<'a> {
    Case::new().marker(CLAUDE)
}

fn sub(number: usize) -> String {
    format!("claude-code:one.{number}")
}

/// Two calls that show the session at work at the time of the commit.
fn around<'a>() -> [Call<'a>; 2] {
    [call(90, 91, "ls"), call(109, 110, "ls")]
}

// REQ-LINK-007: without a marker a session at work has nothing to do with the commit.
#[test]
fn the_marker_is_of_the_session_s_provider() {
    let at_work = |case: Case<'static>| case.session(ONE, &[], &around()).of(ONE);
    let no_marker = "NotRunning NoMarker NoEdit";
    assert_eq!(at_work(case()), ENV);
    assert_eq!(at_work(Case::new()), no_marker);
    assert_eq!(at_work(Case::new().marker("codex")), no_marker);
    assert_eq!(at_work(case().marker("codex")), ENV);
}

// REQ-LINK-006: the marker beside `tool-commit`, and of another provider than the session that committed.
#[test]
fn a_session_that_committed_has_the_marker_of_its_own_provider() {
    let commit = [call(90, 110, "git commit")];
    assert_eq!(case().session(ONE, &[], &commit).of(ONE), BOTH);
    let codex = case().session("codex:one", &[], &commit);
    assert_eq!(codex.of("codex:one"), "agent tool-commit");
}

// REQ-LINK-007: a session works in the worktree between its first and its last entry there, ends included.
#[test]
fn a_session_works_here_from_its_first_to_its_last_entry() {
    let cases = [
        (90, 110, true),
        (100, 110, true),
        (90, 100, true),
        (100, 100, true),
        (101, 110, false),
        (90, 99, false),
    ];
    for (first, last, is_working) in cases {
        let or = |no: &'static str| if is_working { ENV } else { no };
        let edits = [edit(first, OTHER), edit(last, OTHER)];
        let turned = [edits[1], edits[0]];
        for edits in [edits, turned] {
            let case = case().session(ONE, &edits, &[]);
            assert_eq!(
                case.of(ONE),
                or("NoCall NotWorking OtherFiles"),
                "{first} {last}"
            );
        }
        // A call is there from its start to its end.
        let case = case().session(ONE, &[], &[call(first, last, "make")]);
        assert_eq!(
            case.of(ONE),
            or("NotRunning NotWorking NoEdit"),
            "{first} {last}"
        );
    }
    // An edit and a call make one interval.
    let mixed = case().session(ONE, &[edit(110, OTHER)], &[call(80, 81, "ls")]);
    assert_eq!(mixed.of(ONE), ENV);
}

// REQ-LINK-007: entries elsewhere, without a directory or without a time do not show a session here.
#[test]
fn only_entries_in_this_worktree_show_a_session_at_work_here() {
    let not_working = "NotRunning NotWorking NoEdit";
    let [before, after] = around();
    for cwd in [Some("/work/side"), None] {
        let calls = [before, Call { cwd, ..after }];
        assert_eq!(case().session(ONE, &[], &calls).of(ONE), not_working);
    }
    let edits = [edit(90, OTHER), edit(110, "/work/side/notes.md")];
    let away = case().session(ONE, &edits, &[]);
    assert_eq!(away.of(ONE), "NoCall NotWorking OtherFiles");
    let timeless = Call {
        start: None,
        end: None,
        ..after
    };
    let calls = [before, timeless];
    assert_eq!(case().session(ONE, &[], &calls).of(ONE), not_working);
    let idle = case().session(ONE, &[], &[]);
    assert_eq!(idle.of(ONE), "NoCall NotWorking NoEdit");
    // A call that has not ended is there until the last time of the transcript.
    let open = Call {
        end: None,
        ..before
    };
    let mut case = case().session(ONE, &[], &[open]);
    for (last, expected) in [(100, ENV), (99, not_working)] {
        case.sessions.get_mut(&key(ONE)).unwrap().last = Some(time(last));
        assert_eq!(case.of(ONE), expected);
    }
}

// REQ-LINK-007, REQ-LINK-008: a long command without `git`, the marker, and two sessions of the provider.
#[test]
fn two_families_at_work_leave_the_marker_to_nobody() {
    let test = [call(10, 1000, "cargo test")];
    let nobody = "NotGit SeveralFamilies NoEdit";
    let one = || case().session(ONE, &[], &test);
    let two = one().session(TWO, &[], &test);
    assert_eq!([two.of(ONE), two.of(TWO)], [nobody; 2]);
    // Alone it has the marker. So it does beside one that is done, and beside one of another provider.
    assert_eq!(one().of(ONE), ENV);
    let done = one().session(TWO, &[], &[call(10, 99, "ls")]);
    assert_eq!(done.of(ONE), ENV);
    assert_eq!(done.of(TWO), "NotRunning NotWorking NoEdit");
    let other = one().session("codex:two", &[], &test);
    assert_eq!(other.of(ONE), ENV);
    assert_eq!(other.of("codex:two"), "NotGit NoMarker NoEdit");
}

// REQ-LINK-008: two sessions with a Git command and no commit ID. The marker cannot tell them apart either.
#[test]
fn the_marker_does_not_settle_who_committed() {
    let commit = [call(90, 110, "git commit")];
    let one = || case().session(ONE, &[], &commit);
    let two = one().session(TWO, &[], &commit);
    let nobody = "SeveralSessions SeveralFamilies NoEdit";
    assert_eq!([two.of(ONE), two.of(TWO)], [nobody; 2]);
    // When the other one is of another provider, it can.
    let other = one().session("codex:two", &[], &commit);
    assert_eq!(other.of(ONE), ENV);
    // Beside a session of its own provider that committed, the other one has nothing.
    let shown = Call {
        output: Some(words(SHOWN)),
        ..commit[0]
    };
    let two = case()
        .session(ONE, &[], &[shown])
        .session(TWO, &[], &around());
    assert_eq!(two.of(ONE), BOTH);
    assert_eq!(two.of(TWO), "NotRunning SeveralFamilies NoEdit");
}

// REQ-CAPTURE-010, REQ-LINK-008: the commit is that of the sub-agent whose transcript has it.
#[test]
fn a_sub_session_that_committed_has_the_evidence_and_its_root_has_none() {
    let edits = [edit(90, "/work/project/src/a.rs")];
    let family = case()
        .session(ONE, &[], &around())
        .session(&sub(1), &edits, &[call(95, 105, "git commit")])
        .started(ONE, &sub(1))
        .session(&sub(2), &edits, &[])
        .started(ONE, &sub(2));
    assert_eq!(
        family.of(&sub(1)),
        "agent env:claude-code files:1 tool-commit"
    );
    assert_eq!(family.of(ONE), "NotRunning ToolCommitInFamily NoEdit");
    assert_eq!(family.of(&sub(2)), "assisted files:1");
}

// REQ-CAPTURE-010: a root that committed itself, beside its sub-sessions.
#[test]
fn a_root_that_committed_has_the_evidence() {
    let family = case()
        .session(ONE, &[], &[call(95, 105, "git commit")])
        .session(&sub(1), &[], &around())
        .started(ONE, &sub(1));
    assert_eq!(family.of(ONE), BOTH);
    assert_eq!(family.of(&sub(1)), NOT_ROOT);
}

// REQ-CAPTURE-010: the marker alone goes to the root of the family, also when only a sub-session was at work here.
#[test]
fn the_marker_goes_to_the_root() {
    let [one, two, three] = [1, 2, 3].map(sub);
    let commit = call(90, 110, "git commit");
    let family = case()
        .session(ONE, &[], &[])
        .session(&one, &[], &around())
        .started(ONE, &one)
        .session(&two, &[], &around())
        .started(ONE, &two)
        // One of the third generation, whose Git command does not count because the last session has one too.
        .session(&three, &[], &[commit])
        .started(&two, &three)
        .session("codex:one", &[], &[commit]);
    assert_eq!(family.of(ONE), ENV);
    assert_eq!([family.of(&one), family.of(&two)], [NOT_ROOT; 2]);
    assert_eq!(family.of(&three), "SeveralSessions NotRoot NoEdit");
    // A second family of the provider, of which only a sub-session is at work.
    let families = family
        .session(TWO, &[], &[])
        .session("claude-code:two.1", &[], &around())
        .started(TWO, "claude-code:two.1");
    let nobody = "NoCall SeveralFamilies NoEdit";
    assert_eq!([families.of(ONE), families.of(TWO)], [nobody; 2]);
}

// REQ-LINK-008: `tool-commit` of one provider does not take the marker of another away.
#[test]
fn the_marker_looks_only_at_its_own_family() {
    let two = case().session(ONE, &[], &around()).session(
        "codex:two",
        &[],
        &[call(90, 110, "git commit")],
    );
    assert_eq!(two.of(ONE), ENV);
    assert_eq!(two.of("codex:two"), "agent tool-commit");
}

// REQ-CAPTURE-010 (FORMATS section 3.3)
#[test]
fn a_session_whose_parent_is_not_known_is_a_root() {
    let orphan = case()
        .session(&sub(1), &[], &around())
        .started(ONE, &sub(1));
    assert_eq!(orphan.of(&sub(1)), ENV);
    // Two children of a session that is not known are two families, and those of one that is known are one.
    let orphans = orphan
        .session(&sub(2), &[], &around())
        .started(ONE, &sub(2));
    assert_eq!(orphans.of(&sub(1)), "NotRunning SeveralFamilies NoEdit");
    assert_eq!(orphans.session(ONE, &[], &[]).of(ONE), ENV);
    // A parent of another program is a false one.
    let odd = case()
        .session("codex:one", &[], &[])
        .session(ONE, &[], &around())
        .started("codex:one", ONE);
    assert_eq!(odd.of(ONE), ENV);
}

// REQ-CAPTURE-010 (FORMATS section 3.3): a circle splits a family and joins none.
#[test]
fn every_session_of_a_circle_is_its_own_root() {
    let myself = case().session(ONE, &[], &around()).started(ONE, ONE);
    assert_eq!(myself.of(ONE), ENV);

    let circle = |calls: &[Call<'static>]| {
        case()
            .session(ONE, &[], &around())
            .started(TWO, ONE)
            .session(TWO, &[], calls)
            .started(ONE, TWO)
    };
    let several = "NotRunning SeveralFamilies NoEdit";
    let both = circle(&around());
    assert_eq!([both.of(ONE), both.of(TWO)], [several; 2]);
    let one = circle(&[]);
    assert_eq!(
        [one.of(ONE), one.of(TWO)],
        [ENV, "NoCall NotWorking NoEdit"]
    );
    // A sub-session under a member of the circle.
    let under = one.session(&sub(1), &[], &around()).started(ONE, &sub(1));
    assert_eq!([under.of(ONE), under.of(&sub(1))], [several; 2]);
}

// REQ-CAPTURE-010 (FORMATS section 3.3): 16 steps lead to the root; the 17th makes a session its own root.
#[test]
fn a_family_is_at_most_16_steps_deep() {
    for (steps, root, last) in [
        (15, ENV, NOT_ROOT),
        (16, ENV, NOT_ROOT),
        (17, "NoCall NotWorking NoEdit", ENV),
        (18, "NoCall NotWorking NoEdit", ENV),
    ] {
        let mut chain = case().session(&sub(0), &[], &[]);
        for step in 1..=steps {
            let calls = if step == steps { &around()[..] } else { &[] };
            chain = chain
                .session(&sub(step), &[], calls)
                .started(&sub(step - 1), &sub(step));
        }
        assert_eq!(chain.of(&sub(0)), root, "{steps}");
        assert_eq!(chain.of(&sub(steps)), last, "{steps}");
    }
}

// REQ-LINK-008 (DECISIONS D33): a marker with a name settles what the families cannot.
#[test]
fn the_marker_goes_to_the_session_that_it_names() {
    let other_named = "NotRunning OtherSessionNamed NoEdit";
    let named = |native| Case::new().marker_of(CLAUDE, native);
    // Two families at work, of which a marker without a name is nobody's.
    let two = |case: Case<'static>| {
        let case = case.session(ONE, &[], &around());
        case.session(TWO, &[], &around())
    };
    let first = two(named("one"));
    assert_eq!([first.of(ONE), first.of(TWO)], [ENV, other_named]);
    let second = two(named("two"));
    assert_eq!([second.of(ONE), second.of(TWO)], [other_named, ENV]);

    // One family: the root, and a sub-session, whose root then has nothing.
    let family = |case: Case<'static>| {
        case.session(ONE, &[], &around())
            .session(&sub(1), &[], &around())
            .started(ONE, &sub(1))
    };
    let root = family(named("one"));
    assert_eq!([root.of(ONE), root.of(&sub(1))], [ENV, other_named]);
    let child = family(named("one.1"));
    assert_eq!([child.of(ONE), child.of(&sub(1))], [other_named, ENV]);

    // The name is enough: nothing else has to show the session in the worktree.
    let idle = named("one").session(ONE, &[], &[]);
    assert_eq!(idle.of(ONE), ENV);
}

// REQ-LINK-006 (DECISIONS D33): `tool-commit` and `files` do not depend on the name, nor the name on them.
#[test]
fn a_name_leaves_the_other_evidence_as_it_is() {
    let commit = [call(90, 110, "git commit")];
    let edits = [edit(90, "/work/project/src/a.rs")];
    let named = || Case::new().marker_of(CLAUDE, "one");
    let other = named()
        .session(ONE, &[], &around())
        .session(TWO, &edits, &commit);
    assert_eq!(other.of(ONE), ENV);
    assert_eq!(other.of(TWO), "agent files:1 tool-commit");
    let itself = named().session(ONE, &edits, &commit);
    assert_eq!(itself.of(ONE), "agent env:claude-code files:1 tool-commit");
    // `tool-commit` in its own family does not take the marker away.
    let family = named()
        .session(ONE, &[], &around())
        .session(&sub(1), &[], &commit)
        .started(ONE, &sub(1));
    assert_eq!(family.of(ONE), ENV);
    assert_eq!(family.of(&sub(1)), "agent tool-commit");
    let files = named()
        .session(ONE, &[], &[])
        .session(TWO, &edits, &around());
    assert_eq!(files.of(TWO), "assisted files:1");
}

// REQ-LINK-008 (DECISIONS D33): the name of a session that is not given is no name.
#[test]
fn a_name_that_is_not_known_decides_nothing() {
    // One that no session has, one that only a session of another provider has, and two that no session can have.
    for native in ["three", "other", "", "codex:other"] {
        let one = Case::new()
            .marker_of(CLAUDE, native)
            .session("codex:other", &[], &around())
            .session(ONE, &[], &[])
            .session(&sub(1), &[], &around())
            .started(ONE, &sub(1));
        assert_eq!([one.of(ONE), one.of(&sub(1))], [ENV, NOT_ROOT], "{native}");
        assert_eq!(one.of("codex:other"), "NotRunning NoMarker NoEdit");
        let two = one.session(TWO, &[], &around());
        assert_eq!(two.of(ONE), "NoCall SeveralFamilies NoEdit", "{native}");
        assert_eq!(two.of(TWO), "NotRunning SeveralFamilies NoEdit", "{native}");
    }
    // The marker of each provider names a session of its own.
    let both = Case::new()
        .marker_of(CLAUDE, "one")
        .marker_of("codex", "one")
        .session("codex:one", &[], &[])
        .session(ONE, &[], &[]);
    assert_eq!(
        [both.of(ONE), both.of("codex:one")],
        [ENV, "agent env:codex"]
    );
}

// REQ-LINK-007: a scan does not see the committing process. `Case` compares a scan with the hook in every other test.
#[test]
fn a_scan_never_has_the_marker() {
    let case = case().session(ONE, &[], &[call(90, 110, "git commit")]);
    let scan = decide(&case.commit, &case.sessions, &Observer::Scan, time(200)).unwrap();
    assert_eq!(say(&scan[&key(ONE)]), "agent scan tool-commit");
}
