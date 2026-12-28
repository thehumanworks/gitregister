//! `verify` and `repair`, written from the specification before the commands existed. Damage is made with plain Git.

use std::path::Path;

use e2e::reading::{published, signing_key};
use e2e::{Files, Format, Repo, Run, Sandbox, Started, Store, Transcript, link_record, text};

const SESSION: &str = "my-agent:run_1";
const AGENT: &str = r#""kind":"agent","evidence":["env:my-agent"]"#;
const LEDGER: &str = "refs/register/ledger";
/// The copy of the ledger that was fetched from the remote `origin`.
const COPY: &str = "refs/register/remotes/origin/ledger";
const RESULTS: [&str; 4] = ["structure", "history", "signatures", "content"];

/// A repository with one session of two states and one link.
fn recorded(sandbox: &Sandbox) -> Repo {
    let repo = sandbox.registered("code");
    let transcript = Transcript::new("my-agent", "run_1")
        .cwd(&repo.dir)
        .prompt("Hello");
    repo.register(&["import", &transcript.save(&sandbox.path("t.jsonl"))])
        .ok();
    repo.register(&[
        "import",
        &transcript.response("Hi").save(&sandbox.path("t.jsonl")),
    ])
    .ok();
    repo.store()
        .add_records(&[link_record(&repo.head(), SESSION, 1_766_430_000, AGENT)]);
    repo.store().assert_sound();
    repo
}

/// What `verify` says about one of its four results: `pass`, `fail` or `not checked`. It reads the first line that names
/// the result and has one of the three words.
#[track_caller]
fn result(run: &Run, name: &str) -> &'static str {
    let out = run.out().to_lowercase();
    for line in out.lines().filter(|line| line.contains(name)) {
        for word in ["not checked", "fail", "pass"] {
            if line.contains(word) {
                return word;
            }
        }
    }
    panic!(
        "verify does not give a result for {name}\n{}",
        run.describe()
    );
}

/// The files of the session's tree and the time of its commit.
fn session_files(store: &Store) -> (Files, u64) {
    let refs = store.refs();
    let commit = refs
        .iter()
        .find(|(name, _)| name.contains("/sessions/"))
        .expect("a session ref")
        .1;
    (
        store.files(commit),
        store.snapshot(SESSION).manifest.at("ended").number(),
    )
}

// ---------------------------------------------------------------------------------------------------------- verify

// REQ-LEDGER-003: an auditor would not learn which of the four was looked at, or read "pass" where nothing was checked.
#[test]
fn verify_reports_four_results_for_a_good_register() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    for args in [&["verify"][..], &["verify", "--full"]] {
        let run = repo.register_watched(args);
        run.ok();
        let results = RESULTS.map(|name| result(&run, name));
        // Nothing asks for signatures, so they were not checked, and that is said.
        assert_eq!(
            results,
            ["pass", "pass", "not checked", "pass"],
            "{}",
            run.describe()
        );
    }
    let run = repo.register_watched(&["verify", "--json"]);
    let document = run.ok().json();
    assert_eq!(document.get("error"), None);
    for name in RESULTS {
        assert!(run.out().contains(name), "no {name}\n{}", run.describe());
    }
}

// REQ-LEDGER-003, REQ-LEDGER-004: a policy that asks for signatures would pass without any, or would refuse those of
// people that the user trusts. The publications are made with plain Git, as `sync` of other clones leaves them.
#[test]
fn verify_can_require_signatures() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let required = &["verify", "--require-signed"][..];
    let run = repo.register_watched(required);
    // Nothing was published yet, so there is no commit to look at; what must not happen is a silent pass.
    assert_eq!(result(&run, "signatures"), "not checked");
    run.ok();

    let remote = sandbox.bare("remote.git", Format::Sha1);
    let publish = |key: Option<&Path>, parent: Option<&str>| {
        let commit = published(&repo, key, parent);
        let url = text(&remote.dir);
        let store = repo.store();
        store.git(&["push", "-q", url, &format!("{commit}:{LEDGER}")]);
        store.git(&["fetch", "-q", url, &format!("{LEDGER}:{COPY}")]);
        commit
    };
    let (key, line) = signing_key(&sandbox, "good");
    let (other, _) = signing_key(&sandbox, "other");
    let signers = sandbox.file("signers", line);
    repo.git(&["config", "gpg.ssh.allowedSignersFile", &signers]);

    let first = publish(Some(&key), None);
    let run = repo.register_watched(required);
    run.ok();
    assert_eq!(result(&run, "signatures"), "pass", "{}", run.describe());

    // One without a signature, and one by somebody that the user does not know: each is named, and the good one is not.
    let unsigned = publish(None, Some(&first));
    let unknown = publish(Some(&other), Some(&unsigned));
    let run = repo.register_watched(required);
    assert_eq!(run.status, Some(1), "{}", run.describe());
    assert_eq!(result(&run, "signatures"), "fail");
    for (commit, is_named) in [(&first, false), (&unsigned, true), (&unknown, true)] {
        assert_eq!(run.out().contains(commit.as_str()), is_named, "{commit}");
    }

    // Without the option the configuration says whether signatures are asked for.
    let run = repo.register_watched(&["verify"]);
    run.ok();
    assert_eq!(result(&run, "signatures"), "not checked");
    repo.git(&["config", "register.sign", "true"]);
    let run = repo.register_watched(&["verify", "--full"]);
    assert_eq!(run.status, Some(1), "{}", run.describe());
    assert_eq!(result(&run, "signatures"), "fail");
}

// REQ-LEDGER-006: a team that began to sign later would have a red check for good, or one that is green because it forgot to look:
// the note of a good check must not hold when the setting is gone, and nobody but the repository may say what is left out.
#[test]
fn verify_leaves_out_what_was_published_before_the_team_signed() {
    for format in [Format::Sha1, Format::Sha256] {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo_with("code", format);
        repo.register(&["init"]).ok();
        repo.store()
            .add_records(&[link_record(&repo.head(), SESSION, 1_766_430_000, AGENT)]);
        let (key, line) = signing_key(&sandbox, "good");
        let signers = sandbox.file("signers", line);
        repo.git(&["config", "gpg.ssh.allowedSignersFile", &signers]);
        repo.git(&["config", "register.sign", "true"]);
        let publish = |key: Option<&Path>, parent: Option<&String>| {
            let commit = published(&repo, key, parent.map(String::as_str));
            repo.store().git(&["update-ref", COPY, &commit]);
            commit
        };
        let mut line: Vec<String> = Vec::new();
        for key in [None, None, None, Some(&key), Some(&key)] {
            line.push(publish(key.map(|key| key.as_path()), line.last()));
        }
        let verify = |expected: i32| {
            let run = repo.register_watched(&["verify"]);
            assert_eq!(run.status, Some(expected), "{}", run.describe());
            run
        };
        let named = |run: &Run, commits: &[String]| {
            for commit in &line {
                let is_named = run.out().contains(&format!("  {commit} (origin)"));
                assert_eq!(is_named, commits.contains(commit), "{}", run.describe());
            }
        };

        let red = verify(1);
        named(&red, &line[..3]);
        let out = red.out();
        let command = out.lines().find_map(|line| line.split_once("check: "));
        let command = command.expect("a command that sets the key").1;
        assert!(command.starts_with("git config --local "), "{command}");
        assert!(command.ends_with(&line[2]), "{command}");
        let mut shell = repo.env.command("sh", &repo.dir);
        shell.args(["-c", command]);
        Started::new(shell, b"").wait().ok();
        let green = verify(0);
        assert_eq!(result(&green, "signatures"), "pass");
        assert!(
            green.out().contains("; 3 left out by signedFrom\n"),
            "{}",
            green.describe()
        );
        let document = repo.register_watched(&["verify", "--json"]).ok().json();
        assert_eq!(document.at("signatures").at("leftOut").number(), 3);

        // Gone, moved, of no use, and from somewhere else.
        let setting = "register.origin.signedFrom";
        repo.git(&["config", "--local", "--unset", setting]);
        named(&verify(1), &line[..3]);
        repo.git(&["config", "--local", setting, &line[0]]);
        let run = verify(1);
        named(&run, &line[1..3]);
        // Who has named a commit is not told to name a later one.
        assert!(!run.out().contains("git config"), "{}", run.describe());
        repo.git(&["config", "--local", setting, &repo.head()]);
        let run = verify(2);
        assert_eq!(result(&run, "signatures"), "not checked");
        assert!(run.err().contains(setting), "{}", run.describe());
        repo.git(&["config", "--local", "--unset", setting]);
        // That signing is required comes from the same file, so it was read. It is no `git config --global`: the file of the
        // user is `/dev/null` in the sandbox, and Git would put another file in its place.
        repo.git(&["config", "--local", "--unset", "register.sign"]);
        let last = &line[2];
        let user = format!("[register]\n\tsign\n[register \"origin\"]\n\tsignedFrom = {last}\n");
        let user = sandbox.file("user", user);
        let variables = [("GIT_CONFIG_GLOBAL", user.as_str())];
        let run = repo.env.register_with(&repo.dir, &["verify"], &variables);
        assert_eq!(run.status, Some(1), "{}", run.describe());
        named(&run, &line[..3]);
        repo.git(&["config", "register.sign", "true"]);

        // Somebody publishes without a key on top of what is signed: nobody is told to wave it through.
        repo.git(&["config", "--local", setting, &line[2]]);
        verify(0);
        let bare = publish(None, line.last());
        let run = verify(1);
        assert!(
            run.out().contains(&bare) && !run.out().contains("git config"),
            "{}",
            run.describe()
        );
    }
}

// REQ-LEDGER-003, REQ-STORE-003: an auditor would need a working tree, or another object format would break the check.
#[test]
fn verify_works_in_every_kind_of_repository() {
    let sandbox = Sandbox::new();
    let sha256 = sandbox.repo_with("sha256", Format::Sha256);
    let main = sandbox.repo("main");
    let bare = sandbox.clone_of(&main, "bare.git", &["--bare"]);
    let shallow = sandbox.clone_of(&main, "shallow", &["--depth=1"]);
    let linked = sandbox.worktree(&main, "topic");
    for repo in [&sha256, &bare, &shallow, &linked] {
        repo.register(&["init"]).ok();
        repo.store()
            .add_records(&[link_record(&repo.head(), SESSION, 1_766_430_000, AGENT)]);
        let run = repo.register_watched(&["verify"]);
        run.ok();
        assert_eq!(result(&run, "structure"), "pass");
    }
}

// REQ-LEDGER-003, REQ-STORE-006: a record that somebody changed by hand would pass.
#[test]
fn verify_finds_a_record_that_breaks_a_rule() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let store = repo.store();
    let good = store.ledger_head().unwrap();
    let head = repo.head();
    let (path, bytes) = link_record(&head, "my-agent:run_2", 1_766_430_001, AGENT);
    let entry = store.records("sessions").remove(0);
    let conflicting = entry
        .1
        .canonical()
        .replace("\"prompts\":1", "\"prompts\":99")
        .into_bytes();
    let (_, short, id) = {
        let mut parts = entry.0.split('/');
        (
            parts.next().unwrap(),
            parts.next().unwrap().to_string(),
            parts.next().unwrap().to_string(),
        )
    };
    let cases: [(&str, String, Vec<u8>); 6] = [
        (
            "not at the path of its hash",
            path.replace(&path[path.len() - 4..], "0000"),
            bytes.clone(),
        ),
        (
            "not canonical",
            hashed(
                &format!("links/{}/{head}", &head[..2]),
                &[&bytes[..], b"\n"].concat(),
            ),
            [&bytes[..], b"\n"].concat(),
        ),
        (
            "an unknown key",
            {
                let changed = String::from_utf8(bytes.clone())
                    .unwrap()
                    .replace("\"at\":", "\"about\":1,\"at\":");
                hashed(&format!("links/{}/{head}", &head[..2]), changed.as_bytes())
            },
            String::from_utf8(bytes.clone())
                .unwrap()
                .replace("\"at\":", "\"about\":1,\"at\":")
                .into_bytes(),
        ),
        (
            "another commit's directory",
            format!(
                "links/00/{}/{}",
                "0".repeat(40),
                path.rsplit('/').next().unwrap()
            ),
            bytes.clone(),
        ),
        (
            "a path of unknown shape",
            "links/readme".to_string(),
            b"x".to_vec(),
        ),
        (
            "two entries for one snapshot",
            hashed(&format!("sessions/{short}/{id}"), &conflicting),
            conflicting,
        ),
    ];
    for (what, path, bytes) in cases {
        store.add_records(&[(path.clone(), bytes)]);
        let run = repo.register_watched(&["verify"]);
        assert_eq!(
            (run.status, result(&run, "structure")),
            (Some(1), "fail"),
            "{what}\n{}",
            run.describe()
        );
        // Each problem is named: by an ID or a word of its path, or by the snapshot that has two entries.
        let snapshot = entry.1.at("snapshot").text();
        let is_named = path
            .split('/')
            .chain([snapshot])
            .any(|part| part.len() > 5 && run.all().contains(&part[..part.len().min(7)]));
        assert!(is_named, "{what}: {path} is not named\n{}", run.describe());
        let json = repo.register(&["verify", "--json"]);
        assert_eq!(
            json.status(1).json().get("error"),
            None,
            "{what}: status 1 is an answer"
        );
        store.git(&["update-ref", "refs/register/ledger", &good]);
        repo.register(&["verify", "--full"]).ok();
    }
}

/// A path in `dir` that ends in the hash of `bytes`.
fn hashed(dir: &str, bytes: &[u8]) -> String {
    format!("{dir}/{}", e2e::sha256::hex(bytes))
}

// REQ-LEDGER-003, REQ-LEDGER-001: a record that was removed would never be missed.
#[test]
fn verify_finds_a_ledger_commit_that_removes_a_record() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let store = repo.store();
    repo.register(&["verify"]).ok();
    let (path, bytes) = link_record(&repo.head(), SESSION, 1_766_430_000, AGENT);
    store.change("refs/register/ledger", "records", &[(path.clone(), None)]);
    // The tree of the ledger is valid again; only its history tells.
    let run = repo.register_watched(&["verify"]);
    assert_eq!(
        (run.status, result(&run, "history")),
        (Some(1), "fail"),
        "{}",
        run.describe()
    );
    // Putting the record back does not repair the history.
    store.add_records(&[(path, bytes)]);
    let run = repo.register_watched(&["verify", "--full"]);
    assert_eq!(
        (run.status, result(&run, "history")),
        (Some(1), "fail"),
        "{}",
        run.describe()
    );
}

// REQ-LEDGER-003: a transcript that somebody edited would pass as the one that was captured.
#[test]
fn verify_finds_a_transcript_that_was_changed() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let store = repo.store();
    let (good, ended) = session_files(&store);
    let mut changed = good.clone();
    for (path, bytes) in &mut changed {
        if path.ends_with("/transcript") {
            *bytes = String::from_utf8(bytes.clone())
                .unwrap()
                .replace("Hello", "Hallo")
                .into_bytes();
        }
    }
    store.write_session(SESSION, &changed, ended);
    let run = repo.register_watched(&["verify"]);
    assert_eq!(
        (run.status, result(&run, "content")),
        (Some(1), "fail"),
        "{}",
        run.describe()
    );
    assert_eq!(result(&run, "structure"), "pass", "the ledger is as it was");
    store.write_session(SESSION, &good, ended);
    repo.register(&["verify"]).ok();
}

// REQ-LEDGER-003, REQ-NFR-009: a session whose transcript is not here would count as checked.
#[test]
fn verify_says_what_it_could_not_check() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let store = repo.store();
    let name = store
        .refs()
        .into_keys()
        .find(|name| name.contains("/sessions/"))
        .unwrap();
    store.git(&["update-ref", "-d", &name]);
    let run = repo.register_watched(&["verify"]);
    run.ok();
    assert_eq!(result(&run, "content"), "not checked", "{}", run.describe());
    // "listed by count" (ARCHITECTURE §5.8).
    let line = run
        .out()
        .to_lowercase()
        .lines()
        .find(|line| line.contains("content"))
        .unwrap()
        .to_string();
    assert!(
        line.contains('1'),
        "the number of sessions is not said: {line}"
    );
}

// REQ-LEDGER-003, REQ-NFR-007: a record of a later version would be called damage, or pass without a word.
#[test]
fn verify_keeps_a_newer_format_apart() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let head = repo.head();
    let (_, bytes) = link_record(
        &head,
        SESSION,
        1_766_430_000,
        r#""kind":"agent","evidence":[],"mood":"new""#,
    );
    let newer = String::from_utf8(bytes)
        .unwrap()
        .replace("\"v\":1", "\"v\":2")
        .into_bytes();
    repo.store().add_records(&[(
        hashed(&format!("links/{}/{head}", &head[..2]), &newer),
        newer,
    )]);
    let run = repo.register_watched(&["verify"]);
    run.ok().says("newer format");
    assert_eq!(result(&run, "structure"), "pass");
}

// REQ-LEDGER-003, REQ-INST-005: a CI job in a clone without a register would be green.
#[test]
fn verify_and_repair_without_a_store() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    for command in ["verify", "repair"] {
        let run = repo.register_watched(&[command]);
        run.refused(2);
        assert!(!run.err().contains("no command"), "{}", run.describe());
        assert!(!repo.register_dir().exists(), "{command} made a store");
    }
    let json = repo.register(&["verify", "--json"]);
    assert!(
        !json.status(2).json().at("error").text().is_empty(),
        "{}",
        json.describe()
    );
}

// REQ-INST-005: the help would not name what the specification gives these commands.
#[test]
fn verify_and_repair_have_help() {
    let sandbox = Sandbox::new();
    let dir = sandbox.path("home");
    let commands: [(&str, &[&str]); 2] = [
        ("verify", &["--full", "--require-signed", "--json"]),
        ("repair", &["--nothing-running"]),
    ];
    for (command, options) in commands {
        let help = sandbox.env.register(&dir, &[command, "--help"]);
        help.ok();
        for option in options {
            assert!(
                help.out().contains(option),
                "no {option}\n{}",
                help.describe()
            );
        }
    }
}

// REQ-INST-005: `git register verify | head` would end with a panic.
#[test]
fn verify_with_a_closed_output() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let run = Started::with_closed_stdout(repo.env.register_command(&repo.dir, &["verify"])).wait();
    assert_eq!(
        (run.status, run.err().as_str()),
        (Some(0), ""),
        "{}",
        run.describe()
    );
}

// ---------------------------------------------------------------------------------------------------------- repair

/// Checks that `repair` kept every record and every snapshot.
#[track_caller]
fn assert_same_content(store: &Store, ledger: &Files, session: &Files) {
    assert_eq!(&store.ledger(), ledger, "the ledger is another one");
    assert_eq!(
        &session_files(store).0,
        session,
        "the session is another one"
    );
    store.assert_sound();
}

// REQ-INST-006, REQ-STORE-007: what an interrupted writer left would stay until somebody removes it by hand.
#[test]
fn repair_removes_leftovers_and_keeps_the_records() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let store = repo.store();
    let (ledger, session) = (store.ledger(), session_files(&store).0);
    for name in [
        "refs/register/ledger.lock",
        "packed-refs.lock",
        "packed-refs.new",
        "objects/pack/tmp_pack_x1",
        "fast_import_crash_7",
    ] {
        std::fs::write(store.path.join(name), "left behind").unwrap();
    }
    let foreign = store
        .path
        .join(format!("objects/pack/pack-{}.keep", "b".repeat(40)));
    std::fs::write(&foreign, "kept by the backup program\n").unwrap();
    repo.register_watched(&["repair"]).ok();
    assert_eq!(store.leftovers(), Vec::<String>::new());
    assert!(foreign.is_file(), "a file of somebody else was removed");
    assert_same_content(&store, &ledger, &session);
    // Again, and with the word that nothing else is running.
    repo.register_watched(&["repair"]).ok();
    repo.register_watched(&["repair", "--nothing-running"]).ok();
    assert_same_content(&store, &ledger, &session);
}

/// Refs under `refs/register/tmp/` with names that this version gives no temporary ref (ARCHITECTURE §5.1, "Leftovers").
const OTHER_REFS: [&str; 2] = ["refs/register/tmp/deep/er", "refs/register/tmp/ledger"];

fn plant_other_refs(store: &Store) {
    let head = store.ledger_head().expect("a ledger");
    for name in OTHER_REFS {
        store.git(&["update-ref", name, &head]);
    }
}

/// Checks that `after` has a line which `before` does not have and which gives the number of `OTHER_REFS`. The
/// specification says "count and mention" and fixes no words.
#[track_caller]
fn assert_counts_the_other_refs(before: &Run, after: &Run) {
    let (before, out) = (before.out(), after.out());
    let is_said = out
        .lines()
        .filter(|line| !before.lines().any(|earlier| earlier == *line))
        .flat_map(str::split_whitespace)
        .any(|word| word.trim_matches(|c: char| !c.is_alphanumeric()) == "2");
    assert!(
        is_said,
        "the two refs are not counted\n{}",
        after.describe()
    );
}

// REQ-STORE-007, REQ-NFR-007: a capture would remove a ref that a newer version is using, or the person would never hear that
// something is there which no writer removes.
#[test]
fn a_write_keeps_temporary_refs_of_another_shape_and_doctor_counts_them() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let store = repo.store();
    let clean = repo.register(&["doctor"]);
    plant_other_refs(&store);
    let planted = store.refs();
    assert_counts_the_other_refs(&clean, &repo.register_watched(&["doctor"]));
    let later = Transcript::new("my-agent", "run_2").prompt("Hello");
    repo.register_watched(&["import", &later.save(&sandbox.path("2.jsonl"))])
        .ok();
    assert_eq!(store.snapshot(&later.key()).text(), later.text());
    for name in OTHER_REFS {
        assert_eq!(store.refs().get(name), planted.get(name), "{name}");
    }
    assert_eq!(store.leftovers(), OTHER_REFS, "nothing but the two refs");
    assert_counts_the_other_refs(&clean, &repo.register_watched(&["doctor"]));
    // Without the two, which the check of the harness does not accept, the store is sound.
    for name in OTHER_REFS {
        store.git(&["update-ref", "-d", name]);
    }
    store.assert_sound();
}

// REQ-INST-006, REQ-STORE-007: `repair` would remove what a newer version or a person made, on the person's word or without it, or say
// nothing about it (DECISIONS D101).
#[test]
fn repair_leaves_temporary_refs_of_another_shape_and_counts_them() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let store = repo.store();
    let (ledger, session, refs) = (store.ledger(), session_files(&store).0, store.refs());
    let foreign = store
        .path
        .join(format!("objects/pack/pack-{}.keep", "b".repeat(40)));
    std::fs::write(&foreign, "kept by the backup program\n").unwrap();
    // The second run has nothing left to do, so what the later ones say beyond it is about the refs.
    repo.register(&["repair"]).ok();
    let clean = repo.register(&["repair"]);
    clean.ok();
    plant_other_refs(&store);
    let planted = store.refs();
    for arguments in [&["repair"][..], &["repair", "--nothing-running"]] {
        let run = repo.register_watched(arguments);
        run.ok();
        assert_counts_the_other_refs(&clean, &run);
        assert_eq!(store.refs(), planted, "{arguments:?} changed a ref");
    }
    assert!(foreign.is_file(), "a file of somebody else was removed");
    // Without the two, which the check of the harness does not accept, the store is sound.
    for name in OTHER_REFS {
        store.git(&["update-ref", "-d", name]);
    }
    assert_eq!(store.refs(), refs);
    assert_same_content(&store, &ledger, &session);
}

// REQ-INST-006: a store that only grows by single records would fill with small files (ARCHITECTURE §5.1, "Packing").
#[test]
fn repair_packs_the_store() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let store = repo.store();
    let (ledger, session) = (store.ledger(), session_files(&store).0);
    let loose = || {
        store
            .git(&["count-objects"])
            .split(' ')
            .next()
            .unwrap()
            .parse::<u64>()
            .unwrap()
    };
    let before = loose();
    repo.register_watched(&["repair"]).ok();
    // What is reachable is in a pack. An earlier session commit is not reachable and may stay loose for two weeks.
    assert!(
        loose() < before,
        "{} loose objects before, {} after",
        before,
        loose()
    );
    let packs = store.git(&["count-objects", "-v"]);
    assert!(!packs.contains("packs: 0"), "{packs}");
    assert_same_content(&store, &ledger, &session);
}

// REQ-INST-006: local state that was lost or damaged would make commands fail, or a capture be made twice.
#[test]
fn repair_after_the_local_state_was_lost() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let store = repo.store();
    let (ledger, session) = (store.ledger(), session_files(&store).0);
    let state = store.register.join("state");
    for entry in std::fs::read_dir(state.join("captured")).unwrap() {
        std::fs::write(entry.unwrap().path(), "{damaged").unwrap();
    }
    repo.register_watched(&["repair"]).ok();
    repo.register(&["import", text(&sandbox.path("t.jsonl"))])
        .ok();
    assert_same_content(&store, &ledger, &session);
    std::fs::remove_dir_all(&state).unwrap();
    repo.register_watched(&["repair"]).ok();
    repo.register(&["import", text(&sandbox.path("t.jsonl"))])
        .ok();
    assert_same_content(&store, &ledger, &session);
}

// REQ-INST-006, REQ-STORE-007: a repair while an agent records would destroy what the agent writes.
#[test]
fn repair_beside_writers() {
    let sandbox = Sandbox::new();
    let repo = recorded(&sandbox);
    let transcripts: Vec<Transcript> = (0..4)
        .map(|n| {
            Transcript::new("my-agent", &format!("new_{n}"))
                .cwd(&repo.dir)
                .prompt("Hello")
        })
        .collect();
    let started: Vec<(Started, Vec<String>)> = transcripts
        .iter()
        .enumerate()
        .flat_map(|(n, transcript)| {
            let file = transcript.save(&sandbox.path(&format!("new_{n}.jsonl")));
            [vec!["import".to_string(), file], vec!["repair".to_string()]]
        })
        .map(|args| {
            let words: Vec<&str> = args.iter().map(String::as_str).collect();
            (repo.start(&words), args)
        })
        .collect();
    repo.finish_all(started);
    for transcript in &transcripts {
        assert_eq!(
            repo.store().snapshot(&transcript.key()).text(),
            transcript.text()
        );
    }
    repo.store().assert_sound();
}
