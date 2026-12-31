//! The hooks of Git that write an event, called by real Git.

use std::fs;

use register_core::event::{Body, Event, RemoteName};
use register_core::ids::CommitId;
use register_core::sync::transport::{Change, RemoteRef};
use register_host::transport::{End, Transport, TransportError};
use register_kernel::sha256::hex_digest;

use super::{AGENT, SESSION, Twins, Wired, call, counting_git, git_in, id, input, timeless};
use crate::{TempDir, git, real};

/// The `commit` event without its time.
fn commit(code: &str, commit: &str, markers: &str) -> String {
    format!(
        "{{\"commit\":\"{commit}\",\"markers\":[{markers}],\"t\":\"commit\",\"v\":1,\"worktree\":\"{code}\"}}"
    )
}

fn rewrite(code: &str, how: &str, pairs: &[(String, String)]) -> String {
    let pairs = pairs
        .iter()
        .map(|(old, new)| format!("[\"{old}\",\"{new}\"]"));
    let pairs = pairs.collect::<Vec<_>>().join(",");
    format!(
        "{{\"how\":\"{how}\",\"pairs\":[{pairs}],\"t\":\"rewrite\",\"v\":1,\"worktree\":\"{code}\"}}"
    )
}

fn pushed(remote: &str) -> String {
    format!("{{\"remote\":\"{remote}\",\"t\":\"pushed\",\"v\":1}}")
}

// REQ-SYNC-008. Only a usable proposal adds evidence to the reminder (FORMATS §6).
fn by_git(events: &[Event], update: Option<(&str, &str, &str)>) {
    let [one] = events else { panic!("{events:?}") };
    let Body::Pushed(push) = one.body() else {
        panic!("{one:?}")
    };
    let id = push.pusher.unwrap();
    let expected = if let Some((endpoint, destination, tip)) = update {
        let input = ["gitregister push", "origin", endpoint, destination, tip].join("\0");
        let digest = hex_digest(input.as_bytes());
        format!(r#"{{"pusher":{id},"remote":"origin","t":"pushed","updates":["{digest}"],"v":2}}"#)
    } else {
        pushed("origin").replacen('{', &format!("{{\"pusher\":{id},"), 1)
    };
    assert_eq!(timeless(events), [expected]);
}

// REQ-CAPTURE-009, REQ-CAPTURE-001, REQ-CAPTURE-002: the commit, where it was made, and who made it.
#[test]
fn a_commit_is_recorded_with_its_markers() {
    let codex = "019b4e6a-1f2d-7c3e-8a4b-5d6e7f809a1b";
    let named = format!("{{\"provider\":\"claude-code\",\"session\":\"{SESSION}\"}}");
    let both = format!("{named},{{\"provider\":\"codex\",\"session\":\"{codex}\"}}");
    let nameless = "{\"provider\":\"claude-code\"}";
    let pi = [
        ("PI_SESSION_ID", "pi-1"),
        ("PI_SESSION_FILE", "/PLANTED/session.jsonl"),
    ];
    for format in ["sha1", "sha256"] {
        let wired = Wired::new(format);
        for (env, markers) in [
            (vec![], ""),
            (AGENT.to_vec(), named.as_str()),
            (vec![AGENT[0]], nameless),
            (vec![AGENT[1]], ""),
            (
                vec![AGENT[0], ("CLAUDE_CODE_SESSION_ID", "PLANTED id/../x")],
                nameless,
            ),
            ([&AGENT[..], &[("CODEX_THREAD_ID", codex)]].concat(), &both),
            (vec![("CODEX_THREAD_ID", ""), ("CLAUDECODE", "")], ""),
            (vec![pi[0], ("PI_CODING_AGENT", "true")], ""),
            (vec![pi[0], ("PI_SESSION_FILE", "PLANTED")], ""),
            (vec![pi[1], ("PI_SESSION_ID", "bad/id")], ""),
            (vec![pi[1], AGENT[0]], nameless),
        ] {
            let args = ["commit", "-q", "--allow-empty", "-m", "PLANTED words"];
            let output = wired.git(&args, &env);
            assert_eq!(
                (output.stdout, output.stderr),
                (vec![], vec![]),
                "the hook printed"
            );
            let head = id(wired.code(), "HEAD");
            assert_eq!(head.len(), if format == "sha1" { 40 } else { 64 });
            let expected = commit(wired.code(), &head, markers);
            let events = wired.take();
            assert!(
                !events
                    .iter()
                    .any(|event| super::text(event).contains("PLANTED"))
            );
            assert_eq!(timeless(&events), [expected], "{env:?}");
        }
        assert_eq!(wired.log(), [""; 0]);
    }
}

// REQ-CAPTURE-009, REQ-LINK-008: the exact Pi transcript is named only in a start event, queued with the commit.
#[test]
fn pi_records_the_persistent_session_and_the_commit_together() {
    let wired = Wired::new("sha1");
    let cwd = wired.code();
    let file = "/me/.pi/agent/sessions/--another--/custom name.jsonl";
    let env = [
        ("PI_SESSION_FILE", file),
        ("PI_SESSION_ID", "daily"),
        ("PI_MODEL", "PLANTED"),
        ("CODEX_THREAD_ID", "nested"),
    ];
    let args = ["commit", "-q", "--allow-empty", "-m", "one"];
    let output = git_in(&format!("{cwd}/sub"), &args, &env);
    assert_eq!((output.stdout, output.stderr), (vec![], vec![]));
    let start = format!(
        r#"{{"cwd":"{cwd}","native":"daily","phase":"start","provider":"pi","t":"session","transcript":"{file}","v":1}}"#
    );
    let markers = r#"{"provider":"codex","session":"nested"},{"provider":"pi","session":"daily"}"#;
    let events = wired.take();
    assert_eq!(
        timeless(&events),
        [start, commit(cwd, &id(cwd, "HEAD"), markers)]
    );
    assert_eq!(wired.log(), [""; 0]);
}

// REQ-CAPTURE-009, REQ-CAPTURE-008, REQ-STORE-004: Git does and prints the same with the hooks as without them, and each
// command leaves its events.
#[test]
fn every_command_of_git_leaves_its_events_and_nothing_else() {
    let twins = Twins::new("sha1");
    let (wired, code) = (&twins.wired, twins.wired.code());
    let commits = |events: &[Event]| {
        let is_commit = |event: &&Event| matches!(event.body(), Body::Commit(_));
        events.iter().filter(is_commit).count()
    };

    twins.git(&["commit", "-m", "third"], &AGENT);
    assert_eq!(wired.take().len(), 1);

    let old = id(code, "HEAD");
    twins.git(
        &["commit", "--amend", "--allow-empty", "-m", "third again"],
        &[],
    );
    let pair = (old, id(code, "HEAD"));
    let expected = [
        commit(code, &pair.1, ""),
        rewrite(code, "amend", std::slice::from_ref(&pair)),
    ];
    assert_eq!(timeless(&wired.take()), expected);

    // Three commits of a branch on a new base.
    twins.git(&["reset", "-q", "--hard"], &[]);
    twins.git(&["checkout", "-q", "side"], &[]);
    let mut old = Vec::new();
    for name in ["x", "y", "z"] {
        for place in [code, &twins.plain.code] {
            fs::write(format!("{place}/{name}"), name).unwrap();
        }
        twins.git(&["add", name], &[]);
        twins.git(&["commit", "-m", name], &[]);
        old.push(id(code, "HEAD"));
    }
    assert_eq!(wired.take().len(), 3);
    twins.git(&["rebase", "main"], &AGENT);
    let new = ["HEAD~2", "HEAD~1", "HEAD"].map(|of| id(code, of));
    let pairs: Vec<_> = old.into_iter().zip(new).collect();
    let events = wired.take();
    assert_eq!(commits(&events), 3, "Git calls the hook for each");
    assert_eq!(
        timeless(&events).last().unwrap(),
        &rewrite(code, "rebase", &pairs)
    );
    assert_eq!(events.len(), 4);

    // A push to a remote, one with nothing to push, and one to the address itself.
    for place in [code, &twins.plain.code] {
        let bare = format!("{place}/../bare");
        let bare = bare.as_str();
        let _ = fs::remove_dir_all(bare);
        git("/", &["init", "-q", "--bare", bare]);
        git(place, &["remote", "add", "origin", "../bare"]);
    }
    let main = "refs/heads/main";
    let tip = id(code, main);
    twins.git(&["push", "-q", "origin", "main"], &AGENT);
    by_git(&wired.take(), Some(("../bare", main, &tip)));
    twins.git(&["push", "-q", "origin", "main"], &[]);
    by_git(&wired.take(), None);
    twins.git(&["push", "-q", "../bare", "side"], &[]);
    assert_eq!(wired.take(), []);
    assert_eq!(wired.log(), [""; 0]);
}

// REQ-CAPTURE-008: an oversized list still lets Git push and leaves only a reminder.
#[test]
fn a_push_of_many_refs_succeeds() {
    let wired = Wired::new("sha1");
    git(
        "/",
        &["init", "-q", "--bare", &wired.fixture.dir.at("bare")],
    );
    git(wired.code(), &["remote", "add", "origin", "../bare"]);
    let head = id(wired.code(), "HEAD");
    let refs =
        (0..3000).map(|number| format!("{head} refs/tags/a-tag-with-a-long-name-{number}\n"));
    let packed = format!("{}/.git/packed-refs", wired.code());
    let mut sorted: Vec<String> = refs.collect();
    sorted.sort_by(|a, b| a[41..].trim_end().cmp(b[41..].trim_end()));
    fs::write(
        packed,
        format!("# pack-refs with: sorted \n{}", sorted.concat()),
    )
    .unwrap();
    wired.git(&["push", "-q", "--tags", "origin"], &[]);
    by_git(&wired.take(), None);
    let there = git(wired.fixture.dir.at("bare"), &["for-each-ref"]);
    assert!(there.lines().count() >= 3000);
}

// REQ-CAPTURE-009, REQ-STORE-003: the repository and the worktree are the ones that Git works on, whatever names them, and
// all worktrees share the queue.
#[test]
fn the_worktree_is_the_one_of_the_commit() {
    let wired = Wired::new("sha1");
    let code = wired.code();
    let linked = wired.fixture.dir.at("linked worktree");
    git(code, &["worktree", "add", "-q", &linked, "side"]);
    let git_dir = format!("{code}/.git");
    let index = format!("{git_dir}/index");
    let outside = wired.fixture.dir.path().to_str().unwrap();
    let args = ["commit", "-q", "--allow-empty", "-m", "one"];
    let full = [
        ("GIT_DIR", git_dir.as_str()),
        ("GIT_WORK_TREE", code),
        ("GIT_INDEX_FILE", &index),
    ];
    let sub = format!("{code}/sub");
    for path in super::paths() {
        for (cwd, env, worktree) in [
            (sub.as_str(), &[][..], code),
            (
                code,
                &[("GIT_DIR", ".git"), ("GIT_INDEX_FILE", ".git/index")],
                code,
            ),
            (outside, &full, code),
            (&sub, &full, code),
            // Git itself names the directory of the worktree in `GIT_DIR` for the hook.
            (&linked, &[], &linked),
        ] {
            git_in(cwd, &args, &[&[("PATH", path.as_str())], env].concat());
            let expected = commit(worktree, &id(worktree, "HEAD"), "");
            assert_eq!(timeless(&wired.take()), [expected], "{cwd} {env:?}");
        }
    }
    git_in(
        &linked,
        &["commit", "-q", "--amend", "--allow-empty", "-m", "two"],
        &[],
    );
    let events = wired.take();
    assert_eq!(events.len(), 2);
    assert!(
        events
            .iter()
            .all(|event| super::text(event).contains(&linked))
    );
    assert_eq!(wired.log(), [""; 0]);
}

/// The pair of invented commits with this number.
fn invented(number: usize) -> (String, String) {
    (
        format!("{number:040x}"),
        format!("{:040x}", number + (1 << 40)),
    )
}

fn lines(pairs: &[(String, String)]) -> String {
    let lines = pairs.iter().map(|(old, new)| format!("{old} {new}\n"));
    lines.collect()
}

// REQ-CAPTURE-009: as many events as it takes, whose names keep the order of Git.
#[test]
fn many_pairs_become_several_events_in_order() {
    let wired = Wired::new("sha1");
    for (number, sizes) in [
        (0, vec![]),
        (1, vec![1]),
        (256, vec![256]),
        (257, vec![256, 1]),
        (1000, vec![256, 256, 256, 232]),
    ] {
        let pairs: Vec<_> = (0..number).map(invented).collect();
        let input = lines(&pairs);
        call(
            wired.code(),
            &["post-rewrite", "rebase"],
            &[],
            input.as_bytes(),
        );
        let mut rest = pairs.as_slice();
        let mut expected = Vec::new();
        for size in sizes {
            let (some, more) = rest.split_at(size);
            expected.push(rewrite(wired.code(), "rebase", some));
            rest = more;
        }
        assert_eq!(timeless(&wired.take()), expected, "{number} pairs");
    }
    assert_eq!(wired.log(), [""; 0]);
}

// REQ-CAPTURE-009, REQ-CAPTURE-008, REQ-NFR-006: what is no pair is left out and noted once; the pairs beside it are kept.
#[test]
fn a_line_that_is_no_pair_is_left_out() {
    let wired = Wired::new("sha1");
    let (old, new) = invented(1);
    let (long_old, long_new) = ("a".repeat(64), "b".repeat(64));
    let good = [
        (format!("{old} {new}\n"), &old, &new),
        (format!("{old} {new}"), &old, &new),
        (format!("{old} {new} more \u{e9} PLANTED\n"), &old, &new),
        (
            format!("{old} {new} {}\n", "PLANTED ".repeat(9999)),
            &old,
            &new,
        ),
        (format!("{long_old} {long_new}\n"), &long_old, &long_new),
    ];
    for (input, old, new) in good {
        call(
            wired.code(),
            &["post-rewrite", "amend"],
            &[],
            input.as_bytes(),
        );
        let expected = rewrite(wired.code(), "amend", &[(old.clone(), new.clone())]);
        assert_eq!(timeless(&wired.take()), [expected], "{:.99}", input);
    }
    // A line around the length that is looked at, and the pair after it.
    for length in [1023, 1024, 1025, 2048] {
        let more = "m".repeat(length - 83);
        let input = format!("{old} {new} {more}\n{new} {old}\n");
        assert_eq!(input.find('\n'), Some(length - 1));
        call(
            wired.code(),
            &["post-rewrite", "amend"],
            &[],
            input.as_bytes(),
        );
        let pairs = [(old.clone(), new.clone()), (new.clone(), old.clone())];
        let expected = rewrite(wired.code(), "amend", &pairs);
        assert_eq!(timeless(&wired.take()), [expected], "{length}");
    }
    assert_eq!(wired.log(), [""; 0]);

    let kept = invented(2);
    let kept_line = lines(std::slice::from_ref(&kept));
    for bad in [
        "PLANTED\n".to_string(),
        "\n".to_string(),
        format!("{old}\n"),
        format!("{old}  {new}\n"),
        format!("{old} {}\n", new.to_uppercase().replace('0', "A")),
        format!("{old} {long_new}\n"),
        format!(" {old} {new}\n"),
        format!("{}{old} {new}\n", "x".repeat(1024)),
        format!("{}\n", "PLANTED ".repeat(99_999)),
    ] {
        let input = [bad.as_bytes(), b"\xff\xfe PLANTED\n", kept_line.as_bytes()];
        call(
            wired.code(),
            &["post-rewrite", "amend"],
            &[],
            &input.concat(),
        );
        let expected = rewrite(wired.code(), "amend", std::slice::from_ref(&kept));
        assert_eq!(timeless(&wired.take()), [expected], "{bad:.99}");
        assert_eq!(wired.log(), ["hook-post-rewrite input"], "{bad:.99}");
        wired.assert_nowhere("PLANTED");
        fs::remove_file(wired.at("log")).unwrap();
    }
}

// REQ-CAPTURE-008, REQ-CAPTURE-009: 16 MiB of pairs, which no rebase has.
#[test]
fn sixteen_mebibytes_of_pairs_are_recorded() {
    let wired = Wired::new("sha1");
    let number = 16 * 1024 * 1024 / 82;
    let pairs: Vec<_> = (0..number).map(invented).collect();
    call(
        wired.code(),
        &["post-rewrite", "rebase"],
        &[],
        lines(&pairs).as_bytes(),
    );
    let events = wired.events();
    assert_eq!(events.len(), number.div_ceil(256));
    assert_eq!(
        super::text(events.last().unwrap())
            .matches(&pairs[number - 1].0)
            .count(),
        1
    );
    assert_eq!(wired.log(), [""; 0]);
}

// REQ-SYNC-006, REQ-CAPTURE-008: a push that gitregister makes is no push of the user. The hook is not called for it, and
// would do nothing under a Git that gitregister started.
#[test]
fn a_push_of_gitregister_leaves_no_event() {
    let wired = Wired::new("sha1");
    let code = wired.code();
    let bare = wired.fixture.dir.at("remote.git");
    git("/", &["init", "-q", "--bare", &bare]);
    git(code, &["remote", "add", "origin", &bare]);
    let layout = wired.fixture.layout();
    let mut host = real(code);
    let origin = RemoteName::new("origin").unwrap();
    let write = |id: &str| {
        let id = CommitId::new(id.trim_end()).unwrap();
        vec![Change::write(RemoteRef::ledger(), id, None)]
    };
    // Git would find the user's commit in the code repository. It is not of the register.
    let head = git(code, &["rev-parse", "HEAD"]);
    let refused = Transport::new(&mut host, &layout).push(&origin, write(&head), None);
    let refused = refused.unwrap_err();
    assert!(matches!(refused, TransportError::NotWhole { .. }));
    assert!(refused.to_string().contains(head.trim_end()));
    assert_eq!(git(&bare, &["for-each-ref"]), "");
    // An empty tree is a file of Git's own, so this commit is whole.
    let store = layout.store();
    let tree = git(&store, &["write-tree"]);
    let own = git(&store, &["commit-tree", "-m", "register", tree.trim_end()]);
    let made = Transport::new(&mut host, &layout).push(&origin, write(&own), None);
    assert_eq!(made.unwrap().ends[0].1, End::Taken);
    let branch = |name: &str| format!("HEAD:refs/heads/{name}");
    let own = [("GITREGISTER_OWN_GIT", "1")];
    let by_hand = wired.git(&["push", "-q", "origin", &branch("one")], &own);
    assert!(by_hand.status.success());
    assert_eq!(wired.events(), []);
    let of_user = wired.git(&["push", "-q", "origin", &branch("two")], &[]);
    assert!(of_user.status.success());
    by_git(
        &wired.events(),
        Some((&bare, "refs/heads/two", head.trim_end())),
    );
    assert_eq!(wired.log(), [""; 0]);
}

// REQ-NFR-006: the address of a push can hold a password. Git gives it in the place of the name when there is no name.
#[test]
fn the_address_of_a_push_goes_nowhere() {
    let wired = Wired::new("sha1");
    let address = "https://user:PLANTED@example.com/code.git";
    wired.hook(&["pre-push", address, address], &[]);
    // A directory whose name could be that of a remote.
    wired.hook(&["pre-push", "PLANTED", "PLANTED"], &[]);
    // With `url.<base>.insteadOf` the two differ, and the first is still no name.
    wired.hook(&["pre-push", "PLANTED:code", address], &[]);
    wired.hook(&["pre-push", "-PLANTED", address], &[]);
    assert_eq!(wired.events(), []);
    assert_eq!(wired.log(), [""; 0]);
    wired.hook(&["pre-push", "origin", address], &[]);
    // What looks like an option is Git's argument all the same.
    wired.hook(&["pre-push", "origin", "--help"], &[]);
    wired.hook(&["pre-push", "origin", "-C"], &[]);
    let events = wired.events();
    assert_eq!(timeless(&events), ["origin"; 3].map(pushed));
    assert!(
        !events
            .iter()
            .any(|event| super::text(event).contains("PLANTED"))
    );
    wired.assert_nowhere("PLANTED");
}

/// The arguments of a hook, its environment, its input, and the calls of Git that it makes.
type Case<'a> = (
    &'a [&'a str],
    &'a [(&'a str, &'a str)],
    &'a [u8],
    &'a [&'a str],
);

// REQ-NFR-004, REQ-PRIV-001: how often each hook runs Git, and with what. None of these commands uses the network, reads an
// object or lists anything.
#[test]
fn a_hook_runs_git_once_or_twice() {
    let wired = Wired::new("sha1");
    let code = wired.code();
    git(code, &["config", "register.trailer", "true"]);
    let dir = TempDir::new();
    let (path, calls) = counting_git(&dir);
    let find = &format!(
        "-C {code} rev-parse --path-format=absolute --is-bare-repository --show-object-format --git-common-dir --git-dir --show-toplevel"
    );
    let auto = &format!(
        r"--git-dir={code}/.git config --get-regexp -z ^(register\..*\.(commits|auto)|remote\..*)$"
    );
    let find_with_head = &find.replace("--git-dir ", "--git-dir HEAD ");
    let ask = &format!("--git-dir={code}/.git config --get --type=bool register.trailer");
    fs::write(format!("{code}/.git/COMMIT_EDITMSG"), "one\n").unwrap();
    let message = ["prepare-commit-msg", ".git/COMMIT_EDITMSG", "message"];
    let agent = [&AGENT[..], &[("GIT_EDITOR", ":")]].concat();
    let quiet = [("GIT_EDITOR", ":")];
    let (old, new) = invented(1);
    let pair = format!("{old} {new}\n").into_bytes();
    let told = |name: &str| input(name, code);
    let stop = told("codex-stop.json");
    let null = told("damaged/transcript-null.json");
    let other = told("damaged/event-other.json");
    let cases: [Case; 14] = [
        (&["post-commit"], &AGENT, b"", &[find_with_head]),
        (&["post-rewrite", "amend"], &[], &pair, &[find]),
        (&["pre-push", "origin", "../bare"], &[], b"", &[find, auto]),
        (&["pre-push", "../bare", "../bare"], &[], b"", &[]),
        (&message, &agent, b"", &[find, ask]),
        (&message, &quiet, b"", &[]),
        (&message, &AGENT, b"", &[]),
        (&message[..2], &agent, b"", &[]),
        (&["agent", "codex"], &[], &stop, &[find]),
        (&["agent", "codex"], &[], &null, &[]),
        (&["agent", "codex"], &[], &other, &[]),
        (&["agent", "other"], &[], &stop, &[]),
        (&["nope"], &[], b"", &[find]),
        (&[], &[], b"", &[find]),
    ];
    for (args, env, input, expected) in cases {
        let env = [env, &[("PATH", path.as_str())]].concat();
        let hook = format!("{} ", call(code, args, &env, input));
        // The drain that the hook started has calls of its own.
        let ran = fs::read_to_string(&calls).unwrap_or_default();
        let ran = ran.lines().filter_map(|line| line.strip_prefix(&hook));
        assert_eq!(ran.collect::<Vec<_>>(), expected, "{args:?} {env:?}");
    }
    assert_eq!(wired.events().len(), 4);
}

// REQ-CAPTURE-009: the linked worktree of a bare repository has hooks and capture, the bare repository itself has none.
#[test]
fn a_bare_repository_records_nothing() {
    let wired = Wired::new("sha1");
    let bare = wired.fixture.dir.at("bare");
    git(wired.code(), &["clone", "-q", "--bare", ".", &bare]);
    let linked = wired.fixture.dir.at("linked");
    git(&bare, &["worktree", "add", "-q", &linked, "main"]);
    git(
        &bare,
        &["remote", "add", "copy", &wired.fixture.dir.at("none")],
    );
    assert_eq!(crate::run_on(&["init"], crate::real(&bare)).status, 0);
    let events = format!("{bare}/register/events");
    call(&bare, &["pre-push", "copy", "x"], &[], b"");
    call(
        &bare,
        &["agent", "codex"],
        &[],
        &input("codex-stop.json", &bare),
    );
    assert!(!fs::exists(&events).unwrap());
    call(&linked, &["post-commit"], &[], b"");
    assert_eq!(fs::read_dir(&events).unwrap().count(), 1);
    assert!(!fs::exists(format!("{bare}/register/log")).unwrap());
}
