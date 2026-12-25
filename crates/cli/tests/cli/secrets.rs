//! A secret of every kind at every place of a transcript, and then every byte that is left behind (REQ-REDACT-001). A
//! digest of the file as it was is no secret, but it lets somebody test guesses of one, so it must not be left either.

use std::path::Path;

use register_core::detect::{Custom, KINDS, scan};
use register_core::ids::SessionKey;
use register_core::json::{Json, write};
use register_core::record::Manifest;
use register_kernel::names::session_ref;
use register_kernel::sha256::{Sha256, hex_digest};

use crate::plant::{git_with, object};
use crate::{Fixture, everything, git, run_on};

const LITERAL: &str = "zebra-crossing";
const FROM_ENV: &str = "from the environment";

/// A text with a secret of each kind, and the part of it that nobody may find. The texts are made of parts, so that no
/// secret scanner reports this file.
fn planted() -> Vec<(&'static str, String, String)> {
    let letters = "a1B2".repeat(12);
    let (short, whole) = (&letters[..36], &letters[..]);
    let upper = "A1B2".repeat(4);
    let secret = "aB3/".repeat(10);
    let token = |start: [&str; 2], rest: &str| {
        let token = format!("{}{}{rest}", start[0], start[1]);
        (format!("x {token} y"), token)
    };
    let key = format!("MIIabcdef{short}");
    let in_words = |text: String, secret: &str| (text, secret.to_string());
    let of = |kind: &'static str, (text, secret): (String, String)| (kind, text, secret);
    vec![
        of(
            "private-key",
            in_words(
                format!(
                    "-----BEGIN {0}-----\n{key}\n-----END {0}-----",
                    ["PRIVATE", " KEY"].concat()
                ),
                &key,
            ),
        ),
        of("github-token", token(["gh", "p_"], short)),
        of("gitlab-token", token(["gl", "pat-"], &whole[..20])),
        of("anthropic-key", token(["sk-", "ant-"], short)),
        of("openai-key", token(["sk", "-"], short)),
        of("stripe-key", token(["sk_", "live_"], short)),
        of("aws-access-key", token(["AK", "IA"], &upper)),
        of(
            "aws-secret-key",
            in_words(
                format!("{}{} {secret} end", "AK", ["IA", &upper].concat()),
                &secret,
            ),
        ),
        of("slack-token", token(["xo", "xb-"], short)),
        of("google-api-key", token(["AI", "za"], &"a_1-B".repeat(7))),
        of(
            "jwt",
            token(["ey", "J"], &format!("{0}.ey{1}{0}.{0}", "a1a1a1a1a1", "J")),
        ),
        of(
            "authorization",
            in_words(
                "Authorization: Bearer opaque-words-7".into(),
                "opaque-words-7",
            ),
        ),
        of(
            "url-password",
            in_words("https://user:swordfish7@example.com/".into(), "swordfish7"),
        ),
        of(
            "assignment",
            in_words("DB_PASSWORD=tr0ub4dor".into(), "tr0ub4dor"),
        ),
        of("npm-token", token(["npm", "_"], short)),
        of("pypi-token", token(["py", "pi-"], &letters.repeat(2)[..60])),
        of("huggingface-token", token(["hf", "_"], short)),
        of("literal", in_words(format!("the {LITERAL} there"), LITERAL)),
        of("env", in_words(format!("it is {FROM_ENV}, yes"), FROM_ENV)),
    ]
}

/// A transcript of the session `number` with a text at every place where one can stand. The places of the generic
/// format come first, then keys and values that no reader knows, and lines that are no entries.
fn transcript(number: usize, text: &str) -> Vec<u8> {
    let quoted = register_core::json::write(&register_core::json::Json::String(text.into()));
    // The same text with every letter as an escape, which only a reader of JSON sees through.
    let escaped: String = text
        .chars()
        .map(|c| format!("\\u{:04x}", c as u32))
        .collect();
    let lines = [
        format!(
            r#"{{"gitregister":"transcript","v":1,"provider":"tester","session":"s{number}","agent":T,"model":T,"client":T,"version":T,"cwd":T,"more":[T,{{"deep":T}}],T:1}}"#
        ),
        r#"{"kind":"prompt","at":100,"id":T,"text":T,"cwd":T}"#.to_string(),
        r#"{"kind":"tool","at":101,"end":102,"tool":{"name":T,"args":{"command":T,"list":[[T]],T:T},"summary":T,"result":T,"status":T},"files":[T,"/a"],"shell":true}"#
            .to_string(),
        r#"{"kind":"response","at":T,"text":T,"tokens":5}"#.to_string(),
        r#"{"kind":T,"text":T}"#.to_string(),
        "[T]".to_string(),
        "T".to_string(),
        "{\"a\": T, \"a\": T }".to_string(),
        "{\"text\":\"E\"}".to_string(),
        "{\"E\":[\"E\"]}".to_string(),
    ];
    let mut bytes = Vec::new();
    for line in lines {
        // `T` and `E` stand alone nowhere else in the lines.
        let mut line = line.replace("\"E\"", &format!("\"{escaped}\""));
        if !line.contains("\\u00") {
            line = line.replace('T', &quoted);
        }
        bytes.extend(line.as_bytes());
        bytes.push(b'\n');
    }
    // Text that is not JSON, not UTF-8, and without a line feed at the end. A key of several lines is one only within
    // a string (DETECTORS section 6), so it is written with escapes here.
    let flat = text.replace('\n', "\\n");
    for (before, after) in [
        (&b"plain "[..], &b"\n"[..]),
        (b"\xff\xfe ", b" \xff\n"),
        (b"last ", b""),
    ] {
        bytes.extend([before, flat.as_bytes(), after].concat());
    }
    bytes
}

/// Every object of a repository by `cat-file`, whether it is loose or in a pack, and reachable or not.
fn objects(store: &str) -> Vec<u8> {
    let output = std::process::Command::new("git")
        .envs([crate::support::ceiling()])
        .args(["cat-file", "--batch-all-objects", "--batch"])
        .current_dir(store)
        .output()
        .unwrap();
    assert!(output.status.success());
    output.stdout
}

fn has(bytes: &[u8], text: impl AsRef<[u8]>) -> bool {
    let text = text.as_ref();
    bytes.windows(text.len()).any(|part| part == text)
}

/// The SHA-256 of a text in the two forms in which it can be written: hex digits and bytes.
fn digests(text: &[u8]) -> [Vec<u8>; 2] {
    let mut hash = Sha256::new();
    hash.update(text);
    [hex_digest(text).into_bytes(), hash.finish().to_vec()]
}

fn count(store: &str, name: &str) -> usize {
    let counts = git(store, &["count-objects", "-v"]);
    let line = counts.lines().find_map(|line| line.strip_prefix(name));
    line.unwrap().trim_start_matches(": ").parse().unwrap()
}

// REQ-REDACT-001, REQ-NFR-006, REQ-PRIV-005: after the import no object of the store, no other file of the register
// and nothing printed holds the secret, or the digest of a file that had one.
#[test]
fn no_secret_is_left_anywhere() {
    let planted = planted();
    let custom = Custom::new(&[LITERAL.to_string()], &[FROM_ENV.to_string()]).unwrap();
    // The list has every kind there is, and each text is of its kind.
    let kinds: Vec<&str> = planted.iter().map(|(kind, ..)| *kind).collect();
    assert_eq!(kinds, KINDS);
    for (kind, text, _) in &planted {
        let found = scan(text, &custom);
        assert!(found.iter().any(|one| one.kind == *kind), "{kind}: {text}");
    }

    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    fixture.configure("register.redact.literal", LITERAL);
    fixture.configure("register.redact.env", "HIDDEN");
    let mut printed = String::new();
    let mut sources = Vec::new();
    let env = || {
        let mut env = crate::plain_env(Path::new("/dev/null"));
        env.push(("HIDDEN".into(), FROM_ENV.into()));
        let cwd = Path::new(&fixture.code).to_path_buf();
        register_host::RealHost::new(cwd, env, "/bin/sh".into(), register_host::Mode::Foreground)
    };
    for (number, (kind, text, secret)) in planted.iter().enumerate() {
        let bytes = transcript(number, text);
        assert!(has(&bytes, secret), "{kind}");
        fixture.put(&bytes);
        sources.push(digests(&bytes));
        let path = fixture.transcript();
        for arguments in [
            &["import"][..],
            &["import", "--json"],
            &["redact", "--check"],
            &["redact", "--check", "--json"],
            &["status"],
        ] {
            let file = if arguments == ["status"] {
                None
            } else {
                Some(path.as_str())
            };
            let ran = run_on(&[arguments, file.as_slice()].concat(), env());
            assert!(ran.status < 2, "{kind}: {}", ran.err);
            printed += &(ran.out + &ran.err);
        }
        assert!(printed.contains(kind), "{kind}");
    }
    let titles = has(&objects(&store), "\"title\":\"");
    assert!(titles, "the manifests have titles, which had the secrets");

    let clean = |bytes: &[u8], place: &str| {
        for (kind, _, secret) in &planted {
            assert!(!has(bytes, secret), "{kind} is in {place}");
        }
        for digest in sources.iter().flatten() {
            assert!(!has(bytes, digest), "the digest of a source is in {place}");
        }
    };
    clean(printed.as_bytes(), "the output");
    // As the imports left them, and all in one pack. The search is shown to find what is there in both forms.
    assert!(count(&store, "count") > 0, "there are loose objects");
    clean(&objects(&store), "the loose objects");
    git(&store, &["repack", "-a", "-d", "-q", "--keep-unreachable"]);
    git(&store, &["prune-packed", "-q"]);
    assert!(count(&store, "in-pack") > 0 && count(&store, "count") == 0);
    clean(&objects(&store), "the packed objects");
    for (path, bytes) in everything(&fixture.register()) {
        clean(&bytes, &path.display().to_string());
        clean(path.as_os_str().as_encoded_bytes(), "a name");
    }

    // The search finds a digest that is there: that of a transcript as it is stored is in its manifest.
    let name = session_ref(SessionKey::new("tester:s0").unwrap().id().as_str()).unwrap();
    let paths = git(&store, &["ls-tree", "-r", "--name-only", &name]);
    let path = paths.lines().find(|path| path.ends_with("/transcript"));
    let stored = std::process::Command::new("git")
        .envs([crate::support::ceiling()])
        .args(["cat-file", "blob", &format!("{name}:{}", path.unwrap())])
        .current_dir(&store)
        .output();
    let [in_hex, in_bytes] = digests(&stored.unwrap().stdout);
    assert!(has(&objects(&store), &in_hex));

    let control = [b"a control-text-9 b", &in_bytes[..]].concat();
    let control = object(&store, "blob", &control);
    assert!(has(&objects(&store), "control-text-9"));
    assert!(has(&objects(&store), &in_bytes));
    git_with(&store, &["update-ref", "refs/control", &control], b"");
    git(&store, &["repack", "-a", "-d", "-q"]);
    assert_eq!(count(&store, "count"), 0);
    assert!(has(&objects(&store), "control-text-9"));
}

// REQ-REDACT-001, REQ-QUERY-001: the start of the first prompt in the manifest is that of the stored transcript, so it has
// the replacement of a secret, also where the secret stands across the end of what is kept: a part of one is a secret too,
// and no detector finds it. This is so whether the session has a name or not.
#[test]
fn a_secret_in_the_first_prompt_is_not_in_the_manifest() {
    let secret = ["gh", "p_", "Zq7Yx2Wv9Ut4Sr6Pn8Mk1Jh3Gf5Dc0BaLeKo"].concat();
    let marker = "[REDACTED:github-token]";
    let begins = "x".repeat(1_010);
    let texts = [
        (format!("Use {secret} now."), format!("Use {marker} now.")),
        (
            format!("{begins} {secret} now."),
            format!("{begins} {}", &marker[..13]),
        ),
    ];
    let time = "\"timestamp\":\"2026-09-29T17:38:18.000Z\"";
    let claude = |text: &str| {
        format!(
            "{{\"type\":\"user\",\"uuid\":\"u1\",\"sessionId\":\"s1\",{time},\"message\":{{\"role\":\"user\",\"content\":{text}}}}}\n"
        )
    };
    let named = |kind: &str, key: &str| {
        format!("{{\"type\":\"{kind}\",\"{key}\":\"A name\",\"sessionId\":\"s1\"}}\n")
    };
    let codex = |text: &str| {
        format!(
            "{{{time},\"type\":\"session_meta\",\"payload\":{{\"id\":\"s1\"}}}}\n{{{time},\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"role\":\"user\",\"content\":[{{\"type\":\"input_text\",\"text\":{text}}}]}}}}\n"
        )
    };
    for (text, start) in &texts {
        let quoted = write(&Json::String(text.clone()));
        let prompt = claude(&quoted);
        for (session, content, name) in [
            ("claude-code:s1", prompt.clone(), None),
            (
                "claude-code:s1",
                prompt.clone() + &named("ai-title", "aiTitle"),
                Some("A name"),
            ),
            (
                "claude-code:s1",
                named("custom-title", "customTitle") + &prompt,
                Some("A name"),
            ),
            ("codex:s1", codex(&quoted), None),
        ] {
            let fixture = Fixture::with_store("sha1");
            assert!(has(content.as_bytes(), &secret));
            let mut printed = fixture.imported(&content);
            fixture.ok(&["link", "HEAD", session]);
            for arguments in [&["show", "HEAD"][..], &["show", "HEAD", "--json"]] {
                printed += &fixture.ok(arguments);
            }

            let store = fixture.store();
            let key = SessionKey::new(session).unwrap();
            let snapshot = &fixture.snapshots(session)[0];
            let path = format!(
                "{}:snapshots/{}/manifest",
                session_ref(key.id().as_str()).unwrap(),
                snapshot.as_str()
            );
            let manifest = git(&store, &["cat-file", "blob", &path]);
            let manifest = Manifest::parse(manifest.as_bytes()).unwrap();
            let prompt = manifest.prompt().expect("the manifest has a prompt");
            assert_eq!(prompt.start(), start);
            let whole = text.len() - secret.len() + marker.len();
            assert_eq!(prompt.bytes(), whole as u64);
            if name.is_some() {
                assert_eq!(manifest.title(), name);
            }

            // Not the first eight bytes of the secret are anywhere either.
            for part in [&secret[..], &secret[..8]] {
                assert!(!has(&objects(&store), part), "{session} {name:?}");
                assert!(!has(printed.as_bytes(), part), "{session} {name:?}");
                for (path, bytes) in everything(&fixture.register()) {
                    assert!(!has(&bytes, part), "{}", path.display());
                }
            }
            assert!(has(&objects(&store), marker));
        }
    }
}
