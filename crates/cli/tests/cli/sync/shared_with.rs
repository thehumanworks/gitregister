//! Whether a remote is shared with, as `forge comment` asks it, beside what `sync` says of the same state.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use register_core::json::Json;

use crate::disturbed::Disturbed;
use crate::{Fixture, git, run_on};

const KEY: &str = "codex:1";

/// A clone with a remote `up` that it has shared a session with, which is private now and whose link is withdrawn. The forge is
/// at `origin`, which nobody reaches.
struct State {
    here: Fixture,
    up: String,
    other: String,
    head: String,
}

impl State {
    fn new(share: &[&str]) -> State {
        let here = Fixture::with_store("sha1");
        let [up, other] = ["up.git", "other.git"].map(|name| here.dir.at(name));
        git(
            &here.code,
            &["remote", "add", "origin", "https://hub.test/o/r.git"],
        );
        git(&here.code, &["config", "register.forge", "github"]);
        for (name, path) in [("up", &up), ("upstream", &other)] {
            git(
                "/",
                &["init", "-q", "--bare", "--initial-branch=main", path],
            );
            git(&here.code, &["remote", "add", name, path]);
            git(&here.code, &["push", "-q", name, "main"]);
        }
        let head = here.id("HEAD");
        here.did(KEY, "Fix it", 1, &head);
        here.ok(&[&["share", "up"], share].concat());
        here.ok(&["sync", "up"]);
        here.ok(&["private", KEY]);
        State {
            here,
            up,
            other,
            head,
        }
    }

    /// How many records the comment is made from.
    fn records(&self) -> i64 {
        let head = self.head.clone();
        let mut machine = Disturbed::new(&self.here.code);
        machine.forge = Some(Box::new(move |question| {
            crate::forge::prints(&match question {
                "user" => r#"{"id":41}"#.to_string(),
                "repos/o/r/pulls/7" => r#"{"number":7,"commits":1}"#.to_string(),
                _ if question.contains("/pulls/7/commits?") => {
                    format!(r#"[{{"sha":"{head}","commit":{{"message":"x"}}}}]"#)
                }
                _ => "[]".to_string(),
            })
        }));
        let args = ["forge", "comment", "7", "--dry-run", "--json"];
        let ran = run_on(&args, &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        ran.json().get("records").and_then(Json::as_i64).unwrap()
    }

    /// What `sync` says that it would do with what is here, and how many records of each class would go. No transcript does.
    fn published(&self) -> (String, [u64; 4]) {
        let mut machine = Disturbed::new(&self.here.code);
        let ran = run_on(&["sync", "up", "--dry-run", "--json"], &mut machine);
        let one = super::about(&ran, "up");
        assert_eq!(super::transcripts(&one), [""; 0]);
        (super::text(&one, "published"), super::sent(&one))
    }

    fn git(&self, args: &[&str]) {
        git(&self.here.code, args);
    }

    /// A path among the state files of the remotes.
    fn at(&self, path: &str) -> String {
        let path = format!("{}/state/remotes/{path}", self.here.register());
        path.trim_end_matches('/').to_string()
    }

    /// Puts a link in the place of a file or a directory.
    fn is_a_link(&self, path: &str) {
        let away = self.here.dir.at("away");
        fs::rename(self.at(path), &away).unwrap();
        symlink(&away, self.at(path)).unwrap();
    }
}

type Change = fn(&State);

const LEDGER: &[&str] = &["ledger"];
const WITH_OTHER: &[&str] = &["ledger", "--commits", "upstream"];

/// What a dry run says when a run would send what has to go: here the withdrawal, which goes to a remote that has the link also
/// when the session is private by now (ARCHITECTURE section 5.5).
const OPEN: &str = "not sent";
/// Nothing else of the private session goes.
const THE_WITHDRAWAL: [u64; 4] = [0, 0, 1, 0];
const AGAIN: &str = "share again";
const UNFIT: &str = "unfit";
const NOT_TRIED: &str = "not tried";
const NOT_SHARED: &str = "not shared";
const NOT_SIGNED: &str = "not signed";

/// A state, how the remote is shared with before it, what changes, and what `sync` says then.
const STATES: [(&str, &[&str], Change, &str); 32] = [
    ("nothing changed", LEDGER, |_| {}, OPEN),
    ("with a remote for commits", WITH_OTHER, |_| {}, OPEN),
    (
        "a lower level",
        &["all"],
        |one| one.git(&["config", "register.up.share", "ledger"]),
        OPEN,
    ),
    (
        "no level",
        LEDGER,
        |one| one.git(&["config", "--unset", "register.up.share"]),
        NOT_SHARED,
    ),
    (
        "stopped",
        LEDGER,
        |one| drop(one.here.ok(&["share", "up", "none"])),
        NOT_SHARED,
    ),
    (
        "a level that is none",
        LEDGER,
        |one| one.git(&["config", "register.up.share", "some"]),
        AGAIN,
    ),
    (
        "commits are to be signed",
        LEDGER,
        |one| one.git(&["config", "register.sign", "true"]),
        OPEN,
    ),
    (
        "whether they are to be is no boolean",
        LEDGER,
        |one| one.git(&["config", "register.sign", "perhaps"]),
        NOT_SIGNED,
    ),
    (
        "a higher level",
        LEDGER,
        |one| one.git(&["config", "register.up.share", "all"]),
        AGAIN,
    ),
    (
        "commits is no name",
        LEDGER,
        |one| one.git(&["config", "register.up.commits", "..bad name"]),
        AGAIN,
    ),
    (
        "commits is empty",
        LEDGER,
        |one| one.git(&["config", "register.up.commits", ""]),
        AGAIN,
    ),
    (
        "another one for commits",
        LEDGER,
        |one| one.git(&["config", "register.up.commits", "upstream"]),
        AGAIN,
    ),
    (
        "the consent is a link",
        LEDGER,
        |one| one.is_a_link("up/consent"),
        NOT_TRIED,
    ),
    (
        "the directory is a link",
        LEDGER,
        |one| one.is_a_link("up"),
        NOT_TRIED,
    ),
    (
        "a link to nothing",
        LEDGER,
        |one| symlink("/nonexistent", one.at("up/error")).unwrap(),
        NOT_TRIED,
    ),
    (
        "two push URLs",
        LEDGER,
        |one| {
            for url in [&one.up, &one.other] {
                one.git(&["remote", "set-url", "--add", "--push", "up", url]);
            }
        },
        UNFIT,
    ),
    (
        "one push URL twice",
        LEDGER,
        |one| {
            for _ in 0..2 {
                one.git(&["remote", "set-url", "--add", "--push", "up", &one.up]);
            }
        },
        UNFIT,
    ),
    (
        "two URLs",
        LEDGER,
        |one| one.git(&["remote", "set-url", "--add", "up", &one.other]),
        UNFIT,
    ),
    (
        "a mirror",
        LEDGER,
        |one| one.git(&["config", "remote.up.mirror", "true"]),
        UNFIT,
    ),
    (
        "a helper",
        LEDGER,
        |one| one.git(&["config", "remote.up.vcs", "ext"]),
        NOT_TRIED,
    ),
    (
        "it leads elsewhere",
        LEDGER,
        |one| {
            let key = format!("url.{}.insteadOf", one.other);
            one.git(&["config", &key, &one.up]);
        },
        NOT_TRIED,
    ),
    (
        "the consent is damaged",
        LEDGER,
        |one| fs::write(one.at("up/consent"), "x").unwrap(),
        AGAIN,
    ),
    (
        "the consent is gone",
        LEDGER,
        |one| fs::remove_file(one.at("up/consent")).unwrap(),
        AGAIN,
    ),
    (
        "the consent cannot be read",
        LEDGER,
        |one| is_closed(&one.at("up/consent")),
        NOT_TRIED,
    ),
    (
        "the directory cannot be read",
        LEDGER,
        |one| is_closed(&one.at("up")),
        NOT_TRIED,
    ),
    (
        "what was accepted is damaged",
        LEDGER,
        |one| fs::write(one.at("up/trusted"), "x").unwrap(),
        NOT_TRIED,
    ),
    (
        "the remote is removed",
        LEDGER,
        |one| one.git(&["remote", "remove", "up"]),
        NOT_TRIED,
    ),
    (
        "its name has other letters",
        LEDGER,
        |one| one.git(&["config", "--rename-section", "remote.up", "remote.UP"]),
        NOT_TRIED,
    ),
    (
        "the one for commits is removed",
        WITH_OTHER,
        |one| one.git(&["remote", "remove", "upstream"]),
        UNFIT,
    ),
    (
        "the one for commits has a helper",
        WITH_OTHER,
        |one| one.git(&["config", "remote.upstream.vcs", "ext"]),
        UNFIT,
    ),
    // Nothing is pushed to that one, so it may be what `up` may not.
    (
        "the one for commits is a mirror",
        WITH_OTHER,
        |one| one.git(&["config", "remote.upstream.mirror", "true"]),
        OPEN,
    ),
    (
        "the one for commits has two push URLs",
        WITH_OTHER,
        |one| {
            for url in [&one.up, &one.other] {
                one.git(&["remote", "set-url", "--add", "--push", "upstream", url]);
            }
        },
        OPEN,
    ),
];

fn is_closed(path: &str) {
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-SYNC-001, DECISIONS D91 point 3: the comment counts the withdrawal of a private session exactly when
// `sync` would send to the remote that has the link. A state that `sync` cannot read is a no, and the comment is made.
#[test]
fn the_comment_and_sync_agree_on_who_is_shared_with() {
    let mut wrong = Vec::new();
    for (name, share, change, said) in STATES {
        let one = State::new(share);
        let before = one.records();
        one.here.ok(&["unlink", &one.head, KEY]);
        assert_eq!(one.records(), before + 1, "{name}");
        change(&one);
        // The administrator of a machine can read everything.
        let is_admin = name.ends_with("cannot be read")
            && fs::read_dir(one.at("up")).is_ok()
            && fs::read(one.at("up/consent")).is_ok();
        let said = if is_admin { OPEN } else { said };
        let (records, (published, sent)) = (one.records(), one.published());
        let goes = if said == OPEN { THE_WITHDRAWAL } else { [0; 4] };
        let is_counted = records == before + i64::from(said == OPEN);
        if !is_counted || published != said || sent != goes {
            wrong.push((name, records - before, published, sent));
        }
        let open = fs::Permissions::from_mode(0o700);
        let _ = fs::set_permissions(one.at("up"), open);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// REQ-FORGE-001, REQ-SYNC-001: the one state in which the two differ. Whether a remote answers shows only when it is asked, and the
// command asks none.
#[test]
fn a_remote_for_commits_that_does_not_answer_is_not_noticed() {
    let one = State::new(WITH_OTHER);
    let before = one.records();
    one.here.ok(&["unlink", &one.head, KEY]);
    fs::remove_dir_all(&one.other).unwrap();
    assert_eq!(
        (one.records(), one.published()),
        (before + 1, ("unreachable".to_string(), [0; 4]))
    );
}

// REQ-FORGE-001, REQ-NFR-004: when the directory with the state files of all remotes cannot be read, nothing says that this remote is
// shared with. The withdrawal does not count, and the comment is made.
#[test]
fn state_files_that_cannot_be_read_are_a_no() {
    let one = State::new(LEDGER);
    let before = one.records();
    one.here.ok(&["unlink", &one.head, KEY]);
    assert_eq!(one.records(), before + 1);
    is_closed(&one.at(""));
    // The administrator of a machine can read everything.
    let is_admin = fs::read_dir(one.at("")).is_ok();
    let records = one.records();
    let open = fs::Permissions::from_mode(0o700);
    fs::set_permissions(one.at(""), open).unwrap();
    assert_eq!(records, before + i64::from(is_admin));
}

// REQ-NFR-004: when the state files of all remotes are behind a link, both commands refuse the register.
#[test]
fn neither_uses_state_files_behind_a_link() {
    let one = State::new(LEDGER);
    one.is_a_link("");
    for args in [&["forge", "comment", "7"][..], &["sync", "up", "--dry-run"]] {
        let ran = one.here.run(args);
        assert_eq!(ran.status, 2);
        assert!(ran.err.contains("is a symbolic link"), "{}", ran.err);
    }
}

// REQ-SYNC-002, REQ-SYNC-003: a file system that does not tell the letters apart finds the state of `UP` where that of `up`
// would be. `sync` stops there, and takes it neither for that of `up` nor for none. Not every file system is one, so the
// directory gets its other name between the look for it and the look at how it is called.
#[test]
fn state_files_of_another_name_stop_a_sync() {
    let one = State::new(LEDGER);
    let other = format!(
        "{:?} belongs to a name that differs from 'up'",
        one.at("UP")
    );
    // There the renamed directory is still found as `up`, so each look before the last one sees it too.
    let folds_case = fs::exists(one.at("UP")).unwrap();
    let mut stopped = 0;
    for at in 1.. {
        let (from, to) = (one.at("up"), one.at("UP"));
        let mut machine = Disturbed::new(&one.here.code);
        machine.before_call = Some((at, Box::new(move || fs::rename(&from, &to).unwrap())));
        let ran = run_on(&["sync", "up", "--dry-run", "--json"], &mut machine);
        if machine.calls < at {
            break;
        }
        fs::rename(one.at("UP"), one.at("up")).unwrap();
        if ran.err.contains(&other) {
            let asked = machine.git.iter().filter(|git| git.contains("ls-remote"));
            assert_eq!((ran.status, asked.count()), (2, 0), "{at}: {ran:?}");
            assert_eq!(
                super::text(&super::about(&ran, "up"), "published"),
                NOT_TRIED
            );
            stopped += 1;
        }
    }
    match folds_case {
        true => assert!(stopped >= 1, "no look saw the other name"),
        false => assert_eq!(stopped, 1, "the one moment between the two looks"),
    }
}
