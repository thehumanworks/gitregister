//! `verify` and the signatures of what was published. The commits are made with plain Git and keys of the test, and each
//! check runs with both versions of Git.

mod from;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use register_core::ids::CommitId;
use register_core::json::Json;
use register_kernel::names::{LEDGER_REF, remote_ledger_ref};

use from::{advice, after_signed};

use super::{Planted, below, of, results};
use crate::disturbed::Disturbed;
use crate::drain::commits::made;
use crate::drain::{CLAUDE, CLAUDE_ID, claude};
use crate::make::link;
use crate::processes::{Counted, gits};
use crate::support::plain_env;
use crate::{Ran, git, run_on};

/// The owner of the accepted key and the comment in it. No output has either.
const OWNER: &str = "somebody@owner.example";

/// What is said when a published commit has no signature.
const FOR_GOOD: &str = "  A published commit cannot be signed afterwards, so this check goes on naming it. The next one that 'sync' signs covers all records before it.";

/// A register, a user who signs with SSH, and remotes to which somebody published.
struct Signed {
    planted: Planted,
    /// The Git that the program finds.
    git: std::path::PathBuf,
}

/// What a run gave, and the commits whose signatures Git was asked for.
struct Looked {
    ran: Ran,
    asked: Vec<String>,
    /// Every command of Git.
    commands: Vec<String>,
}

impl Looked {
    /// The line of the signatures without its name.
    fn line(&self) -> &str {
        let line = self.ran.out.lines().nth(2).unwrap();
        line.strip_prefix("signatures  ").unwrap()
    }
}

impl Signed {
    fn new(git_program: &Path, format: &str) -> Signed {
        let planted = Planted::new(format);
        let dir = &planted.fixture.dir;
        fs::create_dir(dir.at("home")).unwrap();
        let signed = Signed {
            git: git_program.to_path_buf(),
            planted,
        };
        signed.set("gpg.format", "ssh");
        let allowed = signed.at("allowed");
        signed.set("gpg.ssh.allowedSignersFile", &allowed);
        for key in ["good", "other"] {
            signed.command(
                "ssh-keygen",
                &[
                    "-q",
                    "-t",
                    "ed25519",
                    "-N",
                    "",
                    "-C",
                    OWNER,
                    "-f",
                    &signed.at(key),
                ],
            );
        }
        signed.accept(&["good"]);
        signed
    }

    fn at(&self, name: &str) -> String {
        self.planted.fixture.dir.at(name)
    }

    /// Changes the configuration of the user.
    fn set(&self, key: &str, value: &str) {
        git(
            "/",
            &["config", "--file", &self.at("home/.gitconfig"), key, value],
        );
    }

    fn unset(&self, key: &str) {
        git(
            "/",
            &[
                "config",
                "--file",
                &self.at("home/.gitconfig"),
                "--unset",
                key,
            ],
        );
    }

    /// Has Git accept what these keys sign, and nothing else.
    fn accept(&self, keys: &[&str]) {
        let public = |key: &&str| fs::read_to_string(self.at(&format!("{key}.pub"))).unwrap();
        let lines: Vec<String> = keys
            .iter()
            .map(|key| format!("{OWNER} {}", public(key)))
            .collect();
        fs::write(self.at("allowed"), lines.concat()).unwrap();
    }

    /// Runs a program as the user in the code repository.
    fn command(&self, program: &str, args: &[&str]) -> Output {
        self.command_with(program, args, &[])
    }

    fn command_with(&self, program: &str, args: &[&str], more: &[(&str, &str)]) -> Output {
        let home = self.at("home");
        let output = Command::new(program)
            .args(args)
            .current_dir(&self.planted.fixture.code)
            .env_clear()
            .envs(plain_env(home.as_ref()))
            .envs(more.iter().copied())
            .output();
        output.unwrap()
    }

    /// The commit that another clone would have published: with the tree of the ledger here, signed or not. No ref has it.
    fn commit(&self, key: Option<&str>, parent: Option<&CommitId>) -> CommitId {
        self.with_parents(key, parent.as_slice())
    }

    fn with_parents(&self, key: Option<&str>, parents: &[&CommitId]) -> CommitId {
        let tree = format!("{}^{{tree}}", self.planted.head.as_str());
        let tree = git(&self.planted.store, &["rev-parse", &tree]);
        let mut args = vec!["commit-tree".to_string(), "-m".into(), "publish".into()];
        args.extend(key.map(|key| format!("-S{}", self.at(key))));
        args.extend(
            parents
                .iter()
                .map(|parent| format!("-p{}", parent.as_str())),
        );
        args.push(tree.trim_end().to_string());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let objects = format!("{}/objects", self.planted.store);
        let who = [
            ("GIT_OBJECT_DIRECTORY", objects.as_str()),
            ("GIT_AUTHOR_NAME", "gitregister"),
            ("GIT_AUTHOR_EMAIL", "gitregister@localhost"),
            ("GIT_COMMITTER_NAME", "gitregister"),
            ("GIT_COMMITTER_EMAIL", "gitregister@localhost"),
        ];
        let made = self.command_with("git", &args, &who);
        let words = String::from_utf8_lossy(&made.stderr);
        assert!(made.status.success(), "{words}");
        CommitId::new(String::from_utf8(made.stdout).unwrap().trim_end()).unwrap()
    }

    /// Has the store keep this commit as the ledger of a remote.
    fn publish(&self, remote: &str, commit: &CommitId) {
        let name = remote_ledger_ref(remote).unwrap();
        git(&self.planted.store, &["update-ref", &name, commit.as_str()]);
    }

    /// Publishes a commit after another, and gives it.
    fn next(&self, remote: &str, key: Option<&str>, parent: Option<&CommitId>) -> CommitId {
        let commit = self.commit(key, parent);
        self.publish(remote, &commit);
        commit
    }

    fn run(&self, arguments: &[&str]) -> Looked {
        let counted = Counted::new(&self.planted.fixture, &self.git);
        let mut machine = Disturbed::on(counted.host());
        let ran = run_on(arguments, &mut machine);
        let commands = machine.git.iter();
        let asked = commands.filter(|line| line.contains("verify-commit"));
        let asked = asked.map(|line| line.rsplit(' ').next().unwrap().to_string());
        for text in [&ran.out, &ran.err] {
            assert!(!text.contains("owner.example"), "{text}");
        }
        let mut asked: Vec<String> = asked.collect();
        asked.sort();
        let commands = machine.git;
        Looked {
            ran,
            asked,
            commands,
        }
    }

    fn note(&self) -> String {
        fs::read_to_string(self.planted.state()).unwrap()
    }

    /// The note with these ledger commits of remotes.
    fn noted(&self, signed: &[&CommitId]) -> String {
        let head = self.planted.head.as_str();
        let mut ids: Vec<String> = signed
            .iter()
            .map(|id| format!("\"{}\"", id.as_str()))
            .collect();
        ids.sort();
        let signed = match ids.len() {
            0 => String::new(),
            _ => format!("\"signed\":[{}],", ids.join(",")),
        };
        format!("{{\"commit\":\"{head}\",{signed}\"t\":\"verified\",\"v\":1}}")
    }
}

/// Runs `test` with each Git, once for each format of a repository.
fn each(test: impl Fn(Signed)) {
    for git in gits() {
        for format in ["sha1", "sha256"] {
            test(Signed::new(&git, format));
        }
    }
}

fn sorted(commits: &[&CommitId]) -> Vec<String> {
    let mut ids: Vec<String> = commits.iter().map(|id| id.as_str().to_string()).collect();
    ids.sort();
    ids
}

const ALL_PASS: [&str; 4] = ["pass", "pass", "pass", "pass"];

// REQ-LEDGER-003: every published commit is looked at once, the first one too, and then only the new ones.
#[test]
fn signed_ledgers_pass_and_only_new_commits_are_looked_at() {
    each(|signed| {
        signed.set("commit.gpgsign", "true");
        let first = signed.next("origin", Some("good"), None);
        let second = signed.next("origin", Some("good"), Some(&first));
        signed.publish("fork", &first);
        let looked = signed.run(&["verify"]);
        assert_eq!(results(&looked.ran), ALL_PASS, "{}", looked.ran.out);
        assert_eq!(
            looked.line(),
            "pass         2 published commits checked now: 2 accepted, 0 unsigned, 0 refused; 0 accepted by an earlier check"
        );
        assert_eq!(looked.asked, sorted(&[&first, &second]));
        assert_eq!((looked.ran.status, looked.ran.err.as_str()), (0, ""));
        assert!(below(&looked.ran).is_empty());
        assert_eq!(signed.note(), signed.noted(&[&first, &second]));

        let again = signed.run(&["verify"]);
        assert_eq!(
            again.line(),
            "pass         0 published commits checked now: 0 accepted, 0 unsigned, 0 refused; 2 accepted by an earlier check"
        );
        assert_eq!((again.asked.len(), again.ran.status), (0, 0));

        let third = signed.next("origin", Some("good"), Some(&second));
        let new = signed.run(&["verify"]);
        assert!(
            new.line()
                .contains("1 published commit checked now: 1 accepted")
        );
        assert_eq!(new.asked, sorted(&[&third]));
        // One for each remote, whatever was noted before.
        assert_eq!(signed.note(), signed.noted(&[&first, &third]));

        let full = signed.run(&["verify", "--full"]);
        assert!(
            full.line()
                .contains("3 accepted, 0 unsigned, 0 refused; 0 accepted by")
        );
        assert_eq!(full.asked, sorted(&[&first, &second, &third]));

        // A remote whose copy is gone leaves the note.
        let name = remote_ledger_ref("fork").unwrap();
        git(&signed.planted.store, &["update-ref", "-d", &name]);
        signed.run(&["verify"]);
        assert_eq!(signed.note(), signed.noted(&[&third]));
    });
}

// REQ-LEDGER-003: an unsigned commit and one by a stranger fail, are named with their remotes, and fail again until they
// are gone. The commits before them do not hide them, and neither does a check that did not look at signatures.
#[test]
fn an_unsigned_commit_fails_until_it_is_gone() {
    each(|mut signed| {
        let first = signed.next("origin", Some("good"), None);
        assert_eq!(signed.run(&["verify", "--require-signed"]).ran.status, 0);
        let bare = signed.commit(None, Some(&first));
        let stranger = signed.commit(Some("other"), Some(&bare));
        signed.publish("origin", &stranger);
        signed.publish("fork", &bare);
        // The history of the ledger is noted as good whatever the signatures say.
        let head = signed.planted.add([of(&link(7, 1, 0))]);
        assert_eq!(signed.planted.head, head);
        let plain = signed.run(&["verify"]);
        assert_eq!(results(&plain.ran)[2], "not checked");
        assert_eq!((plain.ran.status, plain.asked.len()), (0, 0));
        assert_eq!(signed.note(), signed.noted(&[&first]));

        let objects = format!("{}/objects", signed.planted.store);
        let command = format!(
            "GIT_OBJECT_DIRECTORY='{objects}' git verify-commit {}",
            stranger.as_str()
        );
        let lines = [
            "signatures: 2 problems".to_string(),
            format!("  {} (fork, origin): it has no signature", bare.as_str()),
            format!(
                "  {} (origin): Git does not accept its signature",
                stranger.as_str()
            ),
            FOR_GOOD.to_string(),
            after_signed("fork", &bare),
            after_signed("origin", &bare),
            format!("  To see why Git does not accept one, run here: {command}"),
        ];
        for _ in 0..2 {
            let looked = signed.run(&["verify", "--require-signed"]);
            assert_eq!(
                looked.line(),
                "fail         2 published commits checked now: 0 accepted, 1 unsigned, 1 refused; 1 accepted by an earlier check"
            );
            assert_eq!(below(&looked.ran), lines);
            assert_eq!((looked.ran.status, looked.ran.err.as_str()), (1, ""));
            // Nobody has to ask Git about a commit without a signature.
            assert_eq!(looked.asked, sorted(&[&stranger]));
            assert_eq!(signed.note(), signed.noted(&[&first]));
        }
        // The command that is shown works, and Git names what is wrong. It is for the person alone.
        let said = signed.command("sh", &["-c", &command]);
        let words = String::from_utf8(said.stderr).unwrap();
        assert!(
            !said.status.success() && words.contains("No principal matched"),
            "{words}"
        );

        // Everything is looked at again, and nothing is noted as accepted any more.
        let full = signed.run(&["verify", "--require-signed", "--full"]);
        assert!(
            full.line()
                .contains("3 published commits checked now: 1 accepted, 1 unsigned, 1 refused; 0 ")
        );
        assert_eq!(full.ran.status, 1);
        assert_eq!(signed.note(), signed.noted(&[]));

        // Accepting the stranger cures one of the two, and the history without them both.
        signed.accept(&["good", "other"]);
        let looked = signed.run(&["verify", "--require-signed"]);
        assert_eq!(
            below(&looked.ran),
            [
                "signatures: 1 problem",
                &lines[1],
                &lines[3],
                &lines[4],
                &lines[5]
            ]
        );
        for remote in ["origin", "fork"] {
            signed.publish(remote, &first);
        }
        let looked = signed.run(&["verify", "--require-signed"]);
        assert_eq!(results(&looked.ran)[2], "pass");
        assert_eq!(looked.ran.status, 0);
        assert_eq!(signed.note(), signed.noted(&[&first]));
    });
}

// REQ-LEDGER-003: what was accepted can become untrue with the keys. The answer says what it did not look at, and `--full`
// asks again.
#[test]
fn a_change_of_the_keys_is_seen_by_a_full_check() {
    let signed = Signed::new(&gits()[0], "sha1");
    signed.set("register.sign", "true");
    signed.next("origin", Some("good"), None);
    assert_eq!(signed.run(&["verify"]).ran.status, 0);
    signed.accept(&["other"]);
    let plain = signed.run(&["verify"]);
    assert!(
        plain
            .line()
            .starts_with("pass         0 published commits checked now")
    );
    assert!(plain.line().ends_with("; 1 accepted by an earlier check"));
    let document = signed.run(&["verify", "--json"]).ran.json();
    let member = |name: &str| document.get("signatures").unwrap().get(name).cloned();
    let number = |number: &str| Some(Json::Number(number.to_string()));
    assert_eq!(member("checked"), number("0"));
    assert_eq!(member("acceptedEarlier"), number("1"));
    let full = signed.run(&["verify", "--full"]);
    assert_eq!(
        (full.ran.status, results(&full.ran)[2].as_str()),
        (1, "fail")
    );
    // It is not forgotten that it failed.
    assert_eq!(signed.run(&["verify"]).ran.status, 1);
}

// REQ-LEDGER-004, ARCHITECTURE section 5.5 "Signing": who asks for signatures. One read of the configuration is all that a
// check costs when nobody does.
#[test]
fn the_configuration_says_whether_signatures_are_checked() {
    let signed = Signed::new(&gits()[0], "sha1");
    signed.next("origin", None, None);
    let not_required = "not checked  signing is not required";
    for (settings, expected) in [
        (&[][..], not_required),
        (&[("commit.gpgsign", "false")], not_required),
        (
            &[("commit.gpgsign", "true"), ("register.sign", "false")],
            not_required,
        ),
        (
            &[("commit.gpgsign", "nonsense"), ("register.sign", "off")],
            not_required,
        ),
        (&[("commit.gpgsign", "true")], "fail"),
        (
            &[("commit.gpgsign", "false"), ("register.sign", "yes")],
            "fail",
        ),
    ] {
        settings
            .iter()
            .for_each(|(key, value)| signed.set(key, value));
        let looked = signed.run(&["verify"]);
        assert!(
            looked.line().starts_with(expected),
            "{settings:?}: {}",
            looked.line()
        );
        assert_eq!(looked.ran.status, u8::from(expected == "fail"));
        // Asked for by name, they are checked whatever the configuration says.
        let named = signed.run(&["verify", "--require-signed"]);
        assert_eq!(
            (results(&named.ran)[2].as_str(), named.ran.status),
            ("fail", 1)
        );
        settings.iter().for_each(|(key, _)| signed.unset(key));
    }
}

// REQ-LEDGER-004: a value that is no boolean is never read as "no". The rest of the check is made all the same.
#[test]
fn a_value_that_is_no_boolean_leaves_the_question_open() {
    let signed = Signed::new(&gits()[0], "sha1");
    signed.next("origin", Some("good"), None);
    assert_eq!(signed.run(&["verify", "--require-signed"]).ran.status, 0);
    let note = signed.note();
    for key in ["register.sign", "commit.gpgSign"] {
        signed.set(key, "s3cret");
        let looked = signed.run(&["verify"]);
        assert_eq!(
            looked.line(),
            format!(
                "not checked  whether signing is required cannot be told, because {key} is neither true nor false"
            )
        );
        assert_eq!(results(&looked.ran)[..2], ["pass", "pass"]);
        assert_eq!(looked.ran.status, 2);
        assert_eq!(
            looked.ran.err,
            format!(
                "gitregister: {key} is neither true nor false, so the signatures were not checked. Run 'git config --show-origin --get-all {key}' to see where it is set, and correct it there.\n"
            )
        );
        let document = signed.run(&["verify", "--json"]).ran;
        assert_eq!(document.status, 2);
        assert!(document.json().get("error").is_some());
        assert_eq!(signed.note(), note);
        assert_eq!(signed.run(&["verify", "--require-signed"]).ran.status, 0);
        signed.unset(key);
    }
}

// REQ-LEDGER-003: a missing program is no verdict. The answer names a command that shows what Git says.
#[test]
fn a_signature_program_that_is_missing_is_no_verdict() {
    each(|signed| {
        let first = signed.next("origin", Some("good"), None);
        signed.set("gpg.ssh.program", &signed.at("nowhere"));
        let looked = signed.run(&["verify", "--require-signed"]);
        assert_eq!(
            looked.line(),
            "not checked  Git could not run the program that checks signatures; 1 published commit checked now: 0 accepted, 0 unsigned, 0 refused, 1 not verified; 0 accepted by an earlier check"
        );
        assert_eq!(looked.ran.status, 2);
        let command = format!(
            "GIT_OBJECT_DIRECTORY='{}/objects' git verify-commit {}",
            signed.planted.store,
            first.as_str()
        );
        assert!(
            looked.ran.err.contains(&format!("run here: {command}. ")),
            "{}",
            looked.ran.err
        );
        assert_eq!(signed.note(), signed.noted(&[]));
        let words = signed.command("sh", &["-c", &command]).stderr;
        let words = String::from_utf8(words).unwrap();
        assert!(words.contains("nowhere"), "{words}");

        // What is certain comes first, and then the rest is not lost.
        let bare = signed.next("fork", None, None);
        let looked = signed.run(&["verify", "--require-signed"]);
        assert_eq!((looked.ran.status, looked.ran.err.as_str()), (1, ""));
        let lines = [
            "signatures: 2 problems".to_string(),
            format!("  {} (fork): it has no signature", bare.as_str()),
            format!(
                "  {} (origin): Git could not run the program that checks its signature",
                first.as_str()
            ),
            FOR_GOOD.to_string(),
            advice("fork", &bare),
        ];
        assert_eq!(below(&looked.ran), lines);
    });
}

// REQ-LEDGER-003: a ledger of which something is missing is never a pass, whatever was accepted before.
#[test]
fn a_ledger_that_cannot_be_read_whole_fails() {
    let signed = Signed::new(&gits()[0], "sha1");
    signed.set("register.sign", "true");
    let first = signed.next("origin", Some("good"), None);
    let second = signed.next("origin", Some("good"), Some(&first));
    assert_eq!(signed.run(&["verify"]).ran.status, 0);
    let line = "  the ledger of origin: not all of its history can be read, so it is not known what was published there";
    let fails = || {
        for arguments in [&["verify"][..], &["verify", "--full"], &["verify"]] {
            let looked = signed.run(arguments);
            assert_eq!(results(&looked.ran)[2], "fail", "{}", looked.ran.out);
            assert_eq!(below(&looked.ran), ["signatures: 1 problem", line]);
            assert_eq!(looked.ran.status, 1);
        }
    };
    let (start, rest) = first.as_str().split_at(2);
    let object = format!("{}/objects/{start}/{rest}", signed.planted.store);
    fs::rename(&object, signed.at("aside")).unwrap();
    fails();
    fs::rename(signed.at("aside"), &object).unwrap();
    assert_eq!(signed.run(&["verify"]).ran.status, 0);

    let name = remote_ledger_ref("origin").unwrap();
    fs::write(format!("{}/{name}", signed.planted.store), "nonsense\n").unwrap();
    fails();
    fs::write(
        format!("{}/{name}", signed.planted.store),
        format!("{}\n", second.as_str()),
    )
    .unwrap();
    assert_eq!(signed.run(&["verify"]).ran.status, 0);
}

// REQ-LEDGER-003, REQ-NFR-006: the members of the document.
#[test]
fn the_document_names_each_commit_that_fails() {
    let signed = Signed::new(&gits()[0], "sha1");
    let first = signed.next("origin", Some("good"), None);
    let bare = signed.next("origin", None, Some(&first));
    let stranger = signed.next("origin", Some("other"), Some(&bare));
    fs::create_dir_all(format!(
        "{}/refs/register/remotes/broken",
        signed.planted.store
    ))
    .unwrap();
    let broken = remote_ledger_ref("broken").unwrap();
    fs::write(format!("{}/{broken}", signed.planted.store), "x\n").unwrap();
    let out = signed
        .run(&["verify", "--require-signed", "--json"])
        .ran
        .out;
    let expected = format!(
        r#""signatures":{{"result":"fail","checked":3,"accepted":1,"unsigned":1,"refused":1,"notVerified":0,"acceptedEarlier":0,"remotesNotRead":["broken"],"commits":[{{"commit":"{}","remotes":["origin"],"reason":"not accepted"}},{{"commit":"{}","remotes":["origin"],"reason":"not signed"}}]}}"#,
        stranger.as_str(),
        bare.as_str()
    );
    assert!(out.contains(&expected), "{out}");
}

// REQ-LEDGER-003: a long list does not fill the screen. The document has all.
#[test]
fn ten_commits_are_named_and_the_rest_is_counted() {
    let signed = Signed::new(&gits()[0], "sha1");
    let mut last = None;
    for _ in 0..12 {
        last = Some(signed.commit(None, last.as_ref()));
    }
    let last = last.unwrap();
    signed.publish("origin", &last);
    let ran = signed.run(&["verify", "--require-signed"]).ran;
    let lines = below(&ran);
    assert_eq!(lines.len(), 14, "{}", ran.out);
    assert_eq!(lines[0], "signatures: 12 problems");
    let advice = advice("origin", &last);
    assert_eq!(lines[11..], ["  and 2 more", FOR_GOOD, &advice]);
    let document = signed
        .run(&["verify", "--require-signed", "--json"])
        .ran
        .json();
    let commits = document.get("signatures").unwrap().get("commits").unwrap();
    assert!(matches!(commits, Json::Array(commits) if commits.len() == 12));
}

// REQ-LEDGER-003, REQ-LEDGER-004: what this clone keeps for itself is not published, and nobody signs it.
#[test]
fn the_local_ledger_is_not_looked_at() {
    let mut signed = Signed::new(&gits()[0], "sha1");
    signed.set("commit.gpgsign", "true");
    let without = signed.run(&["verify"]);
    assert_eq!(without.line(), "not checked  no ledger of a remote is here");
    assert_eq!((without.ran.status, without.ran.err.as_str()), (0, ""));
    let published = signed.next("origin", Some("good"), None);
    let local = signed.planted.add([of(&link(7, 1, 0))]);
    let tree = format!("{}^{{tree}}", local.as_str());
    let store = signed.planted.store.clone();
    let args = [
        "commit-tree",
        "-m",
        "merge",
        "-p",
        local.as_str(),
        "-p",
        published.as_str(),
        &tree,
    ];
    let merge = git(&store, &args);
    crate::plant::point(&store, LEDGER_REF, merge.trim_end());
    let looked = signed.run(&["verify"]);
    assert!(looked.line().starts_with("pass  "), "{}", looked.ran.out);
    assert_eq!(looked.ran.status, 0);
    assert_eq!(looked.asked, sorted(&[&published]));
}

// REQ-LEDGER-003: the note is a cache. Damage to the part about signatures costs one look, and an older one is taken.
#[test]
fn a_note_without_good_words_about_signatures_accepts_none() {
    let signed = Signed::new(&gits()[0], "sha1");
    let first = signed.next("origin", Some("good"), None);
    let run = || signed.run(&["verify", "--require-signed"]);
    run();
    let good = signed.note();
    let id = first.as_str();
    let list = format!("[\"{id}\"]");
    for note in [
        signed.noted(&[]),
        good.replace(&list, "7"),
        good.replace(id, "abc"),
        good.replace(id, &"5".repeat(40)),
    ] {
        fs::write(signed.planted.state(), note).unwrap();
        let looked = run();
        assert_eq!(looked.ran.status, 0);
        let line = looked.ran.out.lines().next().unwrap();
        assert!(line.ends_with("nothing new since the last check"), "{line}");
        assert_eq!(looked.asked, sorted(&[&first]));
        assert_eq!(signed.note(), good);
    }
}

// REQ-LEDGER-004, REQ-CAPTURE-008: a hook, the drain, `link` and `verify` never sign, whatever the user asks for. A key that
// is not there would be noticed too.
#[test]
fn nothing_but_a_publication_is_signed() {
    let signed = Signed::new(&gits()[0], "sha1");
    let fixture = &signed.planted.fixture;
    signed.set("commit.gpgsign", "true");
    signed.set("register.sign", "true");
    signed.set("user.signingkey", &signed.at("nowhere"));
    let head = fixture.commit(60, &["x"]);
    let transcript = fixture.place("p/s.jsonl", fixture.told(CLAUDE, &head));
    fixture.queue(
        1,
        made(
            &fixture.code,
            60,
            &head,
            &[("claude-code", Some(CLAUDE_ID))],
        ),
    );
    fixture.stop(2, &claude(CLAUDE_ID), &transcript);
    let counted = Counted::new(fixture, &signed.git);
    let mut before = git(&signed.planted.store, &["rev-parse", LEDGER_REF]);
    for arguments in [
        &["drain"][..],
        &["link", head.as_str(), "codex:8"],
        &["hook", "post-commit"],
        &["verify"],
    ] {
        let ran = run_on(arguments, counted.host());
        assert_eq!(ran.status, 0, "{arguments:?}: {}", ran.err);
        let started = fs::read_to_string(signed.at("started")).unwrap();
        let signs = |line: &&str| line.contains("commit-tree") || line.contains(" -S");
        assert_eq!(started.lines().find(signs), None, "{arguments:?}");
        // The first two wrote a commit.
        let after = git(&signed.planted.store, &["rev-parse", LEDGER_REF]);
        let writes = ["drain", "link"].contains(&arguments[0]);
        assert_eq!(after != before, writes, "{arguments:?}");
        before = after;
    }
    let text = git(&signed.planted.store, &["cat-file", "commit", LEDGER_REF]);
    assert!(!text.contains("gpgsig"), "{text}");
}
