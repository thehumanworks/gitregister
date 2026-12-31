//! The hook that Antigravity calls, and the hook of Claude Code when another program calls it.

use std::fs;

use register_core::event::{Body, Phase};

use super::{SESSION, Wired, assert_silent, call, command, counting_git, input, timeless};
use crate::install::drained::wait_until;
use crate::{Fixture, TempDir, git};

const ID: &str = "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5";
const TRANSCRIPT: &str = "/invented/antigravity/brain/5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5/.system_generated/logs/transcript.jsonl";
const HOOK: [&str; 2] = ["agent", "antigravity"];

/// The input when a turn ends, with these paths as the JSON of `workspacePaths`.
fn stop(paths: &str) -> String {
    let input = String::from_utf8(input("antigravity-stop.json", "@CWD@")).unwrap();
    input.replace("[\"@CWD@\"]", paths)
}

/// The JSON of a list of paths.
fn list(paths: &[&str]) -> String {
    let paths: Vec<String> = paths.iter().map(|path| format!("\"{path}\"")).collect();
    format!("[{}]", paths.join(","))
}

/// The session, the phase and the directory of each event, in their order.
fn told(wired: &Wired) -> Vec<(String, Phase, String)> {
    let events = wired.take();
    assert!(
        events.len() <= 1,
        "one file for all the workspaces of this repository"
    );
    let mut told = Vec::new();
    for event in &events {
        let Body::Session(session) = event.body() else {
            panic!("{event:?}")
        };
        assert_eq!(session.transcript.as_str(), TRANSCRIPT);
        for cwd in session.directories() {
            told.push((
                session.session.as_str().to_string(),
                session.phase,
                cwd.as_str().to_string(),
            ));
        }
    }
    told
}

// REQ-CAPTURE-004, REQ-CAPTURE-009: from anywhere in the repository, whatever the working directory of the hook is, which
// is the folder of `hooks.json`. The input does not name its event; only that of `Stop` says why the turn ended.
#[test]
fn each_event_of_antigravity_is_recorded() {
    let wired = Wired::new("sha256");
    let sub = format!("{}/sub", wired.code());
    let outside = TempDir::new();
    let outside = outside.path().to_str().unwrap();
    for (name, phase) in [("session-start", "start"), ("stop", "stop")] {
        for cwd in [wired.code(), &sub] {
            let input = input(&format!("antigravity-{name}.json"), cwd);
            call(outside, &HOOK, &[], &input);
            let expected = format!(
                "{{\"cwd\":\"{cwd}\",\"native\":\"{ID}\",\"phase\":\"{phase}\",\"provider\":\"antigravity\",\"t\":\"session\",\"transcript\":\"{TRANSCRIPT}\",\"v\":1}}"
            );
            assert_eq!(timeless(&wired.take()), [expected], "{name}");
        }
    }
    // Any one of the three tells it.
    let start = String::from_utf8(input("antigravity-session-start.json", wired.code())).unwrap();
    for more in ["executionNum", "terminationReason", "fullyIdle"] {
        let input = start.replacen('{', &format!("{{\"{more}\":null,"), 1);
        call(outside, &HOOK, &[], input.as_bytes());
        let phases: Vec<Phase> = told(&wired)
            .into_iter()
            .map(|(_, phase, _)| phase)
            .collect();
        assert_eq!(phases, [Phase::Stop], "{more}");
    }
    assert_eq!(wired.log(), [""; 0]);
    wired.assert_nowhere("PLANTED");
    wired.assert_nowhere(ID);
}

// REQ-CAPTURE-004, REQ-PRIV-004 (D107): one event per repository, with every workspace in that repository.
// A ninth distinct absolute path would leave the list incomplete. No extra Git lookup is allowed.
// model: Workspaces.OnlyWholeEvents
#[test]
fn an_event_is_recorded_for_each_repository_of_eight_paths() {
    let (one, two) = (Wired::new("sha1"), Wired::new("sha1"));
    let without = Fixture::new("sha1");
    let before = crate::everything(&without.code);
    let nowhere = TempDir::new();
    let nowhere = nowhere.path().to_str().unwrap();
    let sub = format!("{}/sub", one.code());
    let cwds = |wired: &Wired| {
        let told = told(wired).into_iter();
        told.map(|(_, _, cwd)| cwd).collect::<Vec<_>>()
    };
    let said = |paths: &str| {
        call(nowhere, &HOOK, &[], stop(paths).as_bytes());
        (cwds(&one), cwds(&two))
    };
    let (a, b) = (one.code().to_string(), two.code().to_string());
    let none = || Vec::<String>::new();
    assert_eq!(said(&list(&[&a, &b])), (vec![a.clone()], vec![b.clone()]));
    // Two paths in one repository are two directories of the session. One path twice is one.
    let twice = list(&[&sub, &a, &sub]);
    assert_eq!(said(&twice), (vec![a.clone(), sub.clone()], none()));
    let others = [
        nowhere,
        &without.code,
        "/no/such/directory",
        "relative",
        "",
        ".",
        "~",
    ];
    let mut paths = others.to_vec();
    paths.push(&a);
    assert_eq!(said(&list(&paths)), (vec![a.clone()], none()));
    paths.push(&b);
    assert_eq!(said(&list(&paths)), (none(), none()));
    assert_eq!(one.log(), ["hook-agent input"]);
    fs::remove_file(one.at("log")).unwrap();
    assert_eq!(said(&list(&others)), (none(), none()));
    let odd = format!("[7,null,{{}},[\"{b}\"],\"{b}\"]");
    assert_eq!(said(&odd), (none(), vec![b.clone()]));
    for no_paths in ["[]", "null", "{}", &format!("\"{a}\"")] {
        assert_eq!(said(no_paths), (none(), none()), "{no_paths}");
    }
    assert_eq!((one.log(), two.log()), (Vec::new(), Vec::new()));
    assert_eq!(crate::everything(&without.code), before);
    assert_eq!(fs::read_dir(nowhere).unwrap().count(), 0);
}

// REQ-PRIV-004, REQ-CAPTURE-004: FORMATS section 5.5, an event says so when the conversation had a place that is not in its
// repository, or that nobody looked at. Two worktrees and a directory are one repository, one that is made inside is another.
#[test]
fn an_event_says_that_the_conversation_was_outside() {
    let (one, two) = (Wired::new("sha1"), Wired::new("sha256"));
    let without = Fixture::new("sha1");
    let dir = TempDir::new();
    let nowhere = dir.path().to_str().unwrap();
    let (a, b) = (one.code().to_string(), two.code().to_string());
    let linked = dir.at("linked");
    git(&a, &["worktree", "add", "-q", "-b", "linked", &linked]);
    let subs: Vec<String> = (0..9).map(|at| format!("{a}/{at}")).collect();
    for sub in &subs {
        fs::create_dir(sub).unwrap();
    }
    let subs: Vec<&str> = subs.iter().map(String::as_str).collect();
    let inner = format!("{a}/inner");
    git(&a, &["init", "-q", &inner]);
    let eight = || subs[..8].to_vec();
    let and = |paths: Vec<&str>, more: &str| list(&[&paths[..], &[more]].concat());
    // The paths, and for each event in the one and in the other repository whether it was outside.
    for (paths, in_one, in_two) in [
        (list(&[&a]), vec![false], vec![]),
        (list(&[&a, &a]), vec![false], vec![]),
        (list(&[&a, subs[0]]), vec![false; 2], vec![]),
        (list(&[&a, &linked]), vec![false; 2], vec![]),
        (list(&[&linked]), vec![false], vec![]),
        (list(&[&a, &b]), vec![true], vec![true]),
        (list(&[&b, &a]), vec![true], vec![true]),
        (list(&[&a, &b, &linked]), vec![true; 2], vec![true]),
        (list(&[&a, nowhere]), vec![true], vec![]),
        (list(&[&a, "/no/such/directory"]), vec![true], vec![]),
        (list(&[&without.code, &a]), vec![true], vec![]),
        (list(&[&a, &inner]), vec![true], vec![]),
        (list(&[&a, "relative"]), vec![true], vec![]),
        (format!("[\"{a}\",null]"), vec![true], vec![]),
        (format!("[7,\"{a}\"]"), vec![true], vec![]),
        // A repeated path needs no more discovery. A further distinct absolute path makes the whole call unsafe.
        (list(&eight()), vec![false; 8], vec![]),
        (and(eight(), subs[3]), vec![false; 8], vec![]),
        (and(eight(), subs[8]), vec![], vec![]),
        (and(eight(), &b), vec![], vec![]),
        (and(eight(), "relative"), vec![true; 8], vec![]),
    ] {
        call(nowhere, &HOOK, &[], stop(&paths).as_bytes());
        for (wired, expected) in [(&one, in_one), (&two, in_two)] {
            let events = wired.take();
            assert_eq!(events.len(), usize::from(!expected.is_empty()), "{paths}");
            let said = events.iter().flat_map(|event| match event.body() {
                Body::Session(session) => session.directories().map(|_| session.is_outside),
                other => panic!("{other:?}"),
            });
            assert_eq!(said.collect::<Vec<_>>(), expected, "{paths}");
            // Nothing says where the other place is.
            for event in &events {
                let text = super::text(event);
                assert!(!text.contains(if wired.code() == a { &b } else { &a }));
                assert!(!text.contains(nowhere) || text.contains(&linked), "{text}");
            }
        }
    }
    assert_eq!(one.log(), ["hook-agent input", "hook-agent input"]);
    assert!(two.log().is_empty());
}

// REQ-PRIV-004: the hooks of the other agents name one directory, whatever else is in the input.
#[test]
fn the_other_agents_say_nothing_of_a_place_outside() {
    let wired = Wired::new("sha1");
    for (provider, name) in [
        ("claude-code", "claude-code-stop.json"),
        ("codex", "codex-stop.json"),
    ] {
        let own = String::from_utf8(input(name, wired.code())).unwrap();
        let more = "{\"outside\":true,\"workspacePaths\":[\"/elsewhere\",\"x\"],";
        for input in [own.clone(), own.replacen('{', more, 1)] {
            call("/", &["agent", provider], &[], input.as_bytes());
            let events = wired.take();
            assert_eq!(events.len(), 1, "{provider}");
            assert!(!super::text(&events[0]).contains("outside"), "{provider}");
        }
    }
}

/// The directory of each event since the last look, and whether the conversation was outside.
fn places(wired: &Wired) -> Vec<(String, bool)> {
    let events = wired.take().into_iter();
    let places = events.map(|event| match event.body() {
        Body::Session(session) => (session.cwd.as_str().to_string(), session.is_outside),
        other => panic!("{other:?}"),
    });
    places.collect()
}

// REQ-PRIV-004, REQ-CAPTURE-004, REQ-CAPTURE-001, REQ-CAPTURE-002 (ARCHITECTURE section 7.1): the repository that the
// environment of the agent names is not that of a path in its input.
#[test]
fn the_paths_say_where_the_agent_works_and_not_the_environment() {
    let (one, two) = (Wired::new("sha1"), Wired::new("sha256"));
    let dir = TempDir::new();
    let plain = dir.path().to_str().unwrap();
    let (a, b) = (one.code(), two.code());
    let git_dir = format!("{a}/.git");
    let with_tree = [("GIT_DIR", git_dir.as_str()), ("GIT_WORK_TREE", a)];
    let expected = |places: &[(&str, bool)]| {
        let places = places.iter();
        places
            .map(|(place, is_outside)| (place.to_string(), *is_outside))
            .collect::<Vec<_>>()
    };
    for path in super::paths() {
        for env in [&with_tree[..1], &with_tree] {
            let env = [&[("PATH", path.as_str())], env].concat();
            for (paths, in_one, in_two) in [
                (&[a, b][..], &[(a, true)][..], &[(b, true)][..]),
                (&[b, a], &[(a, true)], &[(b, true)]),
                (&[a, plain], &[(a, true)], &[]),
                (&[plain, a], &[(a, true)], &[]),
                (&[a], &[(a, false)], &[]),
                (&[b], &[], &[(b, false)]),
                (&[plain], &[], &[]),
            ] {
                call(plain, &HOOK, &env, stop(&list(paths)).as_bytes());
                let found = (places(&one), places(&two));
                assert_eq!(found, (expected(in_one), expected(in_two)), "{paths:?}");
            }
            for (provider, name) in [
                ("claude-code", "claude-code-stop.json"),
                ("codex", "codex-stop.json"),
            ] {
                for (cwd, in_one, in_two) in [
                    (a, &[(a, false)][..], &[][..]),
                    (b, &[], &[(b, false)]),
                    (plain, &[], &[]),
                ] {
                    call(a, &["agent", provider], &env, &input(name, cwd));
                    let found = (places(&one), places(&two));
                    assert_eq!(found, (expected(in_one), expected(in_two)), "{provider}");
                }
            }
        }
    }
    assert_eq!((one.log(), two.log()), (Vec::new(), Vec::new()));
}

// REQ-PRIV-004, REQ-CAPTURE-004: Git names the repository in the environment of an alias, and of the editor of a commit in a
// linked worktree. An agent that is started there works on all of its paths all the same.
#[test]
fn an_agent_that_git_started_works_on_all_of_its_paths() {
    let (one, two) = (Wired::new("sha1"), Wired::new("sha1"));
    let without = Fixture::new("sha1");
    let dir = TempDir::new();
    let (linked, input) = (dir.at("linked"), dir.at("input"));
    git(
        one.code(),
        &["worktree", "add", "-q", "-b", "linked", &linked],
    );
    let agent = dir.at("agent");
    let body = format!(
        "#!/bin/sh\n[ -n \"$GIT_DIR\" ] || exit 1\n'{}' hook agent antigravity < '{input}' || exit 1\n[ -z \"$1\" ] || echo one > \"$1\"\n",
        super::PROGRAM
    );
    super::write_program(&agent, &body);
    let alias = format!("alias.agent=!'{agent}'");
    let (b, z) = (two.code(), without.code.as_str());
    let here = linked.as_str();
    for path in super::paths() {
        for (paths, is_outside, in_two) in [
            ([here, z], true, false),
            ([z, here], true, false),
            ([here, b], true, true),
            ([b, here], true, true),
            ([here, one.code()], false, false),
        ] {
            fs::write(&input, stop(&list(&paths))).unwrap();
            let editor = [("PATH", path.as_str()), ("GIT_EDITOR", &agent)];
            for args in [
                &["-c", &alias, "agent"][..],
                &[
                    "-c",
                    "core.hooksPath=/dev/null",
                    "commit",
                    "-q",
                    "--allow-empty",
                ],
            ] {
                super::git_in(here, args, &editor);
                let found = places(&one);
                let is_so = found.iter().all(|(_, outside)| *outside == is_outside);
                assert!(!found.is_empty() && is_so, "{paths:?} {args:?} {found:?}");
                assert_eq!(!places(&two).is_empty(), in_two, "{paths:?} {args:?}");
            }
        }
    }
}

// REQ-CAPTURE-004, REQ-INST-004: the hook is back in a repository when it writes there and starts a drain. A guard of the
// register and the drain are for the repository that it is in, so each has to get its own. Here every drain has something to
// say in the log of its repository.
#[test]
fn each_repository_of_a_conversation_gets_its_own_drain() {
    let [one, two] = ["sha1", "sha256"].map(Fixture::with_store);
    for fixture in [&one, &two] {
        git(
            &fixture.code,
            &["config", "register.maxTranscriptBytes", "x"],
        );
    }
    let paths = list(&[&one.code, &two.code]);
    call("/", &HOOK, &[], stop(&paths).as_bytes());
    for (at, fixture) in [&one, &two].into_iter().enumerate() {
        let log = format!("{}/log", fixture.register());
        let said = || fs::read_to_string(&log).unwrap_or_default();
        wait_until(&format!("the drain of {at}"), || !said().is_empty());
        assert!(said().contains(" drain-capture config"), "{}", said());
    }
}

// REQ-CAPTURE-004, FORMATS section 5.5: only a UUID is a conversation, and one conversation has one key.
#[test]
fn a_conversation_is_a_uuid_in_lower_case() {
    let wired = Wired::new("sha1");
    let whole = stop(&list(&[wired.code()]));
    let upper = whole.replacen(ID, &ID.to_uppercase(), 1);
    assert!(upper.contains(&ID.to_uppercase()));
    call(wired.code(), &HOOK, &[], upper.as_bytes());
    let expected = (
        format!("antigravity:{ID}"),
        Phase::Stop,
        wired.code().to_string(),
    );
    assert_eq!(told(&wired), [expected]);
    assert_eq!(wired.log(), [""; 0]);
    let id = format!("\"{ID}\"");
    for other in [
        "\"\"",
        "\"PLANTED\"",
        "7",
        "null",
        &format!("\"{ID}0\"")[..],
        &format!("\"{}\"", ID.replace('-', "")),
        &format!("\"{}\"", ID.replacen('c', "g", 1)),
        &format!("\"../{ID}\""),
        &format!("\" {ID}\""),
    ] {
        let input = whole.replacen(&id, other, 1);
        assert_ne!(input, whole);
        call(wired.code(), &HOOK, &[], input.as_bytes());
        assert_eq!(told(&wired), [], "{other}");
        assert_eq!(wired.log(), ["hook-agent input"], "{other}");
        wired.assert_nowhere("PLANTED");
        let _ = fs::remove_file(wired.at("log"));
    }
}

// REQ-CAPTURE-008, REQ-NFR-006: what is damaged is noted where the input says that it was, and nothing of it. Where it says
// no place there is none: the working directory is that of `hooks.json`, whatever repository that is in.
#[test]
fn a_damaged_input_of_antigravity_writes_no_event() {
    let wired = Wired::new("sha1");
    let whole = stop(&list(&[wired.code()]));
    let transcript = format!("\"{TRANSCRIPT}\"");
    for (input, is_noted) in [
        (whole.replace(&transcript, "\"PLANTED/x\""), true),
        (whole.replace(&transcript, "7"), true),
        (whole.replace(&transcript, "null"), false),
        (whole.replace("transcriptPath", "PLANTED"), false),
        (stop("[\"PLANTED\"]").replace(ID, "PLANTED"), false),
        (whole.replace("conversationId", "conversation_id"), true),
        (format!("{whole}}}"), false),
        (String::new(), false),
        ("[]".to_string(), false),
        ("{}".to_string(), false),
    ] {
        call(wired.code(), &HOOK, &[], input.as_bytes());
        assert_eq!(wired.events(), [], "{input}");
        let expected: &[&str] = if is_noted { &["hook-agent input"] } else { &[] };
        assert_eq!(wired.log(), expected, "{input}");
        wired.assert_nowhere("PLANTED");
        let _ = fs::remove_file(wired.at("log"));
    }
}

// REQ-NFR-004: one run of Git for each path, and none for an input that is not used.
#[test]
fn antigravity_costs_one_run_of_git_for_each_path() {
    let wired = Wired::new("sha1");
    let dir = TempDir::new();
    let (path, calls) = counting_git(&dir);
    let find = "rev-parse --path-format=absolute --is-bare-repository --show-object-format --git-common-dir --git-dir --show-toplevel";
    let subs: Vec<String> = (0..10).map(|at| format!("{}/{at}", wired.code())).collect();
    for sub in &subs {
        fs::create_dir(sub).unwrap();
    }
    let subs: Vec<&str> = subs.iter().map(String::as_str).collect();
    let env = [("PATH", path.as_str())];
    // How many of the directories are looked at, from the first on.
    for (input, expected) in [
        (stop(&list(&subs[..1])), 1),
        (stop(&list(&subs[..3])), 3),
        (stop(&list(&subs)), 8),
        (stop(&list(&[subs[0]; 9])), 1),
        (stop(&list(&subs)).replace(TRANSCRIPT, "x"), 1),
        (stop("[]"), 0),
        (stop("[\"x\"]"), 0),
    ] {
        let hook = format!("{} ", call("/", &HOOK, &env, input.as_bytes()));
        let ran = fs::read_to_string(&calls).unwrap_or_default();
        let mut ran: Vec<&str> = ran
            .lines()
            .filter_map(|line| line.strip_prefix(&hook))
            .collect();
        // They run at the same time.
        ran.sort_unstable();
        let expected = subs[..expected].iter();
        let expected: Vec<String> = expected.map(|sub| format!("-C {sub} {find}")).collect();
        assert_eq!(ran, expected);
    }
}

// REQ-CAPTURE-004, REQ-CAPTURE-008: Grok Build runs the hooks of Claude Code's settings. It says who it is in the input or in
// the environment, and its sessions are none of Claude Code.
#[test]
fn a_hook_of_claude_code_ignores_another_program() {
    let wired = Wired::new("sha1");
    let own = String::from_utf8(input("claude-code-stop.json", wired.code())).unwrap();
    let with = |member: &str| own.replacen('{', &format!("{{{member},"), 1);
    let grok = format!(
        "{{\"hookEventName\":\"stop\",\"sessionId\":\"{SESSION}\",\"cwd\":\"{0}\",\"workspaceRoot\":\"{0}\",\"timestamp\":\"PLANTED\"}}",
        wired.code()
    );
    let hook = ["agent", "claude-code"];
    for (what, env, input) in [
        ("the key", &[][..], with("\"cursor_version\":\"1.2\"")),
        (
            "the key without a value",
            &[],
            with("\"cursor_version\":null"),
        ),
        ("the editor", &[("CURSOR_VERSION", "1.2")], own.clone()),
        ("an empty variable", &[("CURSOR_VERSION", "")], own.clone()),
        ("the terminal", &[("GROK_HOOK_EVENT", "Stop")], own.clone()),
        ("another input", &[], grok.clone()),
        ("both", &[("GROK_HOOK_EVENT", "stop")], grok),
        // Nothing is said of an input that is not for us either.
        ("no input", &[("CURSOR_VERSION", "1.2")], String::new()),
    ] {
        call(wired.code(), &hook, env, input.as_bytes());
        assert_eq!(wired.events(), [], "{what}");
        assert_eq!(wired.log(), [""; 0], "{what}");
    }
    // Neither the name of the key somewhere else nor another variable is a sign.
    for (env, input) in [
        (&[][..], own.clone()),
        (&[], with("\"x\":{\"cursor_version\":1}")),
        (&[("CURSOR_PROJECT_DIR", "/x"), ("GROK", "1")], own.clone()),
    ] {
        call(wired.code(), &hook, env, input.as_bytes());
        assert_eq!(wired.take().len(), 1);
    }
    // No program is known to run the hooks of the others.
    let env = [("CURSOR_VERSION", "1"), ("GROK_HOOK_EVENT", "stop")];
    for (provider, name) in [
        ("codex", "codex-stop.json"),
        ("antigravity", "antigravity-stop.json"),
    ] {
        let input = input(name, wired.code());
        call(wired.code(), &["agent", provider], &env, &input);
        assert_eq!(wired.take().len(), 1, "{provider}");
    }
    assert_eq!(wired.log(), [""; 0]);
}

/// What the hook takes for one path and for eight, each in a repository of its own. Run by hand:
/// `GITREGISTER_MEASURE=1 cargo test --release -p gitregister --test cli hook::antigravity::the_cost -- --nocapture`.
#[test]
fn the_cost_of_the_paths() {
    if std::env::var_os("GITREGISTER_MEASURE").is_none() {
        return;
    }
    let all: Vec<Wired> = (0..8).map(|_| Wired::new("sha1")).collect();
    let paths: Vec<&str> = all.iter().map(Wired::code).collect();
    let own = input("claude-code-stop.json", paths[0]);
    let cases = [
        ("claude-code", "claude-code", own),
        (
            "antigravity, one path",
            "antigravity",
            stop(&list(&paths[..1])).into_bytes(),
        ),
        (
            "antigravity, eight paths",
            "antigravity",
            stop(&list(&paths)).into_bytes(),
        ),
    ];
    for (what, provider, input) in cases {
        let mut took: Vec<_> = (0..41)
            .map(|_| {
                let hook = command(super::PROGRAM, "/", &["hook", "agent", provider], &[]);
                let start = std::time::Instant::now();
                assert_silent(hook, &input);
                start.elapsed()
            })
            .collect();
        took.sort();
        println!("{what}: median {:?}, slowest {:?}", took[20], took[40]);
    }
    assert!(!git(paths[0], &["rev-parse", "HEAD"]).is_empty());
}

// REQ-CAPTURE-004, REQ-NFR-004, REQ-PRIV-004 (D107): the transcript path fits in a singleton event.
// The other repository needs two paths and is too large. Neither a partial file nor a lost neighbour is safe.
// model: Workspaces.OnlyWholeEvents
// model: Workspaces.OtherRepositoryStillGetsItsEvent
#[test]
fn a_large_group_is_never_split_and_its_neighbour_still_gets_a_file() {
    let (one, two) = (Wired::new("sha1"), Wired::new("sha256"));
    let a = format!("{}/{}", one.code(), "a".repeat(220));
    let b = format!("{}/{}", one.code(), "b".repeat(220));
    for path in [&a, &b] {
        fs::create_dir(path).unwrap();
    }
    let other = two.code();
    let long = format!("/{}", "x".repeat(65_000));
    for paths in [[&a[..], &b[..], other], [other, &b[..], &a[..]]] {
        let input = stop(&list(&paths)).replace(TRANSCRIPT, &long);
        call("/", &HOOK, &[], input.as_bytes());
        assert!(one.take().is_empty());
        assert_eq!(places(&two), [(other.to_string(), true)]);
    }
    let log = fs::read_to_string(one.at("log")).unwrap();
    assert_eq!(log.lines().count(), 2);
    assert!(
        log.lines()
            .all(|line| line.ends_with(" hook-agent too-large")),
        "{log}"
    );
    assert!(two.log().is_empty());
}

// REQ-CAPTURE-004, REQ-PRIV-004 (D107): inject a publication failure in each position. A group found in a
// second repository must be complete and mixed even if the first group could not be published.
// model: Workspaces.OtherRepositoryStillGetsItsEvent
// model: Workspaces.OnlyWholeEvents
#[test]
fn one_repository_can_refuse_a_group_without_stopping_the_next() {
    let (one, two) = (Wired::new("sha1"), Wired::new("sha256"));
    let sub = format!("{}/sub", two.code());
    let (a, b) = (one.code(), two.code());
    if fs::exists(one.at("events")).unwrap() {
        fs::rename(one.at("events"), one.at("saved")).unwrap();
    }
    fs::write(one.at("events"), b"busy").unwrap();
    for paths in [[a, b, &sub], [&sub, a, b], [b, &sub, a]] {
        call("/", &HOOK, &[], stop(&list(&paths)).as_bytes());
        assert_eq!(fs::read(one.at("events")).unwrap(), b"busy");
        let events = two.take();
        assert_eq!(events.len(), 1);
        let Body::Session(session) = events[0].body() else {
            panic!("conversation");
        };
        let mut directories = session.directories().map(|path| path.as_str());
        assert_eq!(directories.next(), Some(b));
        assert_eq!(directories.next(), Some(sub.as_str()));
        assert!(directories.next().is_none() && session.is_outside);
    }
}
