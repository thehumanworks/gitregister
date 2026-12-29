//! The harness checked against the reference vectors and against damage made by hand. A harness that cannot see a
//! difference would make every other test pass. These tests are about the harness, so they name no requirement.

use std::process::Command;

use e2e::{
    Change, Format, Json, Sandbox, Transcript, ceiling, copy_program, fake, put_program,
    session_id, sha256,
};

fn vector(name: &str) -> String {
    let path = format!(
        "{}/../../docs/spec/vectors/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|why| panic!("{path}: {why}"))
}

fn from_hex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn the_hash_agrees_with_the_reference_vectors() {
    let mut count = 0;
    for line in vector("sha256.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let (input, expected) = line.split_once(' ').expect("two columns");
        let input = if input == "-" {
            Vec::new()
        } else {
            from_hex(input)
        };
        assert_eq!(sha256::hex(&input), expected, "{} bytes", input.len());
        count += 1;
    }
    assert!(count > 200, "only {count} vectors");
}

#[test]
fn session_ids_agree_with_the_reference_vectors() {
    let vectors = Json::parse(&vector("ids.json")).expect("JSON");
    for session in vectors.at("sessions").items() {
        assert_eq!(
            session_id(session.at("session_key").text()),
            session.at("session_id").text()
        );
    }
}

#[test]
fn records_have_the_paths_of_the_reference_vectors() {
    // The example of FORMATS §3.1.
    let (path, bytes) = e2e::link_record(
        "3f786850e387550fdab836ed7e6dc881de23001b",
        "claude-code:5f0c2a9e-7b1d-4c3a-9e2f-0a1b2c3d4e5f",
        1_766_430_000,
        r#""kind":"agent","evidence":["env:claude-code","files:3","tool-commit"]"#,
    );
    assert_eq!(
        path,
        "links/3f/3f786850e387550fdab836ed7e6dc881de23001b/8e8adbe57ca2d82cecfa88518678045e9c0a81a5244dda1cab3c1e494313d8e2"
    );
    assert_eq!(bytes.first(), Some(&b'{'));
}

#[test]
fn a_picture_shows_every_kind_of_change() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    repo.make_messy();
    let before = repo.picture();
    before.assert_same(&repo.picture());
    std::fs::create_dir_all(repo.register_dir()).unwrap();
    std::fs::write(repo.register_dir().join("log"), "x").unwrap();
    before.assert_same(&repo.picture());

    let changes: [(&str, &dyn Fn()); 8] = [
        ("tree new.txt", &|| drop(repo.write("new.txt", "x"))),
        ("tree readme.txt", &|| {
            drop(repo.write("readme.txt", "changed and not staged\n"))
        }),
        ("ref refs/heads/other", &|| {
            drop(repo.git(&["branch", "other"]))
        }),
        ("ref refs/register/x", &|| {
            drop(repo.git(&["update-ref", "refs/register/x", "HEAD"]))
        }),
        ("git index", &|| drop(repo.git(&["add", "new.txt"]))),
        ("config register.trailer", &|| {
            drop(repo.git(&["config", "register.trailer", "true"]))
        }),
        ("ref HEAD", &|| {
            drop(repo.git(&["symbolic-ref", "HEAD", "refs/heads/other"]))
        }),
        ("git hooks/post-commit", &|| {
            std::fs::create_dir_all(repo.git_dir().join("hooks")).unwrap();
            std::fs::write(repo.git_dir().join("hooks/post-commit"), "#!/bin/sh\n").unwrap();
        }),
    ];
    for (name, change) in changes {
        let before = repo.picture();
        change();
        let lines = before.differences(&repo.picture());
        assert!(
            lines.iter().any(|line| line.contains(name)),
            "{name} is not in {lines:?}"
        );
    }
}

// Linux does not start a program that any process has open for writing. Each thread here starts what it just wrote, while
// the others start programs too, whose children have every file that is open here until they run.
#[test]
fn a_program_that_was_just_written_can_be_started() {
    let sandbox = Sandbox::new();
    let first = sandbox.path("first/program");
    put_program(&first, "#!/bin/sh\nexit 7\n");
    std::thread::scope(|scope| {
        for thread in 0..8 {
            let (sandbox, first) = (&sandbox, &first);
            scope.spawn(move || {
                for round in 0..40 {
                    let program = sandbox.path(&format!("{thread}/{round}/program"));
                    match round % 2 {
                        0 => put_program(&program, "#!/bin/sh\nexit 7\n"),
                        _ => copy_program(first, &program),
                    }
                    let status = Command::new(&program).envs([ceiling()]).status();
                    let status = status.unwrap_or_else(|why| panic!("round {round}: {why}"));
                    assert_eq!(status.code(), Some(7), "round {round}");
                }
            });
        }
    });
}

#[test]
fn nothing_of_the_callers_git_reaches_a_repository() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo_with("code", Format::Sha256);
    assert_eq!(repo.git(&["rev-parse", "--show-object-format"]), "sha256");
    let config = repo.git(&["config", "--list", "--show-scope"]);
    assert!(
        config.lines().all(|line| line.starts_with("local")),
        "{config}"
    );
    assert_eq!(
        repo.git(&["log", "-1", "--format=%an %at %cn"]),
        "Ada Example 1766430060 Ada Example"
    );
    // The same commits on every machine.
    let again = sandbox.repo_with("again", Format::Sha256);
    assert_eq!(repo.head(), again.head());
}

#[cfg(unix)]
#[test]
fn only_the_installed_local_transport_is_available_in_its_fixture() {
    use e2e::scene::{login_transport, ssh_stand_in};
    use std::os::unix::fs::PermissionsExt;

    let allowed = |env: &e2e::Env| {
        env.command("git", &env.home())
            .get_envs()
            .find(|(key, _)| *key == "GIT_ALLOW_PROTOCOL")
            .and_then(|(_, value)| value)
            .unwrap()
            .to_owned()
    };
    let ssh = Sandbox::new();
    let login = Sandbox::new();
    let other = Sandbox::new();
    let env = ssh.env.clone();
    assert_eq!(allowed(&env), "file");
    ssh_stand_in(&ssh);
    login_transport(&login);
    assert_eq!(allowed(&env), "file:ssh");
    assert_eq!(allowed(&login.env), "file:login");
    let helper = env.bin().join("ssh");
    std::fs::copy(&helper, other.env.bin().join("ssh")).unwrap();
    assert_eq!(allowed(&other.env), "file");
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(allowed(&env), "file");
    std::fs::remove_file(&helper).unwrap();
    std::os::unix::fs::symlink(other.env.bin().join("ssh"), &helper).unwrap();
    assert_eq!(allowed(&env), "file");
    std::fs::remove_file(login.env.bin().join("git-remote-login")).unwrap();
    assert_eq!(allowed(&login.env), "file");
}

// Remotes of the tests have the names of real hosts, because the forge is told by its name. Whatever a test or a helper
// runs there, nothing is asked. The hosts of this test do not exist, so it asks nobody without the guard either.
#[test]
fn no_remote_of_a_test_reaches_a_host() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    repo.register(&["init"]).ok();
    for (url, protocol) in [
        (
            "https://someone:hunter2@forge.invalid/group/project.git",
            "https",
        ),
        ("http://forge.invalid/group/project.git", "http"),
        ("ssh://git@forge.invalid/group/project.git", "ssh"),
        ("git@forge.invalid:group/project.git", "ssh"),
        ("git://forge.invalid/group/project.git", "git"),
    ] {
        repo.git(&["config", "remote.origin.url", url]);
        // What a repository allows does not count.
        repo.git(&["config", "protocol.allow", "always"]);
        let refused = format!("transport '{protocol}' not allowed");
        for args in [
            &["fetch", "origin"][..],
            &["push", "origin", "HEAD"],
            &["ls-remote", "origin"],
        ] {
            let run = repo.git_run(args);
            assert_eq!(run.status, Some(128), "{args:?} {url}");
            run.says(&refused);
        }
        for args in [["fetch", "origin"], ["sync", "origin"]] {
            let run = repo.register(&args);
            assert_eq!(run.status, Some(2), "{args:?} {url}");
            run.hides("hunter2");
            // The words of Git are held back where the URL has a login.
            if !url.contains('@') || !url.starts_with("http") {
                run.says(&refused);
            }
        }
    }
}

#[test]
fn a_search_finds_a_text_in_loose_packed_and_unreachable_objects_and_in_plain_files() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    let store = repo.store();
    std::fs::create_dir_all(&store.path).unwrap();
    store.git(&["init", "-q", "--bare", e2e::text(&store.path)]);
    let needle = fake::letters(1, 30);
    assert_eq!(store.find(&needle), Vec::<String>::new());

    let text = format!("before {needle} after");
    let id = store
        .git_run(&["hash-object", "-w", "--stdin"], text.as_bytes())
        .out();
    assert_eq!(
        store.find(&needle),
        [format!("object {}", id.trim())],
        "unreachable and loose"
    );

    store.change(
        "refs/heads/x",
        "records",
        &[("f".to_string(), Some(text.into_bytes()))],
    );
    store.git(&["repack", "-q", "-a", "-d"]);
    assert!(store.git(&["count-objects"]).starts_with("0 objects"));
    assert_eq!(store.find(&needle).len(), 1, "packed");

    std::fs::write(store.register.join("log"), format!("{needle}\n")).unwrap();
    assert_eq!(store.find(&needle).len(), 2, "a plain file");
}

#[test]
fn a_store_that_breaks_a_rule_is_not_sound() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    let store = repo.store();
    std::fs::create_dir_all(&store.path).unwrap();
    store.git(&["init", "-q", "--bare", e2e::text(&store.path)]);
    store.assert_sound();
    let (path, bytes) = e2e::void_record(&repo.head(), "my-agent:run_1", 1_766_430_000);
    store.add_records(&[(path.clone(), bytes.clone())]);
    store.assert_sound();

    let is_sound = || {
        let store = store.clone();
        std::panic::catch_unwind(move || store.assert_sound()).is_ok()
    };
    let good = store.ledger_head().unwrap();
    let damage: [(&str, Vec<Change>); 4] = [
        ("a record that is gone", vec![(path.clone(), None)]),
        (
            "a record at another path",
            vec![(format!("{path}0"), Some(bytes.clone()))],
        ),
        (
            "a record that is not canonical",
            vec![(path.clone(), Some([b" ", bytes.as_slice()].concat()))],
        ),
        (
            "a file that no rule names",
            vec![("notes".to_string(), Some(b"x".to_vec()))],
        ),
    ];
    for (what, changes) in damage {
        store.change("refs/register/ledger", "records", &changes);
        assert!(!is_sound(), "{what} was not noticed");
        store.git(&["update-ref", "refs/register/ledger", &good]);
        assert!(is_sound(), "after {what}");
    }
    std::fs::write(store.path.join("packed-refs.lock"), "").unwrap();
    assert!(!is_sound(), "a stale lock was not noticed");
}

#[test]
fn a_transcript_has_the_size_that_was_asked_for() {
    let text = Transcript::new("my-agent", "big").grow_to(100_000).text();
    assert!(
        text.len() >= 100_000 && text.len() < 103_000,
        "{} bytes",
        text.len()
    );
    for line in text.lines() {
        Json::parse(line).expect("a line of JSON");
    }
}

#[test]
fn a_session_that_breaks_a_rule_is_not_sound() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let transcript = Transcript::new("my-agent", "run_1").prompt("Hello");
    repo.register(&["import", &transcript.save(&sandbox.path("t.jsonl"))])
        .ok();
    let store = repo.store();
    let key = transcript.key();
    let refs = store.refs();
    let (name, commit) = refs
        .iter()
        .find(|(name, _)| name.contains("/sessions/"))
        .unwrap();
    let good = store.files(commit);
    let ended = store.snapshot(&key).manifest.at("ended").number();
    // Written again by hand, it is the same commit.
    store.write_session(&key, &good, ended);
    assert_eq!(store.refs(), refs);
    store.assert_sound();

    let is_sound = || {
        let store = store.clone();
        std::panic::catch_unwind(move || store.assert_sound()).is_ok()
    };
    let file = |end: &str| {
        good.keys()
            .find(|path| path.ends_with(end))
            .unwrap()
            .clone()
    };
    let mut other_transcript = good.clone();
    other_transcript.insert(file("transcript"), b"something else".to_vec());
    let mut no_format = good.clone();
    no_format.remove("format");
    let mut one_more = good.clone();
    one_more.insert("notes".to_string(), b"x".to_vec());
    for (what, files, ended) in [
        ("another transcript", &other_transcript, ended),
        ("no format file", &no_format, ended),
        ("a file that no rule names", &one_more, ended),
        ("another time", &good, ended + 1),
    ] {
        store.write_session(&key, files, ended);
        assert!(!is_sound(), "{what} was not noticed");
        store.git(&["update-ref", name, commit]);
        assert!(is_sound(), "after {what}");
    }
    store.change(name, "x", &[]);
    assert!(!is_sound(), "a commit with a parent was not noticed");
}

#[test]
fn only_a_writer_that_found_the_lock_busy_is_run_again() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    // The lock file is there from the first write on.
    let first = Transcript::new("my-agent", "run_1").save(&sandbox.path("1.jsonl"));
    repo.register(&["import", &first]).ok();
    let file = Transcript::new("my-agent", "run_2").save(&sandbox.path("2.jsonl"));
    let start = |file: &str| {
        let args = ["import", file];
        (repo.start(&args), args.map(str::to_string).to_vec())
    };
    // The test holds the lock until the writer has given up.
    let lock = std::fs::File::options()
        .write(true)
        .open(repo.register_dir().join("lock"))
        .expect("the lock file");
    lock.lock().expect("the lock is free");
    let mut refused = start(&file);
    while !refused.0.has_ended() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(repo.recorded_sessions(), 1);
    drop(lock);
    repo.finish_all(vec![refused]);
    assert_eq!(repo.recorded_sessions(), 2);
    // A writer that is refused for another reason is a failure.
    let missing = start("no-such-file.jsonl");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        repo.finish_all(vec![missing]);
    }));
    assert!(result.is_err(), "a failed writer was taken for a busy one");
}

#[test]
fn git_configuration_writes_stay_in_one_sandbox() {
    let first = Sandbox::plain(None);
    let other = Sandbox::plain(None);
    let mut command = first.env.command("git", &first.env.home());
    // Check the paths before attempting a write, including when running as root.
    for (variable, file) in [
        ("GIT_CONFIG_GLOBAL", "global.config"),
        ("GIT_CONFIG_SYSTEM", "system.config"),
    ] {
        let path = command
            .get_envs()
            .find(|(key, _)| *key == variable)
            .and_then(|(_, value)| value)
            .expect("an isolated configuration file");
        assert_eq!(path, first.path(file).as_os_str());
        assert!(std::fs::symlink_metadata(path).unwrap().is_file());
        assert_eq!(std::fs::read(path).unwrap(), b"");
    }
    assert!(
        command
            .args(["config", "--global", "example.scope", "first"])
            .status()
            .expect("git config")
            .success()
    );
    let written = std::fs::read_to_string(first.path("global.config")).unwrap();
    assert!(written.contains("first"));
    assert_eq!(std::fs::read(first.path("system.config")).unwrap(), b"");
    assert_eq!(std::fs::read(other.path("global.config")).unwrap(), b"");
}
