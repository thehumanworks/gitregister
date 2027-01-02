//! The commands about a signature as Git gets them: their arguments, their variables, and no other form of them.

use std::fs;

use register_core::check::Signature;
use register_host::fake::FakeHost;
use register_host::{Host, HostError, Locked, Repo};

use super::{AT, named};
use crate::support::{Footprint, git};
use crate::{Field, assert_same, script};

/// The variables of the last command with this word that the Git in `bin` wrote down.
fn variables(field: &Field, command: &str) -> Vec<String> {
    let seen = fs::read_to_string(field.at(command)).unwrap();
    let names = ["GIT", "LC_ALL", "SSH_", "GPG_", "GNUPG", "DISPLAY"];
    let is_known = |line: &&str| {
        let of_every_test = ["GIT_CONFIG_NOSYSTEM", "GIT_CEILING_DIRECTORIES"];
        !of_every_test.iter().any(|name| line.starts_with(name))
    };
    let lines = seen.lines().filter(is_known);
    let lines = lines.filter(|line| names.iter().any(|name| line.starts_with(name)));
    let mut lines: Vec<String> = lines.map(str::to_string).collect();
    lines.sort();
    lines
}

// REQ-LEDGER-004, REQ-STORE-004, REQ-STORE-007: the variables of these commands, whole. A key agent and a question for a password
// need those of the user; nothing that names a repository or asks for a trace comes through. The signature is made with the
// directory of the run as the only place for objects.
#[test]
fn the_commands_about_a_signature_have_these_variables() {
    let field = Field::new("", "sha1");
    field.sign_with_ssh();
    let key = field.accepted_key("key");
    let code = field.clone("a").code;
    let (real, bin) = (field.real_git(), field.at("bin"));
    let seen = field.at("");
    let body = format!(
        "case \"$*\" in *--batch*) exec '{real}' \"$@\";; esac; for arg; do case $arg in commit-tree|verify-commit|pack-objects|cat-file|hash-object) env > '{seen}'$arg; echo \"$@\" > '{seen}'$arg.args; break;; esac; done; exec '{real}' \"$@\""
    );
    script(&format!("{bin}/git"), &body);
    let path = format!("{bin}:{}", field.path());
    let user = [
        ("DISPLAY", ":9"),
        ("GNUPGHOME", "/g"),
        ("GPG_TTY", "/dev/pts/9"),
        ("LC_ALL", "de_DE"),
        ("SSH_ASKPASS", "/ask"),
        ("SSH_AUTH_SOCK", "/no/agent"),
    ];
    let git_dir = format!("{code}/.git");
    let mut given = user.to_vec();
    given.extend([
        ("PATH", path.as_str()),
        ("GIT_ALTERNATE_OBJECT_DIRECTORIES", "/x"),
        ("GIT_AUTHOR_DATE", "1 +0000"),
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "gpg.format"),
        ("GIT_CONFIG_VALUE_0", "x509"),
        ("GIT_CURL_VERBOSE", "1"),
        // How a hook names the repository, so it is right here, and gone in what follows.
        ("GIT_DIR", &git_dir),
        ("GIT_INDEX_FILE", "/x"),
        ("GIT_TRACE", "1"),
        ("GIT_TRACE2_EVENT", "2"),
    ]);
    let mut a = field.open_with(&code, &given);
    // For a person who typed the command the program is theirs.
    a.host.ask_nobody(false);
    let first = a.commit(&[("first", "1\n")], &[]);
    let asked = a.prepared(&first, Some(&first), named(&key));
    a.sign(asked).unwrap();
    let of_person = variables(&field, "commit-tree");
    assert!(of_person.contains(&"SSH_ASKPASS=/ask".to_string()));
    let asks_nobody = |line: &String| line.contains("PROMPT") || line.starts_with("GIT_ASKPASS");
    assert!(!of_person.iter().any(asks_nobody), "{of_person:?}");
    a.host.ask_nobody(true);
    let one = a.commit(&[("one", "1\n")], &[]);
    let asked = a.prepared(&one, Some(&one), named(&key));
    let (own, tree) = (a.own(&asked), asked.tree.clone());
    let signed = a.sign(asked).unwrap();
    let made = a.store().bring_in(&signed, Locked::Held).unwrap();
    assert_eq!(a.signature(&made), Signature::Accepted);

    let store = format!("GIT_OBJECT_DIRECTORY={}/objects", a.layout.store());
    let own_objects = format!("GIT_OBJECT_DIRECTORY={own}");
    let both = [
        "GITREGISTER_OWN_GIT=1",
        "GIT_ASKPASS=false",
        "GIT_CONFIG_COUNT=1",
        "GIT_CONFIG_KEY_0=core.fsmonitor",
        "GIT_CONFIG_VALUE_0=false",
        "GIT_NO_LAZY_FETCH=1",
        "GIT_NO_REPLACE_OBJECTS=1",
        "GIT_SHALLOW_FILE=",
        "GIT_TERMINAL_PROMPT=0",
        "GIT_TRACE2=0",
        "GIT_TRACE2_EVENT=0",
        "GIT_TRACE2_PERF=0",
        "SSH_ASKPASS_REQUIRE=force",
    ];
    // Nobody watches these commands, so the program that would ask for a password is one that fails.
    let mut user = user;
    user[4].1 = "false";
    let of_user = user.map(|(name, value)| format!("{name}={value}"));
    let sorted = |lines: &[&[&str]]| {
        let mut lines: Vec<String> = lines.concat().iter().map(|line| line.to_string()).collect();
        lines.sort();
        lines
    };
    let of_user: Vec<&str> = of_user.iter().map(String::as_str).collect();
    let people = [
        "GIT_AUTHOR_NAME=gitregister",
        "GIT_AUTHOR_EMAIL=gitregister@localhost",
        "GIT_AUTHOR_DATE=@1766430000 +0000",
        "GIT_COMMITTER_NAME=gitregister",
        "GIT_COMMITTER_EMAIL=gitregister@localhost",
        "GIT_COMMITTER_DATE=@1766430000 +0000",
    ];
    let expected = sorted(&[&both, &[&own_objects], &of_user, &people]);
    assert_eq!(variables(&field, "commit-tree"), expected);

    // The program that checks says what could not be run, and that is read, so its language is fixed.
    let of_user: Vec<&str> = of_user
        .into_iter()
        .map(|line| {
            if line.starts_with("LC_ALL") {
                "LC_ALL=C"
            } else {
                line
            }
        })
        .collect();
    let date = ["GIT_AUTHOR_DATE=1 +0000"];
    let expected = sorted(&[&both, &[&store], &of_user, &date]);
    assert_eq!(variables(&field, "verify-commit"), expected);

    let args = |command: &str| fs::read_to_string(field.at(&format!("{command}.args"))).unwrap();
    let (tree, one, made) = (tree.as_str(), one.as_str(), made.as_str());
    let run = own.rsplit_once('/').unwrap().1;
    assert_eq!(
        args("commit-tree"),
        format!(
            "--git-dir={git_dir} -c i18n.commitEncoding=UTF-8 -c gitregister.at={AT} -c gitregister.in={run} commit-tree -S{key} -p {one} {tree}\n"
        )
    );
    assert_eq!(
        args("verify-commit"),
        format!("--git-dir={git_dir} verify-commit --raw {made}\n")
    );

    // The three on the store: without anything of the user, and one of them alone sees the store beside the directory.
    let of_store = [
        "GITREGISTER_OWN_GIT=1",
        "GIT_ASKPASS=false",
        "GIT_ATTR_NOSYSTEM=1",
        "GIT_CONFIG_COUNT=1",
        "GIT_CONFIG_GLOBAL=/dev/null",
        "GIT_CONFIG_KEY_0=core.fsmonitor",
        "GIT_CONFIG_VALUE_0=false",
        "GIT_NO_LAZY_FETCH=1",
        "GIT_NO_REPLACE_OBJECTS=1",
        "GIT_TERMINAL_PROMPT=0",
        "SSH_ASKPASS_REQUIRE=force",
    ];
    let user = user.map(|(name, value)| format!("{name}={value}"));
    let user: Vec<&str> = user.iter().map(String::as_str).collect();
    let from = format!(
        "GIT_ALTERNATE_OBJECT_DIRECTORIES=\"{}/objects\"",
        a.layout.store()
    );
    let own_and_store = [own_objects.as_str(), &from];
    for (command, objects, expected) in [
        (
            "pack-objects",
            &own_and_store[..],
            format!("pack-objects -q ../signing/{run}/pack/pack"),
        ),
        (
            "cat-file",
            &own_and_store[..1],
            format!("-c gitregister.in={run} cat-file commit {made}"),
        ),
        (
            "hash-object",
            &[],
            "-c core.fsync=loose-object hash-object -t commit -w --stdin".to_string(),
        ),
    ] {
        let found = variables(&field, command);
        assert_eq!(found, sorted(&[&of_store, &user, objects]), "{command}");
        let args = args(command);
        assert!(args.ends_with(&format!(" {expected}\n")), "{args}");
    }
}

// REQ-STORE-004: nothing else of the two commands runs, on the real host and on the one of the tests.
#[test]
fn no_other_form_of_the_two_commands_runs() {
    let field = Field::new("", "sha1");
    let mut a = field.clone("a");
    let before = Footprint::of(&a.code);
    let head = git(&a.code, &["rev-parse", "HEAD"]);
    let tree = git(&a.code, &["rev-parse", "HEAD^{tree}"]);
    let (head, tree) = (head.trim_end(), tree.trim_end());
    let start = [
        "-c",
        "i18n.commitEncoding=UTF-8",
        "-c",
        "gitregister.at=5",
        "-c",
        "gitregister.in=1-2-3",
    ];
    let with = |rest: &[&'static str]| [&start[..], rest].concat();
    let refused: Vec<Vec<&str>> = vec![
        vec!["commit-tree", tree],
        vec!["commit-tree", "-S", tree],
        [&with(&["commit-tree"])[..], &[tree]].concat(),
        [&with(&["commit-tree", "-S", "-F", "x"])[..], &[tree]].concat(),
        [&with(&["commit-tree", "-S", "-m", "x"])[..], &[tree]].concat(),
        with(&["commit-tree", "-S", "HEAD^{tree}"]),
        with(&["commit", "-S"]),
        [&start[..4], &["commit-tree", "-S", tree]].concat(),
        [
            &start[..5],
            &["gitregister.in=../..", "commit-tree", "-S", tree],
        ]
        .concat(),
        vec!["verify-commit", head],
        vec!["verify-commit", "--raw"],
        vec!["verify-commit", "--raw", "HEAD"],
        vec!["verify-commit", "--raw", head, head],
        vec!["verify-commit", "--verbose", head],
        vec!["verify-tag", "--raw", head],
    ];
    let mut fake = FakeHost::new();
    for args in &refused {
        for answer in [
            a.host.git(Repo::Code, args, b""),
            fake.git(Repo::Code, args, b""),
        ] {
            let is_refused = matches!(answer, Err(HostError::NotReading { .. }));
            assert!(is_refused, "{args:?}");
        }
    }
    assert_same(&before, &a.footprint());
}
