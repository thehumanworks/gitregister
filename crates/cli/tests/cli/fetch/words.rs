//! Words of Git and of a remote in what `fetch` prints and remembers: without a name and a password, and not too many
//! (ARCHITECTURE section 5.5).

use std::fs;
use std::os::unix::fs::PermissionsExt;

use register_core::sync::MAX_WORDS_BYTES;

use super::*;
use crate::make::link;

/// As long as a token that is used as the name.
const USER: &str = "TOKENasNAME";

/// Puts a script beside the repository, and gives its path.
pub fn script(pair: &Pair, name: &str, content: &str) -> String {
    let path = pair.here.dir.at(name);
    fs::write(&path, format!("#!/bin/sh\n{content}")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The rest of a script which says these words in place of its run with this number, and else leads to the remote.
fn fails_at(pair: &Pair, run: usize, words: &str) -> String {
    format!(
        "echo run >> \"$0.runs\"\nif [ $(wc -l < \"$0.runs\") -eq {run} ]; then\n{words}\nexit 128\nfi\nexec git upload-pack '{}'\n",
        pair.remote
    )
}

// REQ-PRIV-001, REQ-NFR-006: what the program for the connection says has the name before the host. One that can be a token
// is in no output and no file. The first run answers and the second fails, so that the words are remembered.
#[test]
fn a_name_of_the_remote_that_can_be_a_token_is_never_shown() {
    for url in ["ssh://<user>@<host>/x", "<user>@[<host>]:x"] {
        let says = said_by_the_connection(url, USER, "example.com");
        for said in &says {
            assert!(!said.contains(USER), "{said}");
        }
        let [out, .., error] = says;
        let lines = "origin  incomplete\n  Git: example.com: Permission denied (publickey).\n  Git: not , example.com\n";
        assert!(out.starts_with(lines), "{out}");
        let denied = "example.com: Permission denied (publickey).";
        assert!(error.contains(denied), "{error}");
    }
}

// REQ-PRIV-001, REQ-NFR-006: the name of most remotes is `git`. It stays, so that the rest can be read, and a password with
// it goes.
#[test]
fn a_short_name_leaves_the_other_words_as_they_are() {
    for url in ["ssh://<user>@<host>/x", "<user>@<host>:x"] {
        let [out, .., error] = said_by_the_connection(url, "git", "github.com");
        let lines = "origin  incomplete\n  Git: git@github.com: Permission denied (publickey).\n  Git: not git, github.com\n";
        assert!(out.starts_with(lines), "{out}");
        let denied = "github.com: Permission denied (publickey).";
        assert!(error.contains(denied), "{error}");
    }
}

/// What a `fetch` says in text and on standard error, the same with `--json`, and the file `error`, when the program for the
/// connection fails at the second run and says the name in the URL, and that with a password.
fn said_by_the_connection(url: &str, user: &str, host: &str) -> [String; 5] {
    let pair = Pair::new("sha1");
    pair.share(None, &[link(1, 1, 0)]);
    let says = format!(
        "echo '{user}@{host}: Permission denied (publickey).' >&2\necho 'not {user}, {user}:x@{host}' >&2"
    );
    let program = script(&pair, "connect", &fails_at(&pair, 2, &says));
    let url = url.replace("<user>", user).replace("<host>", host);
    git(&pair.here.code, &["remote", "set-url", "origin", &url]);
    git(&pair.here.code, &["config", "core.sshCommand", &program]);
    git(&pair.here.code, &["config", "ssh.variant", "simple"]);
    let runs = format!("{program}.runs");
    let ran = pair.here.run(&["fetch", "origin"]);
    assert_eq!(ran.status, 2);
    let error = fs::read_to_string(pair.error_path()).unwrap();
    let json = {
        fs::remove_file(&runs).unwrap();
        pair.here.run(&["fetch", "origin", "--json"])
    };
    [ran.out, ran.err, json.out, json.err, error]
}

// REQ-NFR-008, FORMATS section 6: a remote can say very much. What is printed has the size of what is stored.
#[test]
fn the_words_of_git_are_cut_when_they_are_printed_too() {
    let pair = Pair::new("sha1");
    let long = "\u{e9}".repeat(3 * MAX_WORDS_BYTES);
    let program = script(&pair, "pack", &format!("echo 'x{long}' >&2\nexit 1\n"));
    git(
        &pair.here.code,
        &["config", "remote.origin.uploadpack", &program],
    );
    let ran = pair.here.run(&["fetch", "origin"]);
    let words = ran
        .out
        .strip_prefix("origin  unreachable\n  Git: ")
        .unwrap();
    // No character is cut apart: the `x` leaves an odd byte.
    assert_eq!(words.trim_end().len(), MAX_WORDS_BYTES - 1);
    assert_eq!(words.trim_end(), &long_start(&long));
}

fn long_start(long: &str) -> String {
    format!("x{}", &long[..MAX_WORDS_BYTES - 2])
}

// REQ-SYNC-005, REQ-SYNC-006: a remote that goes away after the look is as one that was away before. Nothing is remembered,
// and what was remembered before stays.
#[test]
fn a_remote_that_goes_away_before_the_fetch_is_unreachable() {
    let pair = Pair::new("sha1");
    pair.share(None, &[link(1, 1, 0)]);
    let content = format!(
        "echo run >> \"$0.runs\"\nif [ $(wc -l < \"$0.runs\") -gt 1 ]; then exit 1; fi\nexec git upload-pack '{}'\n",
        pair.remote
    );
    let program = script(&pair, "pack", &content);
    let runs = format!("{program}.runs");
    git(
        &pair.here.code,
        &["config", "remote.origin.uploadpack", &program],
    );
    let mut machine = Disturbed::new(&pair.here.code);
    let one = pair.fetch_on(&mut machine, 2);
    assert_eq!(text(&one, "fetched"), "unreachable");
    assert!(machine.git.iter().any(|git| git.contains(" fetch ")));
    assert_eq!(
        (pair.error(), pair.trusted(), pair.kept()),
        (None, None, None)
    );

    fs::create_dir_all(format!("{}/state/remotes/origin", pair.here.register())).unwrap();
    fs::write(pair.error_path(), "what was before").unwrap();
    fs::remove_file(&runs).unwrap();
    assert_eq!(text(&pair.fetch(2), "fetched"), "unreachable");
    assert_eq!(fs::read(pair.error_path()).unwrap(), b"what was before");
}
