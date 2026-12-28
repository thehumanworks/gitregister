//! `purge --give-up`.

use register_kernel::names::LEDGER_REF;

use super::*;

// REQ-PRIV-002: a remote that will never answer is given up by name. Nobody contacts it, what is said does not promise
// anything about it, and the other remotes are tried as always.
#[test]
fn a_remote_can_be_given_up_by_name() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let second = two.a.dir.at("second.git");
        git("/", &["init", "-q", "--bare", &second]);
        git(&two.a.code, &["remote", "add", "alpha", &second]);
        git(&two.a.code, &["push", "-q", "alpha", "main"]);
        two.a.ok(&["share", "alpha", "ledger"]);
        two.a.ok(&["sync", "alpha"]);
        let away = format!("{second}.away");
        fs::rename(&second, &away).unwrap();
        fs::rename(&two.remote, format!("{}.away", two.remote)).unwrap();

        // Nothing waits yet, so there is nothing to give up, and nothing is purged by such a command.
        two.a.wait_for_lock();
        let before = two.a.everything();
        let said = two.a.refused(&["purge", SESSION, "--give-up", "alpha"]);
        assert!(
            said.contains("no deletion of it waits for that remote"),
            "{said}"
        );
        assert_eq!(two.a.everything(), before);
        two.purge(&two.a, 2);
        for remote in ["beta", "https://user:word@host/x", ""] {
            let said = two.a.refused(&["purge", SESSION, "--give-up", remote]);
            assert!(!said.contains("word"), "{said}");
        }
        two.a.refused(&["purge", "codex:7", "--give-up", "alpha"]);
        let all = [
            waiting("alpha", "unreachable"),
            waiting("origin", "unreachable"),
        ]
        .concat();
        assert_eq!(two.a.waits(SESSION), all);

        let give_up = ["purge", SESSION, "--give-up", "alpha"];
        let out = two.a.ok(&[&give_up[..], &["--dry-run"]].concat());
        assert!(
            out.contains("alpha: would be given up, and nothing deleted there\n"),
            "{out}"
        );
        assert!(out.contains("origin: would be visited"), "{out}");
        assert_eq!(two.a.waits(SESSION), all);

        fs::rename(format!("{}.away", two.remote), &two.remote).unwrap();
        let mut machine = two.machine(&two.a);
        let ran = run_on(&[&give_up[..], &["--json"]].concat(), &mut machine);
        assert_eq!(ran.status, 0, "{}", ran.err);
        assert!(
            !machine
                .git
                .iter()
                .any(|line| line.contains("alpha.") || line.contains(&second))
        );
        let done = of(&ran, SESSION);
        let ends = [ended("origin", "done"), ended("alpha", "given up")].concat();
        assert_eq!(results(&done), ends);
        assert_eq!((two.a.waits(SESSION), two.has_marker()), (vec![], false));
        assert_eq!(two.a.names("state/purging"), [""; 0]);
        // It has what it had, and no sync goes there for this any more.
        let left = git(&away, &["ls-tree", "-r", "--name-only", LEDGER_REF]);
        assert!(!left.contains("tombstones/"));
        two.sync(&two.a, &[], 0);
        two.a.refused(&give_up);
    }
}

// REQ-PRIV-002: what is said of a remote that is given up.
#[test]
fn the_words_for_a_remote_that_is_given_up() {
    let two = Two::with_session("all", gits()[0].clone());
    fs::rename(&two.remote, format!("{}.away", two.remote)).unwrap();
    two.purge(&two.a, 2);
    let ran = two.run(&two.a, &["purge", SESSION, "--give-up", "origin"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let words = "origin: given up. What it holds of the session is not deleted by this command.";
    assert_eq!(ran.out.lines().nth(1), Some(words), "{}", ran.out);
}
