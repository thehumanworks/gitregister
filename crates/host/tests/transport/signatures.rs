//! What the user's Git says of the signatures of published ledgers.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::process::Command;

use register_core::check::{History, Signature};
use register_core::ids::CommitId;
use register_core::sync::sign::Key;
use register_core::verify::NotInLedger;

use crate::signing::named;
use crate::support::{git, plain_env};
use crate::{Clone, Field, each_git, script};

use Signature::{Accepted, CannotVerify, LeftOut, NotAccepted, NotSigned};

fn heads(of: &[(&str, &CommitId)]) -> BTreeMap<String, Option<CommitId>> {
    let heads = of.iter();
    heads
        .map(|(remote, commit)| (remote.to_string(), Some((*commit).clone())))
        .collect()
}

/// The commits of a ledger with what Git says of them, or none when it was not read whole.
type Judged = Option<Vec<(CommitId, Signature)>>;

/// The histories of the ledgers at these commits, without those that could not be read, and what was accepted earlier.
fn look(
    clone: &mut Clone,
    at: &[(&str, &CommitId)],
    accepted: &[&CommitId],
) -> (Vec<Judged>, BTreeSet<CommitId>) {
    let accepted = accepted.iter().map(|id| (*id).clone()).collect();
    let found = clone
        .store()
        .signatures(&heads(at), &BTreeMap::new(), &accepted);
    let found = found.unwrap().unwrap();
    let names: Vec<&str> = found
        .ledgers
        .iter()
        .map(|one| one.remote.as_str())
        .collect();
    let asked: Vec<&str> = at.iter().map(|(remote, _)| *remote).collect();
    assert_eq!(names, asked);
    let histories = found.ledgers.into_iter().map(|one| match one.history {
        History::Whole(commits) => Some(commits),
        History::NotRead => None,
    });
    (histories.collect(), found.accepted_earlier)
}

/// A clone whose Git writes down the commits whose signatures it is asked for.
struct Counted {
    clone: Clone,
    log: String,
}

impl Counted {
    fn new(field: &Field) -> Counted {
        let code = field.clone("a").code;
        let (log, real) = (field.at("log"), field.real_git());
        let body = format!(
            "case \"$*\" in *verify-commit*) for id; do :; done; echo \"$id\" >> '{log}';; esac; exec '{real}' \"$@\""
        );
        script(&field.at("bin/git"), &body);
        let path = format!("{}:{}", field.at("bin"), field.path());
        let clone = field.open_with(&code, &[("PATH", &path)]);
        Counted { clone, log }
    }

    /// The commits since the last question here.
    fn asked(&self) -> Vec<String> {
        let log = fs::read_to_string(&self.log).unwrap_or_default();
        let _ = fs::remove_file(&self.log);
        log.lines().map(str::to_string).collect()
    }
}

// REQ-LEDGER-003, REQ-NFR-005: every commit of every history, each asked about once, and an unsigned one not at all.
#[test]
fn every_commit_of_each_history_is_judged_once() {
    each_git(|program| {
        for format in ["sha1", "sha256"] {
            let field = Field::new(program, format);
            field.sign_with_ssh();
            let good = named(&field.accepted_key("good"));
            let other = named(&field.key("other"));
            let mut a = Counted::new(&field);
            let one = a.clone.commit(&[("one", "1\n")], &[]);
            let sign = |a: &mut Counted, parent: Option<&CommitId>, key: &Key| {
                a.clone.signed(&one, parent, key.clone())
            };
            let first = sign(&mut a, None, &good);
            let second = sign(&mut a, Some(&first), &other);
            // A commit of another kind of client, and one of `git merge`, are judged like the others.
            let third = a.clone.commit(&[("one", "1\n")], &[&second]);
            let side = sign(&mut a, Some(&first), &good);
            let merge = a.clone.commit(&[("one", "1\n")], &[&side, &third]);
            let of_origin = [
                (third.clone(), NotSigned),
                (second.clone(), NotAccepted),
                (first.clone(), Accepted),
            ];
            let (found, earlier) = look(&mut a.clone, &[("fork", &merge), ("origin", &third)], &[]);
            let fork: BTreeMap<CommitId, Signature> =
                found[0].clone().unwrap().into_iter().collect();
            let mut expected: BTreeMap<CommitId, Signature> = of_origin.iter().cloned().collect();
            expected.extend([(side.clone(), Accepted), (merge.clone(), NotSigned)]);
            assert_eq!(fork, expected);
            assert_eq!(found[1].as_deref(), Some(&of_origin[..]));
            assert!(earlier.is_empty());
            let mut asked = a.asked();
            asked.sort();
            let mut signed = [&first, &second, &side].map(|id| id.as_str().to_string());
            signed.sort();
            assert_eq!(asked, signed);

            // What an earlier check accepted is not asked about again. What the store does not have counts for nothing.
            let absent = CommitId::new(&"5".repeat(first.as_str().len())).unwrap();
            let (found, earlier) = look(&mut a.clone, &[("origin", &third)], &[&first, &absent]);
            assert_eq!(found[0].as_deref(), Some(&of_origin[..]));
            assert_eq!(earlier, BTreeSet::from([first.clone()]));
            assert_eq!(a.asked(), [second.as_str()]);
            let (_, earlier) = look(&mut a.clone, &[("origin", &first)], &[&absent]);
            assert_eq!((earlier.len(), a.asked().len()), (0, 1));
        }
    });
}

// REQ-LEDGER-003: a program that cannot run says nothing about a signature. That is told from a refusal.
#[test]
fn a_program_that_does_not_run_refuses_nothing() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        field.sign_with_ssh();
        let key = named(&field.accepted_key("good"));
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let signed = a.signed(&one, None, key);
        let nowhere = field.at("nowhere");
        let empty = field.at("empty");
        fs::write(&empty, "").unwrap();
        for (setting, value, expected) in [
            ("gpg.ssh.program", nowhere.as_str(), CannotVerify),
            ("gpg.format", "nonsense", CannotVerify),
            ("gpg.ssh.program", "false", NotAccepted),
            ("gpg.ssh.allowedSignersFile", &empty, NotAccepted),
            ("gpg.ssh.allowedSignersFile", &nowhere, NotAccepted),
        ] {
            git(&a.code, &["config", setting, value]);
            let (found, _) = look(&mut a, &[("origin", &signed)], &[]);
            let expected = vec![(signed.clone(), expected)];
            assert_eq!(found[0].as_ref(), Some(&expected), "{setting}={value}");
            git(&a.code, &["config", "--unset", setting]);
        }
        // One that OpenPGP signed, on a machine without that program.
        let text = git(a.layout.store(), &["cat-file", "commit", one.as_str()]);
        let signature =
            "gpgsig -----BEGIN PGP SIGNATURE-----\n \n iQ\n -----END PGP SIGNATURE-----\n\n";
        let text = text.replacen("\n\n", &format!("\n{signature}"), 1);
        let made = ["hash-object", "-t", "commit", "-w", "--stdin"];
        let of_gpg = CommitId::new(&crate::feed(&a.layout.store(), &made, &text)).unwrap();
        // What somebody wrote where the signature belongs is refused, and no program could change that.
        for rubbish in ["rubbish", "-----BEGIN NOTHING-----"] {
            let text = text.replace("-----BEGIN PGP SIGNATURE-----", rubbish);
            let id = crate::feed(&a.layout.store(), &made, &text);
            let id = CommitId::new(&id).unwrap();
            let (found, _) = look(&mut a, &[("origin", &id)], &[]);
            assert_eq!(found[0], Some(vec![(id.clone(), NotAccepted)]), "{rubbish}");
        }
        for (program, expected) in [(nowhere.as_str(), CannotVerify), ("false", NotAccepted)] {
            git(&a.code, &["config", "gpg.program", program]);
            let (found, _) = look(&mut a, &[("origin", &of_gpg)], &[]);
            assert_eq!(found[0], Some(vec![(of_gpg.clone(), expected)]));
        }
    });
}

// REQ-LEDGER-003, REQ-NFR-009: a shallow boundary or a missing parent makes a history incomplete. A graft cannot hide one.
#[test]
fn a_history_that_is_not_whole_is_not_read() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        field.sign_with_ssh();
        let key = named(&field.accepted_key("good"));
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let two = a.signed(&one, Some(&one), key.clone());
        let three = a.signed(&one, Some(&two), key);
        let store = a.layout.store();
        let whole = [
            (three.clone(), Accepted),
            (two.clone(), Accepted),
            (one.clone(), NotSigned),
        ];
        assert_eq!(
            look(&mut a, &[("o", &three)], &[]).0,
            [Some(whole.to_vec())]
        );

        // Git alone stops at either boundary, even with replacements disabled. The host ignores local grafts
        // (ARCHITECTURE section 7.1), so it must still find and judge the unsigned parent.
        let (head, cut) = (three.as_str(), two.as_str());
        fs::create_dir_all(format!("{store}/info")).unwrap();
        for (file, expected) in [("shallow", None), ("info/grafts", Some(whole.to_vec()))] {
            let file = format!("{store}/{file}");
            fs::write(&file, format!("{cut}\n")).unwrap();
            let plain = Command::new(field.real_git())
                .current_dir(&store)
                .env_clear()
                .envs(plain_env(field.dir.at("home").as_ref()))
                .env("GIT_NO_REPLACE_OBJECTS", "1")
                .args(["rev-list", "--parents", head])
                .output()
                .unwrap();
            assert!(plain.status.success(), "{file}");
            assert_eq!(
                plain.stdout,
                format!("{head} {cut}\n{cut}\n").as_bytes(),
                "{file}"
            );
            assert_eq!(
                look(&mut a, &[("o", &three)], &[]).0,
                std::slice::from_ref(&expected),
                "{file}"
            );
            // Another remote is judged all the same.
            let (found, _) = look(&mut a, &[("a", &one), ("o", &three)], &[]);
            assert_eq!(
                found,
                [Some(vec![(one.clone(), NotSigned)]), expected],
                "{file}"
            );
            fs::remove_file(&file).unwrap();
        }

        let (start, rest) = one.as_str().split_at(2);
        fs::remove_file(format!("{store}/objects/{start}/{rest}")).unwrap();
        // A new process: the one that reads objects may know it still.
        let mut a = field.open(&a.code);
        assert_eq!(look(&mut a, &[("o", &three)], &[]).0, [None]);
        // Neither does it count as accepted earlier.
        let (found, earlier) = look(&mut a, &[("o", &three)], &[&three]);
        assert_eq!((found, earlier.len()), (vec![None], 0));
    });
}

// REQ-LEDGER-003: a ledger whose ref is damaged is there, and is not one that was read.
#[test]
fn a_ledger_with_a_damaged_ref_is_not_read() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let store = a.layout.store();
        let name = |remote: &str| format!("refs/register/remotes/{remote}/ledger");
        git(&store, &["update-ref", &name("good"), one.as_str()]);
        // The ref of a session, and one that is of no remote.
        let id = "7".repeat(64);
        let session = format!("refs/register/remotes/good/sessions/77/{id}");
        git(&store, &["update-ref", &session, one.as_str()]);
        git(
            &store,
            &["update-ref", "refs/register/remotes/x", one.as_str()],
        );
        for remote in ["bad", "empty"] {
            fs::create_dir_all(format!("{store}/refs/register/remotes/{remote}")).unwrap();
            let content = if remote == "bad" { "nonsense\n" } else { "" };
            fs::write(format!("{store}/{}", name(remote)), content).unwrap();
        }
        let ledgers = a.store().published_ledgers().unwrap();
        let expected = [("bad", None), ("empty", None), ("good", Some(one.clone()))];
        let expected = expected.map(|(remote, id)| (remote.to_string(), id));
        assert_eq!(ledgers, BTreeMap::from(expected));
        let found = a
            .store()
            .signatures(&ledgers, &BTreeMap::new(), &BTreeSet::new());
        let found = found.unwrap().unwrap();
        let is_read = found
            .ledgers
            .iter()
            .map(|one| one.history != History::NotRead);
        assert_eq!(is_read.collect::<Vec<_>>(), [false, false, true]);
    });
}

// REQ-STORE-004, REQ-NFR-005: without a remote nothing is asked.
#[test]
fn without_a_ledger_there_is_nothing_to_judge() {
    let field = Field::new("", "sha1");
    let mut a = Counted::new(&field);
    let (found, earlier) = look(&mut a.clone, &[], &[]);
    assert_eq!((found.len(), earlier.len(), a.asked().len()), (0, 0, 0));
}

// REQ-LEDGER-006: Git is not asked about what a remote leaves out, unless another one that has the same commits does not. An
// earlier check says nothing of such a commit: it may have been left out for both of them then.
#[test]
fn what_is_left_out_is_not_asked_about() {
    each_git(|program| {
        for format in ["sha1", "sha256"] {
            let field = Field::new(program, format);
            field.sign_with_ssh();
            let good = named(&field.accepted_key("good"));
            let other = named(&field.key("other"));
            let mut a = Counted::new(&field);
            let first = a.clone.commit(&[("one", "1\n")], &[]);
            let second = a.clone.signed(&first, Some(&first), other);
            let third = a.clone.signed(&first, Some(&second), good.clone());
            let tree = a.clone.commit(&[("two", "2\n")], &[]);
            let side = a.clone.signed(&tree, Some(&second), good);
            let all = heads(&[("fork", &side), ("origin", &third)]);
            let from = |remotes: &[&str], commit: &CommitId| {
                let named = remotes.iter();
                BTreeMap::from_iter(named.map(|remote| (remote.to_string(), commit.clone())))
            };
            let accepted = BTreeSet::from([side.clone(), third.clone()]);
            let left = [(second.clone(), LeftOut), (first.clone(), LeftOut)];
            let judged = [(second.clone(), NotAccepted), (first.clone(), NotSigned)];
            let history = |head: &CommitId, rest: &[(CommitId, Signature)]| {
                History::Whole([&[(head.clone(), Accepted)], rest].concat())
            };

            let both = from(&["fork", "origin"], &second);
            let mut look = |from: &BTreeMap<String, CommitId>, accepted: &BTreeSet<CommitId>| {
                let found = a.clone.store().signatures(&all, from, accepted).unwrap();
                (found, a.asked())
            };
            let (found, asked) = look(&both, &BTreeSet::new());
            let found = found.unwrap();
            assert_eq!(found.ledgers[0].history, history(&side, &left));
            assert_eq!(found.ledgers[1].history, history(&third, &left));
            assert_eq!(asked, [side.as_str(), third.as_str()]);
            let (found, asked) = look(&both, &accepted);
            assert_eq!(found.unwrap().accepted_earlier, accepted);
            assert!(asked.is_empty());

            let (found, asked) = look(&from(&["origin"], &second), &accepted);
            let found = found.unwrap();
            assert_eq!(found.ledgers[0].history, history(&side, &judged));
            assert_eq!(found.ledgers[1].history, history(&third, &left));
            assert_eq!(asked, [second.as_str()]);

            // Not one of that ledger, and one that is nowhere.
            let absent = CommitId::new(&"5".repeat(first.as_str().len())).unwrap();
            for commit in [&side, &absent] {
                let (found, asked) = look(&from(&["origin"], commit), &BTreeSet::new());
                assert_eq!(found, Err(NotInLedger("origin".to_string())));
                assert!(asked.is_empty());
            }
        }
    });
}
