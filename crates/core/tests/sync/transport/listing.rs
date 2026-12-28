//! The reader of `ls-remote`. The output is what both Gits print (`docs/plan/reports/M4-0-transport-spike.md`).

use register_core::sync::transport::{Ask, RemoteRef, Seen};

use super::{LEDGER, commit, session};

const HEAD: &str = "1111111111111111111111111111111111111111";
const TAG: &str = "2222222222222222222222222222222222222222";

fn seen(output: &str, asked: &[Ask]) -> Seen {
    Seen::read(output.as_bytes(), asked)
}

fn everything() -> [Ask; 3] {
    [Ask::Ref(RemoteRef::ledger()), Ask::Sessions, Ask::Heads]
}

// REQ-SYNC-009
#[test]
fn a_look_tells_the_ledger_the_sessions_and_the_heads() {
    let s = session('7').as_str().to_string();
    let (a, b) = (commit('a'), commit('b'));
    let output = format!(
        "{HEAD}\trefs/heads/main\n{a}\t{LEDGER}\n{b}\t{s}\n{HEAD}\trefs/tags/light\n{TAG}\trefs/tags/v1\n{HEAD}\trefs/tags/v1^{{}}\n",
        a = a.as_str(),
        b = b.as_str(),
    );
    let all = seen(&output, &everything());
    assert_eq!(all.at(&RemoteRef::ledger()), Some(&a));
    assert_eq!(all.at(&session('7')), Some(&b));
    assert_eq!(all.at(&session('8')), None);
    let refs: Vec<_> = all.refs().iter().collect();
    assert_eq!(refs, [(&RemoteRef::ledger(), &a), (&session('7'), &b)]);
    // One for each branch and tag. The object of the tag itself is not among them.
    let heads: Vec<&str> = all.heads().iter().map(|id| id.as_str()).collect();
    assert_eq!(heads, [HEAD, HEAD, HEAD]);

    // The line of the tag's commit counts wherever it is.
    let turned = format!("{HEAD}\trefs/tags/v1^{{}}\n{TAG}\trefs/tags/v1\n");
    let turned = seen(&turned, &everything());
    assert_eq!(turned.heads().len(), 1);
    assert_eq!(turned.heads()[0].as_str(), HEAD);

    // Only what was asked for.
    let ledger = seen(&output, &[Ask::Ref(RemoteRef::ledger())]);
    assert_eq!((ledger.refs().len(), ledger.heads().len()), (1, 0));
    let one = seen(&output, &[Ask::Ref(session('7'))]);
    assert_eq!((one.refs().len(), one.at(&session('7'))), (1, Some(&b)));
    let asked = [Ask::Ref(session('8'))];
    assert_eq!(seen(&output, &asked), seen("", &asked));
    let sessions = seen(&output, &[Ask::Sessions]);
    assert_eq!(
        (sessions.refs().len(), sessions.at(&RemoteRef::ledger())),
        (1, None)
    );
    let heads = seen(&output, &[Ask::Heads]);
    assert_eq!((heads.refs().len(), heads.heads().len()), (0, 3));
    assert_eq!(seen(&output, &[]), Seen::default());
}

// REQ-SYNC-009, REQ-PRIV-002: that a ref is not there is known only of what the look asked for.
#[test]
fn a_ref_that_nobody_asked_for_is_not_missing() {
    let ledger = RemoteRef::ledger();
    let output = format!("{}\t{}\n", commit('b').as_str(), session('7').as_str());
    let lacks = |asked: &[Ask]| {
        let seen = seen(&output, asked);
        [&ledger, &session('7'), &session('8')].map(|name| seen.lacks(name))
    };
    for (asked, expected) in [
        (vec![], [false; 3]),
        (vec![Ask::Heads], [false; 3]),
        (vec![Ask::Ref(ledger.clone())], [true, false, false]),
        (vec![Ask::Ref(session('7'))], [false; 3]),
        (vec![Ask::Ref(session('8'))], [false, false, true]),
        (vec![Ask::Sessions], [false, false, true]),
        (everything().to_vec(), [true, false, true]),
    ] {
        assert_eq!(lacks(&asked), expected, "{asked:?}");
    }
    assert!(!Seen::default().lacks(&ledger));
}

// REQ-SYNC-009: a pattern matches the end of a longer name too, and Git then ends with 0.
#[test]
fn a_name_that_only_ends_like_the_ledger_is_not_the_ledger() {
    let s = session('7').as_str().to_string();
    for name in [
        format!("refs/heads/{LEDGER}"),
        format!("refs/tags/{LEDGER}"),
        format!("refs/tags/{LEDGER}^{{}}"),
        format!("x/{LEDGER}"),
        format!("{LEDGER}^{{}}"),
        format!("{LEDGER} "),
        format!("{LEDGER}\r"),
        format!("{LEDGER}\t"),
        format!("\t{LEDGER}"),
        format!("refs/heads/{s}"),
    ] {
        let found = seen(&format!("{HEAD}\t{name}\n"), &everything());
        assert!(found.refs().is_empty(), "{name:?}");
        let is_head = name.starts_with("refs/heads/") || name.starts_with("refs/tags/");
        assert_eq!(found.heads().len(), usize::from(is_head), "{name:?}");
    }
}

// REQ-NFR-008
#[test]
fn a_line_that_is_not_whole_is_nothing() {
    let short = &HEAD[1..];
    let upper = "A".repeat(40);
    for output in [
        String::new(),
        format!("{HEAD}\t{LEDGER}"),
        format!("{HEAD} {LEDGER}\n"),
        format!("{HEAD}{LEDGER}\n"),
        format!("{short}\t{LEDGER}\n"),
        format!("{HEAD}1\t{LEDGER}\n"),
        format!("{upper}\t{LEDGER}\n"),
        format!("\t{LEDGER}\n"),
        format!("ref: refs/heads/main\tHEAD\n{HEAD}\tHEAD\n"),
        format!("{HEAD}\trefs/heads/\n{HEAD}\trefs/tags/\n{HEAD}\trefs/head/x\n"),
    ] {
        let nothing = seen("", &everything());
        assert_eq!(seen(&output, &everything()), nothing, "{output:?}");
    }
    // The rest counts, also after names that are not UTF-8.
    let output = [
        HEAD.as_bytes(),
        b"\trefs/heads/\xff\n\xff\trefs/heads/x\n",
        HEAD.as_bytes(),
        b"\trefs/register/ledger\nrest",
    ]
    .concat();
    let found = Seen::read(&output, &everything());
    assert_eq!((found.refs().len(), found.heads().len()), (1, 1));
}

// REQ-SYNC-009: Git takes a push to the ledger for one to such a branch, so a caller can ask whether there is one.
#[test]
fn a_branch_that_is_called_like_a_ref_is_told() {
    let (ledger, seven) = (RemoteRef::ledger(), session('7'));
    let s = seven.as_str();
    let branch = format!("{HEAD}\trefs/heads/{LEDGER}\n");
    let of_session = format!("{HEAD}\trefs/heads/{s}\n");
    let only = [Ask::Ref(ledger.clone())];
    let found = seen(&branch, &only);
    assert!(found.has_branch_like(&ledger) && !found.has_branch_like(&seven));
    assert!(found.refs().is_empty() && found.heads().is_empty());
    // Beside the ledger, and in a look that asks for the heads too.
    let both = format!("{branch}{HEAD}\t{LEDGER}\n");
    let found = seen(&both, &everything());
    assert!(found.has_branch_like(&ledger) && found.at(&ledger).is_some());
    assert_eq!(found.heads().len(), 1);
    assert!(seen(&of_session, &[Ask::Sessions]).has_branch_like(&seven));
    // Only what was asked for, and only a branch with the whole name.
    assert!(!seen(&of_session, &only).has_branch_like(&seven));
    for other in [
        format!("{HEAD}\t{LEDGER}\n"),
        format!("{HEAD}\trefs/tags/{LEDGER}\n"),
        format!("{HEAD}\trefs/heads/x/{LEDGER}\n"),
        format!("{HEAD}\trefs/heads/{LEDGER}/x\n"),
    ] {
        assert!(!seen(&other, &everything()).has_branch_like(&ledger));
    }
}
