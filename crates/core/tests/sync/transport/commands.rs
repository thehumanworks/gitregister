//! The arguments, whole, as ARCHITECTURE section 5.5 has them.

use register_core::ids::CommitId;
use register_core::sync::transport::{
    Ask, Change, Command, HookName, Offer, Operation, RemoteRef, Unfit, What,
};

use super::{LEDGER, commit, ledger, remote, session};

const COMMON: &str = "-c core.hooksPath=/dev/null -c maintenance.auto=false -c gc.auto=0";

fn command(hooks: &[&str], what: What) -> Command {
    let hooks = hooks.iter().map(|name| HookName::new(name.as_bytes()));
    Command {
        hooks: hooks.collect::<Result<_, _>>().unwrap(),
        remote: remote("origin"),
        what,
    }
}

fn a() -> String {
    "a".repeat(40)
}

fn b() -> String {
    "b".repeat(40)
}

/// What a push expects for one ref: nothing at the five other names for which Git takes this one, and then its own value.
/// Git uses the first that fits.
fn leases(name: &str, expected: &str) -> String {
    format!(
        "--force-with-lease=refs/{name}: --force-with-lease=refs/tags/{name}: --force-with-lease=refs/heads/{name}: --force-with-lease=refs/remotes/{name}: --force-with-lease=refs/remotes/{name}/HEAD: --force-with-lease={name}:{expected}"
    )
}

/// The fetch of a commit by its ID.
fn commit_alone(digit: char, is_alone: bool) -> What {
    What::FetchCommit {
        commit: commit(digit),
        is_alone,
    }
}

/// Each command with its arguments. None of them has a space inside.
fn all() -> Vec<(Command, Operation, String)> {
    let one = session('7');
    let s = one.as_str();
    assert_eq!(s, format!("refs/register/sessions/77/{}", "7".repeat(64)));
    let look = |asked: &[Ask]| What::Look(asked.to_vec());
    let fetch = "-c fetch.unpackLimit=1 -c fetch.writeCommitGraph=false -c fetch.bundleURI= -c core.alternateRefsCommand=true";
    let options =
        "fetch --no-write-fetch-head --no-tags --no-recurse-submodules --refmap= --no-filter";
    let push = "-c push.pushOption= -c push.negotiate=false push --porcelain --no-recurse-submodules --no-follow-tags";
    let (a, b) = (a(), b());
    vec![
        (
            command(
                &[],
                look(&[Ask::Ref(RemoteRef::ledger()), Ask::Sessions, Ask::Heads]),
            ),
            Operation::Look,
            format!(
                "{COMMON} ls-remote -- origin {LEDGER} refs/register/sessions/* refs/heads/* refs/tags/*"
            ),
        ),
        (
            command(&["one", "a.b"], look(&[Ask::Ref(one.clone())])),
            Operation::Look,
            format!(
                "{COMMON} -c hook.one.enabled=false -c hook.a.b.enabled=false ls-remote -- origin {s}"
            ),
        ),
        (
            command(&[], What::Fetch(RemoteRef::ledger(), Offer::Nothing)),
            Operation::Fetch,
            format!(
                "{COMMON} {fetch} -c fetch.negotiationAlgorithm=noop {options} -- origin {LEDGER}"
            ),
        ),
        (
            command(&[], What::Fetch(one.clone(), Offer::Alone)),
            Operation::FetchAlone,
            format!(
                "{COMMON} {fetch} -c fetch.negotiationAlgorithm=noop -c gitregister.alone=true {options} -- origin {s}"
            ),
        ),
        (
            command(&["x"], What::Fetch(one.clone(), Offer::Tip(commit('a')))),
            Operation::Fetch,
            format!(
                "{COMMON} -c hook.x.enabled=false {fetch} {options} --negotiation-tip={a} -- origin {s}"
            ),
        ),
        (
            command(&[], commit_alone('a', false)),
            Operation::Fetch,
            format!("{COMMON} {fetch} -c fetch.negotiationAlgorithm=noop {options} -- origin {a}"),
        ),
        (
            command(&["x"], commit_alone('b', true)),
            Operation::FetchAlone,
            format!(
                "{COMMON} -c hook.x.enabled=false {fetch} -c fetch.negotiationAlgorithm=noop -c gitregister.alone=true {options} -- origin {b}"
            ),
        ),
        (
            command(
                &[],
                What::Push(vec![
                    ledger(Some('a'), 'b'),
                    Change::write(one.clone(), commit('a'), None),
                    Change::delete(session('8'), commit('b')).unwrap(),
                ]),
            ),
            Operation::Push,
            format!(
                "{COMMON} {push} {} {} {} -- origin {b}^0:{LEDGER} {a}^0:{s} :{d}",
                leases(LEDGER, &a),
                leases(s, ""),
                leases(session('8').as_str(), &b),
                d = session('8').as_str(),
            ),
        ),
    ]
}

// REQ-SYNC-009, REQ-SYNC-006
#[test]
fn each_command_has_exactly_these_arguments() {
    for (command, operation, expected) in all() {
        let expected: Vec<&str> = expected.split(' ').collect();
        assert_eq!(command.args(), expected);
        assert_eq!(command.operation(), operation);
        assert_eq!(Command::parse(&expected), Some(command));
    }
}

// REQ-STORE-004: the shell runs what this knows, so one argument more, less or in another place is another command.
#[test]
fn no_other_arguments_are_a_command() {
    for (command, _, _) in all() {
        let args = command.args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        for at in 0..args.len() {
            let mut less = args.clone();
            less.remove(at);
            // A look that asks for less is another look.
            let is_look = |command: Command| command.operation() == Operation::Look;
            let is_operand = args[..at].contains(&"--");
            assert!(
                Command::parse(&less).is_none_or(|command| is_operand && is_look(command)),
                "{less:?}"
            );
            for odd in ["--all", "--upload-pack=x", "-c", "", "--", "--mirror", "x"] {
                let mut other = args.clone();
                other[at] = odd;
                let is_remote = at > 0 && args[at - 1] == "--";
                assert!(
                    args[at] == odd
                        || Command::parse(&other)
                            .is_none_or(|command| is_remote && command.remote.as_str() == odd),
                    "{other:?}"
                );
                let mut more = args.clone();
                more.insert(at, odd);
                assert_eq!(Command::parse(&more), None, "{more:?}");
            }
        }
        for odd in ["--all", "refs/heads/main", "--mirror", ""] {
            let more = [&args[..], &[odd]].concat();
            assert_eq!(Command::parse(&more), None, "{more:?}");
        }
    }
    for args in [&[][..], &["fetch"], &["push"], &["ls-remote", "origin"]] {
        assert_eq!(Command::parse(args), None);
    }
    // Without a ref Git lists everything, and pushes what the user has set for branches.
    for what in [What::Look(vec![]), What::Push(vec![])] {
        let args = command(&[], what).args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        assert_eq!(Command::parse(&args), None, "{args:?}");
    }
}

// REQ-SYNC-006: what Git would take for something else.
#[test]
fn forms_that_are_nearly_right_are_no_command() {
    let (a, b) = (a(), b());
    let push = format!(
        "{COMMON} -c push.pushOption= -c push.negotiate=false push --porcelain --no-recurse-submodules --no-follow-tags"
    );
    let s = session('7').as_str().to_string();
    let own = format!("--force-with-lease={LEDGER}:{a}");
    let lease = leases(LEDGER, &a);
    let good = format!("{push} {lease} -- origin {b}^0:{LEDGER}");
    assert!(Command::parse(&good.split(' ').collect::<Vec<_>>()).is_some());
    let swapped = lease.replacen("refs/tags/", "refs/remotes/", 1);
    let guards = lease.strip_suffix(&own).unwrap();
    let branch = "refs/heads/main";
    for rest in [
        // No lease; one for another ref; those of another ref too.
        format!("-- origin {b}^0:{LEDGER}"),
        format!("{lease} -- origin {b}^0:{s}"),
        format!("{lease} {} -- origin {b}^0:{LEDGER}", leases(&s, "")),
        format!("{lease} -- origin {b}^0:{LEDGER} {b}^0:{s}"),
        // Without the other names, with them after the ref or in another order, or with one twice.
        format!("{own} -- origin {b}^0:{LEDGER}"),
        format!("{own} {guards}-- origin {b}^0:{LEDGER}"),
        format!("{swapped} -- origin {b}^0:{LEDGER}"),
        format!("{own} {lease} -- origin {b}^0:{LEDGER}"),
        // Another name that has a value.
        format!(
            "{} -- origin {b}^0:{LEDGER}",
            lease.replacen(": ", &format!(":{a} "), 1)
        ),
        // A forced update, a name for a commit, a short ID, an ID that a branch could have for its name, one of its
        // parents, and the ledger deleted.
        format!("{lease} -- origin +{b}^0:{LEDGER}"),
        format!("{lease} -- origin main^0:{LEDGER}"),
        format!("{lease} -- origin {}^0:{LEDGER}", &b[..12]),
        format!("{lease} -- origin {b}:{LEDGER}"),
        format!("{lease} -- origin {b}^1:{LEDGER}"),
        format!("{lease} -- origin {b}^0^0:{LEDGER}"),
        format!("{lease} -- origin ^0:{LEDGER}"),
        format!("{lease} -- origin :{LEDGER}"),
        format!("{} -- origin :{s}", leases(&s, "")),
        format!("{} -- origin {b}^0:{branch}", leases(branch, &a)),
        format!("{guards}--force-with-lease={LEDGER} -- origin {b}^0:{LEDGER}"),
        // No remote, and a place in the stead of one.
        format!("{lease} --"),
        format!("{lease} -- ../x {b}^0:{LEDGER}"),
        format!("{lease} -- --all {b}^0:{LEDGER}"),
    ] {
        let args = format!("{push} {rest}");
        let args: Vec<&str> = args.split(' ').collect();
        assert_eq!(Command::parse(&args), None, "{rest}");
    }
    let hook = |setting: &str| {
        let args = format!("{COMMON} -c {setting} ls-remote -- origin {LEDGER}");
        Command::parse(&args.split(' ').collect::<Vec<_>>()).is_some()
    };
    assert!(hook("hook.x.enabled=false"));
    for setting in [
        "hook.x.enabled=true",
        "hook.x.command=y",
        "hook.x=y.enabled=false",
        "a.b=c",
    ] {
        assert!(!hook(setting), "{setting}");
    }
}

// REQ-SYNC-006, REQ-SYNC-007, DECISIONS D93: a fetch names a ref of the register or a full commit ID and nothing else, and a commit that is
// here is not told to the remote with an ID.
#[test]
fn a_fetch_names_a_ref_or_a_whole_id() {
    let (a, b, s) = (a(), b(), session('7').as_str().to_string());
    let settings = "-c fetch.unpackLimit=1 -c fetch.writeCommitGraph=false -c fetch.bundleURI= -c core.alternateRefsCommand=true";
    let options =
        "fetch --no-write-fetch-head --no-tags --no-recurse-submodules --refmap= --no-filter";
    let parsed = |more: &str, source: &str| {
        let args = format!("{COMMON} {settings} {more}-- origin {source}");
        Command::parse(&args.split(' ').collect::<Vec<_>>())
    };
    let nothing = format!("-c fetch.negotiationAlgorithm=noop {options} ");
    let tip = format!("{options} --negotiation-tip={b} ");
    let long = "c".repeat(64);
    for source in [&a, &long, &s] {
        assert!(parsed(&nothing, source).is_some(), "{source}");
    }
    assert!(parsed(&tip, &s).is_some() && parsed(&tip, &a).is_none());
    for source in [
        &a[..39],
        &a[..12],
        &long[..63],
        &"A".repeat(40),
        &format!("{a}^0"),
        &format!("+{a}"),
        &format!("{a}:{s}"),
        &format!("{a}:refs/heads/main"),
        &format!("^{a}"),
        &format!("{s}:{s}"),
        "HEAD",
        "main",
    ] {
        assert_eq!(parsed(&nothing, source), None, "{source}");
    }
}

// REQ-LEDGER-001
#[test]
fn the_ledger_is_never_deleted() {
    assert_eq!(Change::delete(RemoteRef::ledger(), commit('a')), None);
    let gone = Change::delete(session('1'), commit('a')).unwrap();
    assert_eq!(gone.name(), &session('1'));
    assert_eq!(
        (gone.new_value(), gone.expected()),
        (None, Some(&commit('a')))
    );
    let change = ledger(Some('a'), 'b');
    assert_eq!(change.new_value(), Some(&commit('b')));
    assert_eq!(change.expected(), Some(&commit('a')));
}

// REQ-NFR-008
#[test]
fn only_names_of_the_register_are_refs() {
    for name in [LEDGER, session('a').as_str()] {
        assert_eq!(RemoteRef::parse(name).unwrap().as_str(), name);
    }
    let upper = format!("refs/register/sessions/AA/{}", "A".repeat(64));
    let other_part = format!("refs/register/sessions/ab/{}", "a".repeat(64));
    for name in [
        "",
        "refs/heads/main",
        "refs/register/",
        "refs/register/x",
        "refs/register/ledger/x",
        "refs/heads/refs/register/ledger",
        "+refs/register/ledger",
        "--all",
        &upper,
        &other_part,
    ] {
        assert_eq!(RemoteRef::parse(name), None, "{name}");
    }
    let (ledger, one) = (RemoteRef::ledger(), session('a'));
    assert!(ledger.is_ledger() && !one.is_ledger());
    assert_eq!(ledger.session_id(), None);
    assert_eq!(one.session_id().unwrap().as_str(), "a".repeat(64));
}

// REQ-NFR-008: `-c` takes what is after the first `=` for the value.
#[test]
fn a_hook_that_cannot_be_turned_off_is_refused() {
    for name in ["x", "a.b", "with space", "-c", "gitregister-pre-push", ""] {
        assert_eq!(HookName::new(name.as_bytes()).unwrap().as_str(), name);
    }
    for (name, setting) in [
        (&b"a=b"[..], "hook.a=b"),
        (b"\xff", "hook.\u{fffd}"),
        (b"a\0b", "hook.a\0b"),
        (b"a\nb", "hook.a\nb"),
    ] {
        let refusal = HookName::new(name).unwrap_err();
        assert_eq!(
            (refusal.setting(), refusal.unfit()),
            (setting, Unfit::HookName)
        );
    }
}

// REQ-STORE-003: IDs of SHA-256.
#[test]
fn long_ids_go_through() {
    let id = CommitId::new(&"c".repeat(64)).unwrap();
    let change = Change::write(session('1'), id.clone(), Some(id));
    let command = command(&[], What::Push(vec![change]));
    let args = command.args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    assert_eq!(Command::parse(&args), Some(command));
}
