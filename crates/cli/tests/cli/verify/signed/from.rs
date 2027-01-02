//! `register.<remote>.signedFrom`: the commit up to which `verify` asks a remote's ledger for no signature.

use std::fs;

use register_core::ids::CommitId;
use register_core::json::Json;
use register_kernel::names::remote_ledger_ref;

use super::{FOR_GOOD, Looked, Signed, each, sorted};
use crate::disturbed::Disturbed;
use crate::processes::{Counted, gits};
use crate::verify::below;
use crate::{git, run_on};

const REQUIRED: [&str; 2] = ["verify", "--require-signed"];

impl Signed {
    /// Sets the key for a remote in the repository's own configuration, with Git and by hand.
    fn from(&self, remote: &str, value: &str) {
        let key = format!("register.{remote}.signedFrom");
        git(
            &self.planted.fixture.code,
            &["config", "--local", &key, value],
        );
    }

    fn without_from(&self, remote: &str) {
        let key = format!("register.{remote}.signedFrom");
        git(
            &self.planted.fixture.code,
            &["config", "--local", "--unset-all", &key],
        );
    }

    /// Publishes a line of commits for a remote, the first one first, each signed with a key or not.
    fn line(&self, remote: &str, keys: &[Option<&str>]) -> Vec<CommitId> {
        let mut line: Vec<CommitId> = Vec::new();
        for key in keys {
            line.push(self.next(remote, *key, line.last()));
        }
        line
    }

    /// The note with these ledger commits of remotes, accepted without those up to `from`.
    fn noted_from(&self, signed: &[&CommitId], from: &[&CommitId]) -> String {
        let from = sorted(from).join("\",\"");
        let end = "\"t\":\"verified\"";
        let with = format!("\"signedFrom\":[\"{from}\"],{end}");
        self.noted(signed).replace(end, &with)
    }
}

/// How the line of the signatures ends when the key counts.
fn left_out(count: u64) -> String {
    format!("; {count} left out by signedFrom")
}

pub fn advice(remote: &str, commit: &CommitId) -> String {
    let commit = commit.as_str();
    format!(
        "  If the ones of {remote} are from before your team signed, this leaves them out of the check: git config --local 'register.{remote}.signedFrom' {commit}"
    )
}

pub fn among_signed(remote: &str, commit: &CommitId) -> String {
    let commit = commit.as_str();
    format!(
        "  In the ledger of {remote}, {commit} has no signature, and commits that have one are before it or beside it. Ask who published it."
    )
}

fn not_left_out(remote: &str, commit: &CommitId) -> String {
    let commit = commit.as_str();
    format!(
        "  In the ledger of {remote}, {commit} has no signature and is neither the commit that signedFrom names nor one before it. Ask who published it."
    )
}

fn assert_fails(looked: &Looked, commits: &[(&CommitId, &str)]) {
    assert_eq!(looked.ran.status, 1, "{}", looked.ran.out);
    let lines = below(&looked.ran);
    let named: Vec<&str> = lines
        .into_iter()
        .filter(|line| line.ends_with("): it has no signature"))
        .collect();
    let expected: Vec<String> = commits
        .iter()
        .map(|(commit, remotes)| format!("  {} ({remotes}): it has no signature", commit.as_str()))
        .collect();
    assert_eq!(named, expected);
}

// REQ-LEDGER-006: the way of a team that begins to sign: red, the command that is printed, green, and red again when somebody
// publishes without a key.
#[test]
fn the_printed_command_leaves_out_what_came_before_the_first_signature() {
    each(|signed| {
        let good = Some("good");
        let line = signed.line("origin", &[None, None, None, good, good]);
        let red = signed.run(&REQUIRED);
        assert_fails(
            &red,
            &[
                (&line[2], "origin"),
                (&line[1], "origin"),
                (&line[0], "origin"),
            ],
        );
        assert!(!red.ran.out.contains("left out by"), "{}", red.ran.out);
        let lines = below(&red.ran);
        assert_eq!(lines[4..], [FOR_GOOD, &advice("origin", &line[2])]);

        let command = lines[5].split_once("check: ").unwrap().1;
        let ran = signed.command("sh", &["-c", command]);
        assert!(ran.status.success());
        let green = signed.run(&REQUIRED);
        assert_eq!(
            green.line(),
            "pass         2 published commits checked now: 2 accepted, 0 unsigned, 0 refused; 0 accepted by an earlier check; 3 left out by signedFrom"
        );
        assert_eq!((green.ran.status, green.ran.err.as_str()), (0, ""));
        assert!(below(&green.ran).is_empty());
        assert_eq!(green.asked, sorted(&[&line[3], &line[4]]));
        let note = signed.noted_from(&[&line[4]], &[&line[2]]);
        assert_eq!(signed.note(), note);

        // The next check remembers the two, and says of the three what it said before.
        let again = signed.run(&REQUIRED);
        assert_eq!(
            again.line(),
            "pass         0 published commits checked now: 0 accepted, 0 unsigned, 0 refused; 2 accepted by an earlier check; 3 left out by signedFrom"
        );
        assert_eq!((again.asked.len(), signed.note()), (0, note));

        let bare = signed.next("origin", None, line.last());
        let red = signed.run(&REQUIRED);
        assert_fails(&red, &[(&bare, "origin")]);
        assert!(red.line().ends_with(&left_out(3)));
        assert!(!red.ran.out.contains("git config"), "{}", red.ran.out);
        assert_eq!(
            below(&red.ran)[2..],
            [FOR_GOOD, &among_signed("origin", &bare)]
        );
    });
}

// REQ-LEDGER-006: `sync --restore` can join a start without a key with the signed ledger of before. The command would wave that start
// through, so it is offered only when everything signed came after the commit that it would name.
#[test]
fn no_command_is_offered_for_a_start_beside_something_signed() {
    each(|signed| {
        let good = Some("good");
        // The parents of a join are the new start first and then what was accepted last.
        let join = |start: &CommitId, last: &CommitId| {
            let join = signed.commit_on(good, &[start, last]);
            signed.publish("origin", &join);
        };
        let start = signed.commit(None, None);
        let start = signed.commit(None, Some(&start));
        for old in [&[good, good][..], &[None, good], &[Some("other")]] {
            let old = signed.line("origin", old);
            join(&start, old.last().unwrap());
            let red = signed.run(&REQUIRED);
            assert_eq!(red.ran.status, 1);
            let lines = below(&red.ran);
            assert!(!red.ran.out.contains("git config"), "{}", red.ran.out);
            assert!(lines.contains(&FOR_GOOD));
            let expected = among_signed("origin", &start);
            assert!(lines.contains(&expected.as_str()), "{}", red.ran.out);
        }

        // Nobody signed before the two were joined, and one commit has all of them before it.
        let old = signed.line("origin", &[None, None]);
        let both = signed.commit_on(None, &[&start, &old[1]]);
        signed.next("origin", good, Some(&both));
        let red = signed.run(&REQUIRED);
        assert_eq!(below(&red.ran).last(), Some(&&*advice("origin", &both)));
        signed.from("origin", both.as_str());
        let green = signed.run(&REQUIRED);
        assert_eq!(green.ran.status, 0, "{}", green.ran.out);
        assert!(green.line().ends_with(&left_out(5)), "{}", green.line());
    });
}

// REQ-LEDGER-006: who has named a commit gets no command that moves it on, also when nobody has signed since.
#[test]
fn no_command_is_offered_once_a_commit_is_named() {
    each(|signed| {
        let good = Some("good");
        for (keys, line_of) in [
            (
                &[None, None, None][..],
                not_left_out as fn(&str, &CommitId) -> String,
            ),
            (&[good, None, None], among_signed),
            (&[None, None, good, None], among_signed),
        ] {
            let line = signed.line("origin", keys);
            let last = line.last().unwrap();
            signed.from("origin", line[1].as_str());
            for arguments in [&REQUIRED[..], &["verify", "--require-signed", "--full"]] {
                let red = signed.run(arguments);
                assert_fails(&red, &[(last, "origin")]);
                assert!(red.line().ends_with(&left_out(2)), "{}", red.line());
                let lines = below(&red.ran);
                assert_eq!(lines[2..], [FOR_GOOD, &line_of("origin", last)]);
            }
        }
    });
}

// REQ-LEDGER-006: what was accepted beside commits that were left out says nothing once those are not left out any more.
#[test]
fn the_note_does_not_outlive_the_setting() {
    each(|signed| {
        signed.set("commit.gpgsign", "true");
        let good = Some("good");
        let line = signed.line("origin", &[None, None, None, good]);
        signed.from("origin", line[2].as_str());
        assert_eq!(signed.run(&["verify"]).ran.status, 0);
        let note = signed.note();
        let of_origin = |numbers: &[usize]| -> Vec<(&CommitId, &str)> {
            numbers.iter().map(|at| (&line[*at], "origin")).collect()
        };

        // Moved to an older commit, moved further, and gone: each plain check judges what is not left out now.
        signed.from("origin", line[1].as_str());
        let moved = signed.run(&["verify"]);
        assert_fails(&moved, &of_origin(&[2]));
        assert!(moved.line().ends_with(&left_out(2)));
        signed.from("origin", line[0].as_str());
        assert_fails(&signed.run(&["verify"]), &of_origin(&[2, 1]));
        signed.without_from("origin");
        for _ in 0..2 {
            let gone = signed.run(&["verify"]);
            assert_fails(&gone, &of_origin(&[2, 1, 0]));
            assert!(!gone.line().contains("left out"));
        }
        // What the note says is true still, for the setting that it names.
        assert_eq!(signed.note(), note);
        signed.from("origin", line[2].as_str());
        let back = signed.run(&["verify"]);
        assert_eq!((back.ran.status, back.asked.len()), (0, 0));

        // A full check that fails forgets both.
        signed.without_from("origin");
        assert_fails(&signed.run(&["verify", "--full"]), &of_origin(&[2, 1, 0]));
        assert_eq!(signed.note(), signed.noted(&[]));
    });
}

// REQ-LEDGER-006: two remotes can name the same commit. The note has it once, so it is the same when one of them no longer
// does, and that one has to be judged all the same.
#[test]
fn the_note_does_not_outlive_the_setting_of_one_of_two_remotes() {
    each(|signed| {
        signed.set("commit.gpgsign", "true");
        let line = signed.line("origin", &[None, None, Some("good")]);
        signed.accept(&["good", "other"]);
        let other = signed.next("fork", Some("other"), Some(&line[1]));
        for remote in ["origin", "fork"] {
            signed.from(remote, line[1].as_str());
        }
        let green = signed.run(&["verify"]);
        assert_eq!(green.ran.status, 0, "{}", green.ran.out);
        assert!(green.line().ends_with(&left_out(2)));
        let note = signed.noted_from(&[&line[2], &other], &[&line[1]]);
        assert_eq!(signed.note(), note);

        signed.without_from("fork");
        let red = signed.run(&["verify"]);
        assert_fails(&red, &[(&line[1], "fork"), (&line[0], "fork")]);
        assert!(red.line().ends_with(&left_out(0)));
        assert_eq!(below(&red.ran)[3..], [FOR_GOOD, &advice("fork", &line[1])]);
        assert!(red.asked.is_empty(), "{:?}", red.asked);
        assert_eq!(signed.note(), note);
    });
}

// REQ-LEDGER-006: a note of a version that did not know the key is taken as long as nothing is left out, and not otherwise.
#[test]
fn a_note_without_the_member_counts_when_nothing_is_left_out() {
    let signed = Signed::new(&gits()[0], "sha1");
    let line = signed.line("origin", &[Some("good"), Some("good")]);
    signed.run(&REQUIRED);
    let note = signed.noted(&[&line[1]]);
    assert_eq!(signed.note(), note);
    let looked = signed.run(&REQUIRED);
    assert_eq!((looked.ran.status, looked.asked.len()), (0, 0));

    signed.from("origin", line[0].as_str());
    let looked = signed.run(&REQUIRED);
    assert_eq!(looked.asked, sorted(&[&line[1]]));
    assert!(looked.line().ends_with(&left_out(1)));
    let with = signed.noted_from(&[&line[1]], &[&line[0]]);
    assert_eq!(signed.note(), with);
    // Damage to the member costs one look.
    let id = line[0].as_str();
    for damaged in [
        with.replace(&format!("\"signedFrom\":[\"{id}\"]"), "\"signedFrom\":7"),
        with.replace(&format!("[\"{id}\"]"), &format!("[\"{id}\",\"{id}\"]")),
        note,
    ] {
        fs::write(signed.planted.state(), damaged).unwrap();
        let looked = signed.run(&REQUIRED);
        assert_eq!((looked.ran.status, looked.asked.len()), (0, 1));
        assert_eq!(signed.note(), with);
    }
}

// REQ-LEDGER-006: a value that says nothing certain of this ledger is never read as one that leaves something out, nor passed
// over. Nothing is judged, and the note stays.
#[test]
fn a_value_that_names_no_commit_of_the_ledger_leaves_the_question_open() {
    each(|signed| {
        let line = signed.line("origin", &[None, Some("good")]);
        // Another key, or it is the first commit when the clock has not moved.
        let elsewhere = signed.commit(Some("other"), None);
        let newer = signed.commit(Some("good"), Some(&line[1]));
        signed.line("other", &[Some("good")]);
        signed.from("origin", line[0].as_str());
        assert_eq!(signed.run(&REQUIRED).ran.status, 0);
        let note = signed.note();
        let tree = format!("{}^{{tree}}", line[0].as_str());
        let tree = git(&signed.planted.store, &["rev-parse", &tree]);
        let first = line[0].as_str();
        for value in [
            "",
            "main",
            "HEAD",
            &first[..12],
            &first.to_uppercase(),
            &format!("{first}0"),
            &format!(" {first}"),
            &"5".repeat(first.len()),
            // The length of an ID in the other format.
            &"5".repeat(104 - first.len()),
            tree.trim_end(),
            elsewhere.as_str(),
            newer.as_str(),
        ] {
            signed.from("origin", value);
            for arguments in [&REQUIRED[..], &["verify", "--require-signed", "--full"]] {
                let looked = signed.run(arguments);
                assert_eq!(
                    looked.line(),
                    "not checked  signedFrom of a remote names no commit of its ledger",
                    "{value:?}"
                );
                assert_eq!((looked.ran.status, looked.asked.len()), (2, 0));
                assert_eq!(
                    looked.ran.err,
                    "gitregister: register.origin.signedFrom is not the whole ID of a commit in the ledger of origin as last seen here, so no signature was checked. Run 'git config --show-origin --get-all register.origin.signedFrom' to see where it is set, and correct it there. Without the key 'gitregister verify --require-signed' names the commits that have no signature.\n"
                );
                assert!(below(&looked.ran).is_empty());
                assert_eq!(signed.note(), note);
            }
            let document = signed.run(&["verify", "--require-signed", "--json"]).ran;
            assert_eq!(document.status, 2);
            let document = document.json();
            assert!(document.get("error").is_some());
            assert_eq!(document.get("signatures").unwrap().get("leftOut"), None);
        }
        // A key without a value is no ID either.
        signed.without_from("origin");
        let config = format!("{}/.git/config", signed.planted.fixture.code);
        let text = fs::read_to_string(&config).unwrap();
        fs::write(
            &config,
            format!("{text}[register \"origin\"]\n\tsignedFrom\n"),
        )
        .unwrap();
        let looked = signed.run(&REQUIRED);
        assert_eq!((looked.ran.status, looked.asked.len()), (2, 0));
    });
}

// REQ-LEDGER-006: only the repository says it. From anywhere else a value is as if it were not there, be it good or not.
#[test]
fn only_the_repository_says_from_where_on() {
    let signed = Signed::new(&gits()[0], "sha1");
    let line = signed.line("origin", &[None, None, Some("good")]);
    let key = "register.origin.signedFrom";
    let both = [(&line[1], "origin"), (&line[0], "origin")];
    for value in [line[1].as_str(), "nonsense"] {
        signed.set(key, value);
        let looked = signed.run(&REQUIRED);
        assert_fails(&looked, &both);
        assert!(!looked.line().contains("left out"));
        // So the command is offered still.
        let advice = advice("origin", &line[1]);
        assert_eq!(below(&looked.ran)[3..], [FOR_GOOD, &advice]);
        // It takes nothing from the value that counts.
        signed.from("origin", line[1].as_str());
        assert_eq!(signed.run(&REQUIRED).ran.status, 0);
        signed.without_from("origin");
        signed.unset(key);
    }

    // The worktree is a part of the repository, and Git has it come after the rest. The last one that counts holds.
    let code = &signed.planted.fixture.code;
    git(code, &["config", "extensions.worktreeConfig", "true"]);
    signed.from("origin", "nonsense");
    git(code, &["config", "--worktree", key, line[0].as_str()]);
    let looked = signed.run(&REQUIRED);
    assert_fails(&looked, &both[..1]);
    git(code, &["config", "--worktree", key, line[1].as_str()]);
    assert_eq!(signed.run(&REQUIRED).ran.status, 0);
    git(code, &["config", "--worktree", key, "nonsense"]);
    assert_eq!(signed.run(&REQUIRED).ran.status, 2);
}

// REQ-LEDGER-006: each remote speaks for its own ledger, and a commit is left out when nobody asks for its signature.
#[test]
fn a_commit_is_left_out_when_every_remote_that_has_it_says_so() {
    each(|signed| {
        let line = signed.line("origin", &[None, Some("good"), Some("good")]);
        signed.publish("fork", &line[1]);
        signed.publish("a.b", &line[2]);
        signed.from("origin", line[0].as_str());
        let looked = signed.run(&REQUIRED);
        assert_fails(&looked, &[(&line[0], "a.b, fork")]);
        assert!(looked.line().ends_with(&left_out(0)), "{}", looked.line());
        assert_eq!(
            below(&looked.ran)[2..],
            [
                FOR_GOOD.to_string(),
                advice("a.b", &line[0]),
                advice("fork", &line[0])
            ]
        );
        signed.from("fork", line[1].as_str());
        assert_fails(&signed.run(&REQUIRED), &[(&line[0], "a.b")]);
        signed.from("a.b", line[2].as_str());
        let looked = signed.run(&REQUIRED);
        // The second one is judged for origin.
        assert_eq!(looked.ran.status, 0);
        assert!(looked.line().contains(" 2 accepted, "), "{}", looked.line());
        assert!(looked.line().ends_with(&left_out(1)), "{}", looked.line());

        // A remote of which no ledger is here has nothing that the value could be compared with.
        signed.from("nobody", "nonsense");
        assert_eq!(signed.run(&REQUIRED).ran.status, 0);
        for remote in ["origin", "fork", "a.b"] {
            let name = remote_ledger_ref(remote).unwrap();
            git(&signed.planted.store, &["update-ref", "-d", &name]);
        }
        let looked = signed.run(&REQUIRED);
        assert_eq!(looked.line(), "not checked  no ledger of a remote is here");
        assert_eq!((looked.ran.status, looked.ran.err.as_str()), (0, ""));
        assert_eq!(signed.note(), signed.noted(&[]));
    });
}

// REQ-LEDGER-006: Git is asked nothing about what is left out, signed or not, good or not.
#[test]
fn git_is_not_asked_about_what_is_left_out() {
    let signed = Signed::new(&gits()[0], "sha1");
    let (good, other) = (Some("good"), Some("other"));
    let line = signed.line("origin", &[other, good, None, good]);
    // A signature came before the one without: that is no beginning of a ledger that nobody signed.
    let red = signed.run(&REQUIRED);
    assert!(!red.ran.out.contains("git config"), "{}", red.ran.out);
    assert!(red.ran.out.contains(&among_signed("origin", &line[2])));
    signed.from("origin", line[2].as_str());
    let looked = signed.run(&REQUIRED);
    assert_eq!(looked.ran.status, 0);
    assert_eq!(looked.asked, sorted(&[&line[3]]));
    let document = signed
        .run(&["verify", "--require-signed", "--full", "--json"])
        .ran;
    let expected = r#""signatures":{"result":"pass","checked":1,"accepted":1,"unsigned":0,"refused":0,"notVerified":0,"acceptedEarlier":0,"leftOut":3,"remotesNotRead":[],"commits":[]}"#;
    assert!(document.out.contains(expected), "{}", document.out);
    let signatures = document.json().get("signatures").cloned().unwrap();
    let count = Some(Json::Number("3".to_string()));
    assert_eq!(signatures.get("leftOut").cloned(), count);
}

// REQ-LEDGER-006, REQ-LEDGER-003: nobody knows what was published below a gap, so it is a failure there too.
#[test]
fn a_gap_below_the_named_commit_is_a_failure() {
    let signed = Signed::new(&gits()[0], "sha1");
    let line = signed.line("origin", &[None, None, Some("good")]);
    signed.from("origin", line[1].as_str());
    assert_eq!(signed.run(&REQUIRED).ran.status, 0);
    let (start, rest) = line[0].as_str().split_at(2);
    fs::remove_file(format!("{}/objects/{start}/{rest}", signed.planted.store)).unwrap();
    for arguments in [&REQUIRED[..], &["verify", "--require-signed", "--full"]] {
        let looked = signed.run(arguments);
        assert_eq!(looked.ran.status, 1, "{}", looked.ran.out);
        assert_eq!(
            below(&looked.ran),
            [
                "signatures: 1 problem",
                "  the ledger of origin: not all of its history can be read, so it is not known what was published there"
            ]
        );
        assert!(looked.line().ends_with(&left_out(0)));
    }
}

// REQ-LEDGER-006, REQ-NFR-005: a check that does not look at signatures does not read the key, and one that does reads it once.
#[test]
fn the_key_is_read_only_when_signatures_are_looked_at() {
    let signed = Signed::new(&gits()[0], "sha1");
    signed.line("origin", &[Some("good")]);
    signed.from("origin", "nonsense");
    let reads = |looked: &Looked| {
        let commands = looked.commands.iter();
        commands.filter(|line| line.contains("signedfrom")).count()
    };
    let plain = signed.run(&["verify"]);
    assert_eq!(plain.line(), "not checked  signing is not required");
    assert_eq!((plain.ran.status, reads(&plain)), (0, 0));
    let configs = plain.commands.iter().filter(|line| line.contains("commit"));
    assert_eq!(configs.filter(|line| line.contains("config ")).count(), 1);
    assert_eq!(reads(&signed.run(&REQUIRED)), 1);
}

// REQ-LEDGER-006: when Git does not give the configuration, nobody knows whether something is to be left out.
#[test]
fn a_configuration_that_cannot_be_read_leaves_the_question_open() {
    let signed = Signed::new(&gits()[0], "sha1");
    signed.line("origin", &[Some("good")]);
    assert_eq!(signed.run(&REQUIRED).ran.status, 0);
    let note = signed.note();
    let counted = Counted::new(&signed.planted.fixture, &signed.git);
    let mut machine = Disturbed::on(counted.host());
    machine.refuses = Some("signedfrom");
    let ran = run_on(&REQUIRED, &mut machine);
    assert!(
        ran.out.contains("\nsignatures  not checked  which commits need a signature cannot be told, because Git did not give the configuration\n"),
        "{}",
        ran.out
    );
    assert_eq!(ran.status, 2, "{}", ran.err);
    let mut commands = machine.git.iter();
    assert!(!commands.any(|line| line.contains("verify-commit")));
    assert_eq!(signed.note(), note);
}
