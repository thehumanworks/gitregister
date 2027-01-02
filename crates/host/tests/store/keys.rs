//! The six settings in the store's own `config` that keep a Git of a person from what costs the store (REQ-STORE-007, DECISIONS
//! D72, D96 point 10, D102).

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::process::Command;

use register_host::{Limits, Store, StoreError};

use crate::reader::gits;
use crate::support::plain_env;
use crate::watched::Watched;
use crate::{FORMATS, Fixture, host};

/// What Git has to find in the file.
const KEYS: [(&str, &str); 6] = [
    ("gc.pruneExpire", "never"),
    ("gc.packRefs", "false"),
    ("gc.bigPackThreshold", "0"),
    ("gc.auto", "0"),
    ("repack.packKeptObjects", "true"),
    ("maintenance.strategy", "gc"),
];

fn config(fixture: &Fixture) -> String {
    format!("{}/config", fixture.layout.store())
}

/// The last value of a key in a file, as this Git reads it. None when there is none or the file is not one that Git reads.
fn value(git: &Path, file: &str, key: &str) -> Option<String> {
    let output = Command::new(git)
        .env_clear()
        .envs(plain_env(Path::new("/dev/null")))
        .args(["config", "--file", file, "--get", key])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let text = text.strip_suffix('\n').map(str::to_string);
    text.filter(|_| output.status.success())
}

fn has_all(git: &Path, file: &str) -> bool {
    let has = |(key, expected): (&str, &str)| value(git, file, key).as_deref() == Some(expected);
    KEYS.into_iter().all(has)
}

fn write_keys(fixture: &mut Fixture) -> bool {
    fixture.store().write_keys().unwrap()
}

// REQ-STORE-007, DECISIONS D102: a store has them from its first moment, and nobody writes them again.
#[test]
fn a_new_store_has_the_keys() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let config = config(&fixture);
        for git in gits() {
            assert!(has_all(&git, &config), "{git:?} {format}");
        }
        let before = (
            fs::read(&config).unwrap(),
            fs::metadata(&config).unwrap().ino(),
        );
        assert!(!write_keys(&mut fixture));
        let after = (
            fs::read(&config).unwrap(),
            fs::metadata(&config).unwrap().ino(),
        );
        assert_eq!(before, after);
        assert_eq!(value(&gits()[0], &config, "core.bare").unwrap(), "true");
    }
}

// REQ-STORE-007: one that lacks any of them gets it, with one replacement of the file, which keeps its mode and its other lines,
// whatever is in them.
#[test]
fn a_store_that_lacks_a_key_gets_it_and_keeps_the_rest() {
    let mut fixture = Fixture::new("sha256");
    let config = config(&fixture);
    let own = fs::read(&config).unwrap();
    for (lacking, _) in KEYS {
        fs::write(&config, &own).unwrap();
        let args = ["config", "--file", &config, "--unset-all", lacking];
        crate::plant::git_with(&fixture.layout.store(), &args, b"");
        let odd = b"# caf\xe9\r\n[user]\r\n\tname = \xff\xfe \\\r\n more\r\n[alias \"gc\"]\n auto = 7 ; no\n";
        let old = [fs::read(&config).unwrap().as_slice(), odd].concat();
        fs::write(&config, &old).unwrap();
        fs::set_permissions(&config, fs::Permissions::from_mode(0o640)).unwrap();

        assert!(write_keys(&mut fixture), "{lacking}");
        let new = fs::read(&config).unwrap();
        assert!(new.starts_with(&old), "{lacking}");
        assert_eq!(new[old.len()..].split(|byte| *byte == b'=').count(), 2);
        assert_eq!(
            fs::metadata(&config).unwrap().permissions().mode() & 0o777,
            0o640
        );
        for git in gits() {
            assert!(has_all(&git, &config), "{lacking}");
        }
        assert!(!write_keys(&mut fixture));
        assert_eq!(fs::read(&config).unwrap(), new);
    }
}

// REQ-STORE-007: whatever form a line has, a key counts as there when Git reads the value of ours, and as missing when it reads
// another one or none. Every Git finds all of them afterwards, wherever the text ended.
#[test]
fn the_keys_are_read_as_git_reads_them() {
    let parts = [
        "[gc]\n",
        "[GC]auto = 0\n",
        "[gc]\tauto=1 # 0\n",
        "[gc \"auto\"]\n",
        "[gc \"a\\\"]b\"]\n",
        "auto = 0\n",
        "AUTO=0;x\n",
        "auto = \"0\"\n",
        "auto = \\\n0\n",
        "auto = \\\r\n  0\r\n",
        "auto\n",
        "auto =\n",
        "auto = 0 1\n",
        "auto = 10",
        "auto = 0\r\n",
        "# auto = 5 \\\n",
        "   auto   =   0   \n",
        "auto = 0 \\\n",
        "\n",
        "[repack]\n",
        "packKeptObjects = tr\"ue\"\n",
        "packKeptObjects = \"true\\\"\"\n",
        "packKeptObjects = \"tr\\ue\"\n",
    ];
    let mut fixture = Fixture::new("sha1");
    let config = config(&fixture);
    let own = fs::read_to_string(&config).unwrap();
    let mut random = 7u64;
    let mut next = |below: usize| {
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695);
        usize::try_from(random >> 33).unwrap() % below
    };
    let git = &gits()[0];
    let mut counts = [0; 3];
    for _ in 0..400 {
        let count = next(6);
        let mut text = own.clone();
        text.extend((0..count).map(|_| parts[next(parts.len())]));
        fs::write(&config, &text).unwrap();
        let is_read = value(git, &config, "core.bare").is_some();
        let is_whole = has_all(git, &config);
        let has_written = write_keys(&mut fixture);
        assert!(!write_keys(&mut fixture), "{text:?}");
        if !is_read {
            // Git does nothing in such a store.
            counts[0] += 1;
            continue;
        }
        assert_eq!(has_written, !is_whole, "{text:?}");
        assert!(gits().iter().all(|git| has_all(git, &config)), "{text:?}");
        counts[if is_whole { 1 } else { 2 }] += 1;
    }
    assert!(counts.iter().all(|count| *count > 20), "{counts:?}");
}

// REQ-STORE-007: a line of a person can name another file, which Git reads in its place, always or on a condition. What that file says
// of our keys counts only when it comes before them, so they are written once more after it, and then no more.
#[test]
fn the_keys_come_after_every_other_file() {
    for git in gits() {
        for (section, is_read) in [
            ("[include]", true),
            ("[INCLUDE]", true),
            ("[includeIf \"gitdir:**/store.git\"]", true),
            ("[includeIf \"gitdir:/nowhere/\"]", false),
        ] {
            let mut fixture = Fixture::new("sha1");
            let (store, config) = (fixture.layout.store(), config(&fixture));
            let effective = |key: &str| {
                let output = Command::new(&git)
                    .env_clear()
                    .envs(plain_env(Path::new("/dev/null")))
                    .args(["-C", &store, "config", "--get", key])
                    .output()
                    .unwrap();
                String::from_utf8(output.stdout).unwrap().trim().to_string()
            };
            fs::write(format!("{store}/more"), "[gc]\n\tauto = 1\n").unwrap();
            let own = fs::read_to_string(&config).unwrap();
            let old = format!("{own}{section}\n\tPath = more\n");
            fs::write(&config, &old).unwrap();
            assert_eq!(effective("gc.auto"), if is_read { "1" } else { "0" });

            assert!(write_keys(&mut fixture), "{section}");
            assert!(fs::read_to_string(&config).unwrap().starts_with(&old));
            for (key, value) in KEYS {
                assert_eq!(effective(key), value, "{section}");
            }
            assert!(!write_keys(&mut fixture), "{section}");
        }
    }
}

// REQ-STORE-007: what somebody else writes at that moment stays, and whoever changes the file each time gets it.
#[test]
fn a_config_that_changes_meanwhile_is_read_again() {
    for times in [1, 3] {
        let fixture = Fixture::new("sha1");
        let config = config(&fixture);
        fs::write(&config, "[core]\n\tbare = true\n").unwrap();
        let mut watched = Watched::new(host(&fixture.code));
        let path = config.clone();
        let mut left = times;
        watched.before_exchange = Some(Box::new(move || {
            if left > 0 {
                left -= 1;
                let old = fs::read_to_string(&path).unwrap();
                fs::write(&path, format!("{old}[user]\n\tname = x{left}\n")).unwrap();
            }
        }));
        let written = Store::new(&mut watched, &fixture.layout, Limits::default()).write_keys();
        let text = fs::read_to_string(&config).unwrap();
        assert_eq!(text.matches("name = x").count(), times);
        match times {
            1 => assert_eq!(written, Ok(true)),
            _ => assert!(matches!(written, Err(StoreError::Host(_)))),
        }
        assert_eq!(has_all(&gits()[0], &config), times == 1);
    }
}
