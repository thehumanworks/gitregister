//! `redact --check`.

use register_core::json::Json;
use register_host::fake::FakeHost;
use register_host::{Host, HostError};

use crate::machines::{fake, layout, watched};
use crate::{Fixture, Footprint, TempDir, everything, git, real, run_on, write};

const TOKEN: &str = concat!("ghp", "_0123456789abcdefghijklmnopqrstuvwxyz");

// REQ-REDACT-005, REQ-STORE-004: each finding by its line, kind and length, never the secret. The machine of this test
// refuses every write, and the footprint finds none.
#[test]
fn it_reports_what_would_be_redacted_and_writes_nothing() {
    for has_store in [false, true] {
        let fixture = match has_store {
            true => Fixture::with_store("sha1"),
            false => Fixture::new("sha1"),
        };
        git(
            &fixture.code,
            &["config", "register.redact.literal", "zebra"],
        );
        let file = fixture.dir.at("notes.txt");
        write(
            &file,
            format!("one zebra\ntwo\npassword=hunter2 {TOKEN}\n").as_bytes(),
        );
        let before = (Footprint::of(&fixture.code), everything(&fixture.code));
        let mut machine = watched(real(&fixture.code));
        let ran = run_on(&["redact", "--check", &file], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (1, ""));
        assert_eq!(
            ran.out,
            "line 1        literal              5 bytes\nline 3        assignment           7 bytes\nline 3        github-token         40 bytes\n3 secrets would be redacted.\n"
        );
        assert!(!machine.calls.iter().any(|call| call.contains("lock")));
        assert_eq!(
            (Footprint::of(&fixture.code), everything(&fixture.code)),
            before
        );

        let json = fixture.run(&["redact", "--check", "--json", &file]);
        assert_eq!(json.status, 1);
        assert!(!json.out.contains("zebra") && !json.out.contains("hunter2"));
        let json = json.json();
        let Some(Json::Array(findings)) = json.get("findings") else {
            panic!("{json:?}");
        };
        let of = |name: &str| findings[2].get(name).cloned();
        assert_eq!(findings.len(), 3);
        assert_eq!(of("kind"), Some(Json::String("github-token".to_string())));
        assert_eq!(of("line"), Some(Json::Number("3".to_string())));
        assert_eq!(of("bytes"), Some(Json::Number("40".to_string())));
        assert_eq!(json.get("isInRepository"), Some(&Json::Bool(true)));

        write(&file, b"nothing here\n");
        let ran = fixture.run(&["redact", "--check", &file]);
        assert_eq!(
            (ran.status, ran.out.as_str()),
            (0, "Nothing would be redacted.\n")
        );
    }
}

// REQ-REDACT-005: it works anywhere with the built-in detectors, and says that these were all.
#[test]
fn outside_a_repository_the_built_in_detectors_are_used() {
    let dir = TempDir::new();
    let file = dir.at("file");
    write(&file, TOKEN.as_bytes());
    let ran = run_on(&["redact", "--check", &file], real(dir.path()));
    assert_eq!((ran.status, ran.err.as_str()), (1, ""));
    assert_eq!(
        ran.out,
        "line 1        github-token         40 bytes\n1 secret would be redacted.\nThis is not a Git repository, so only the built-in detectors were used.\n"
    );
    assert_eq!(everything(dir.path().to_str().unwrap()).len(), 1);

    // A repository that Git does not open may name more secrets, so nothing is claimed about the file.
    let untrusted = Err(HostError::NotTrusted {
        directory: "/x".to_string(),
    });
    let ran = run_on(
        &["redact", "--check", &file],
        &mut fake(FakeHost::new(), untrusted),
    );
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains("safe.directory"));
}

// REQ-REDACT-005, REQ-REDACT-003: a variable whose value cannot be searched for is named, and its value is not.
#[test]
fn a_variable_that_cannot_be_searched_for_is_named() {
    let mut host = FakeHost::new();
    host.env.insert("SHORT".to_string(), "abc".to_string());
    host.env.insert("LONG".to_string(), "abcdef".to_string());
    host.write_file_atomic("/f", b"x abcdef x\n").unwrap();
    let args = "config --get-regexp -z ^register\\.(maxtranscriptbytes|exclude|redact\\.(literal|env))$|^core\\.(bare|worktree)$";
    let args: Vec<&str> = args.split(' ').collect();
    let printed =
        crate::machines::printed("register.redact.env\nSHORT\0register.redact.env\nLONG\0");
    host.expect(
        register_host::fake::Call::git(register_host::Repo::Code, &args, b""),
        printed,
    );
    let mut machine = fake(host, Ok(layout()));
    let ran = run_on(&["redact", "--check", "/f"], &mut machine);
    assert_eq!(ran.status, 1, "{}", ran.err);
    assert!(
        ran.out
            .starts_with("line 1        env                  6 bytes\n")
    );
    assert!(
        ran.out
            .contains("Not looked for: the value of SHORT (register.redact.env)")
    );
    assert!(!ran.out.contains("abc"));
}

// REQ-REDACT-005, REQ-INST-005: without `--check`, without a file, and with one that cannot be read.
#[test]
fn it_says_what_it_needs() {
    let fixture = Fixture::with_store("sha1");
    let refused = |arguments: &[&str], expected: &str| {
        let ran = fixture.run(arguments);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        assert!(ran.err.contains(expected), "{}", ran.err);
    };
    refused(&["redact", "a b"], "Run 'gitregister redact --check a b'.");
    refused(&["redact", "--check"], "the argument <file> is missing");
    refused(
        &["redact", "--check", "/no/such"],
        "\"/no/such\" is not there",
    );
    refused(
        &["redact", "--check", &fixture.code],
        "is not a regular file",
    );
    fixture.configure("register.maxTranscriptBytes", "4");
    let file = fixture.dir.at("file");
    write(&file, b"12345");
    refused(
        &["redact", "--check", &file],
        "is larger than the limit of 4 bytes",
    );
}
