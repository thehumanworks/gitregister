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

// REQ-SYNC-008. The hook and worker agree on the raw destination, object and endpoint.
// model: PushWitness.OnlyAWitnessStartsAuto
#[test]
fn only_a_witness_starts_auto() {
    use register_core::event::RemoteName;
    use register_core::sync::transport::{advertises_update, proposed_updates};

    let code = RemoteName::new("origin").unwrap();
    let endpoint = b"../code.git";
    let main = "1f".repeat(20);
    let tag = "ab".repeat(20);
    let proposals =
        format!("HEAD {main} refs/heads/main {HEAD}\nrefs/tags/v1 {tag} refs/tags/v1 {TAG}\n");
    let updates = proposed_updates(&code, endpoint, proposals.as_bytes()).unwrap();
    assert_eq!(
        updates.as_slice(),
        [
            "21496fe868687a7a4bb404167853b92e25cefd7e42369681074f99d188f7a067",
            "8f0201439a916a166fccf8e3e5acb3eb668e2fb2c09a6fa76f4edbca5997cfbd"
        ]
    );
    let digests = updates.as_slice().iter().cloned().collect();
    for name in ["origin", "other"] {
        let remote = RemoteName::new(name).unwrap();
        for url in ["../code.git", "../other.git"] {
            for branch in [HEAD, &main] {
                for release in [TAG, &tag] {
                    let listing = format!(
                        "{branch}\trefs/heads/main\n{release}\trefs/tags/v1\n{tag}\trefs/tags/v1^{{}}\n{main}\trefs/heads/unrelated\n"
                    );
                    let changed = branch == main || release == tag;
                    let matches = name == "origin" && url.as_bytes() == endpoint && changed;
                    assert_eq!(
                        advertises_update(&remote, url, listing.as_bytes(), &digests),
                        matches
                    );
                }
            }
        }
    }
    for invalid in [
        format!("{main}\trefs/heads/main"),
        format!("{main}\trefs/heads/main\n{HEAD}\trefs/heads/main\n"),
        format!("{main}\trefs/heads/main\ninvalid\n"),
        format!("{tag}\trefs/tags/v1^{{}}\n"),
    ] {
        assert!(!advertises_update(
            &code,
            "../code.git",
            invalid.as_bytes(),
            &digests
        ));
    }
}

// REQ-SYNC-008, D110. A match counts only when the entire advertisement is valid.
#[test]
fn a_matching_ref_cannot_authorize_a_malformed_advertisement() {
    use register_core::event::RemoteName;
    use register_core::sync::transport::{advertises_update, proposed_updates};

    let remote = RemoteName::new("origin").unwrap();
    let proposal = format!("HEAD {HEAD} refs/heads/main {TAG}\n");
    let updates = proposed_updates(&remote, b"url", proposal.as_bytes()).unwrap();
    let digests = updates.as_slice().iter().cloned().collect();
    let accepts = |listing: &str| advertises_update(&remote, "url", listing.as_bytes(), &digests);
    let matching = format!("{HEAD}\trefs/heads/main\n");
    let other = format!("{TAG}\trefs/heads/other\n");
    assert!(accepts(&format!("{matching}{other}")));
    for invalid in [
        format!("{}\trefs/heads/other\n", "a".repeat(64)),
        format!("{}\trefs/heads/other\n", "g".repeat(40)),
        format!("{TAG}\trefs/heads/../bad\n"),
        format!("{other}{other}"),
    ] {
        assert!(!accepts(&format!("{matching}{invalid}")), "{invalid:?}");
        assert!(!accepts(&format!("{invalid}{matching}")), "{invalid:?}");
    }
}

// REQ-SYNC-008, REQ-CAPTURE-008. A valid first line never authorizes an ambiguous stream.
#[test]
fn a_proposal_set_is_complete_or_absent() {
    use register_core::event::RemoteName;
    use register_core::sync::transport::{MAX_PUSH_BYTES, advertises_update, proposed_updates};
    let remote = RemoteName::new("origin").unwrap();
    let read = |s: &str| proposed_updates(&remote, b"url", s.as_bytes());
    let zero = "0".repeat(40);
    let one = format!("HEAD {HEAD} refs/heads/new {zero}\n");
    let deleted = format!("(delete) {zero} refs/heads/old {HEAD}\n");
    let unchanged = format!("HEAD {HEAD} refs/heads/unchanged {HEAD}\n");
    let other = format!("HEAD {HEAD} refs/notes/notes {zero}\n");
    let excluded = format!("{deleted}{unchanged}{other}");
    assert!(read("").is_none() && read(&excluded).is_none());
    assert_eq!(read(&one), read(&format!("{excluded}{one}")));
    for extra in [
        one.clone(),
        "\n".into(),
        "bad\n".into(),
        format!("HEAD {TAG} refs/heads/another {HEAD}"),
        format!(" {TAG} refs/heads/another {HEAD}\n"),
        format!("HEAD  {TAG} refs/heads/another {HEAD}\n"),
        format!("HEAD {TAG} refs/heads/another {HEAD} x\n"),
        format!("HEAD {TAG} refs/heads/another {}\n", "A".repeat(40)),
        format!("HEAD {TAG} refs/heads/another {}\n", "0".repeat(64)),
        format!(
            "HEAD {} refs/heads/another {}\n",
            "f".repeat(64),
            "0".repeat(64)
        ),
        format!("HEAD {TAG} refs/heads/../bad {HEAD}\n"),
        format!("HEAD {TAG} refs/heads/bad\0name {HEAD}\n"),
        format!("HEAD {TAG} refs/heads/ {HEAD}\n"),
        format!("(delete) {HEAD} refs/heads/bad {TAG}\n"),
    ] {
        assert!(read(&format!("{one}{extra}")).is_none(), "{extra:?}");
    }
    let proposals = |n| {
        (0..n)
            .map(|i| format!("HEAD {HEAD} refs/heads/r{i} {zero}\n"))
            .collect::<String>()
    };
    assert_eq!(read(&proposals(256)).unwrap().as_slice().len(), 256);
    assert_eq!(read(&proposals(257)), None);
    let padded = |len: usize| one.replace("HEAD", &"x".repeat(len - one.len() + 4));
    assert_eq!(read(&padded(MAX_PUSH_BYTES)), read(&one));
    assert_eq!(read(&padded(MAX_PUSH_BYTES + 1)), None);
    let oid = "a".repeat(64);
    let input = [
        format!("HEAD {oid} refs/heads/").as_bytes(),
        b"\xff ",
        "0".repeat(64).as_bytes(),
        b"\n",
    ]
    .concat();
    let ids = proposed_updates(&remote, b"url", &input).unwrap();
    let listed = [oid.as_bytes(), b"\trefs/heads/\xff\n"].concat();
    assert!(advertises_update(
        &remote,
        "url",
        &listed,
        &ids.as_slice().iter().cloned().collect()
    ));
}
