//! Remotes that nothing is sent to or asked of: acceptance (h). No Git that could write is started for them.

use register_core::sync::transport::{Ask, Change, RemoteRef, Unfit};
use register_host::transport::{Fetched, TransportError};

use crate::support::git;
use crate::{Field, assert_same, each_git, script};

/// Whether the call was refused for this reason.
fn is_refused<T>(result: Result<T, TransportError>, setting: &str, unfit: Unfit) -> bool {
    matches!(result, Err(TransportError::Refused(refusal))
        if refusal.setting() == setting && refusal.unfit() == unfit)
}

// REQ-SYNC-006, REQ-STORE-004, REQ-NFR-009
#[test]
fn an_unfit_remote_is_refused_before_git_can_write() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let two = a.commit(&[("two", "2\n")], &[&one]);
        a.publish(&one, None);
        // A Git that notes the subcommands of every call.
        let real = field.real_git();
        let mark = field.at("calls");
        let body = format!("echo \"$*\" >> '{mark}'; exec '{real}' \"$@\"");
        script(&field.at("bin/git"), &body);
        let path = format!("{}:{}", field.at("bin"), field.path());

        let ext = format!("ext::git %s {}", field.remote);
        // Whether it is refused for a push alone.
        for (key, value, unfit, is_push) in [
            (
                "fetch",
                "+refs/register/*:refs/remotes/origin/register/*",
                Unfit::Mapping,
                true,
            ),
            ("fetch", "+refs/*:refs/all/*", Unfit::Mapping, true),
            ("mirror", "true", Unfit::Mirror, true),
            ("url", ext.as_str(), Unfit::Program, false),
            ("url", "fd::7", Unfit::Program, false),
            ("pushurl", ext.as_str(), Unfit::Program, false),
            ("vcs", "ext", Unfit::Program, false),
            ("url", "", Unfit::UnclearUrl, false),
        ] {
            let b = field.clone("b");
            // `ext::` is allowed for this user, as for one who works with it.
            git(&b.code, &["config", "protocol.ext.allow", "always"]);
            git(
                &b.code,
                &["config", "--add", &format!("remote.origin.{key}"), value],
            );
            // The commits are in the store, so that only the remote is in the way.
            b.commit(
                &[(
                    "one", "1
",
                )],
                &[],
            );
            b.commit(&[("two", "2\n")], &[&one]);
            let before = b.footprint();
            let _ = std::fs::remove_file(&mark);
            let mut b = field.open_with(&b.code, &[("PATH", &path)]);
            let setting = format!("remote.origin.{key}");
            let change = Change::write(RemoteRef::ledger(), two.clone(), Some(one.clone()));
            assert!(
                is_refused(b.push(&[change]), &setting, unfit),
                "{setting} {value}"
            );
            if !is_push {
                assert!(
                    is_refused(b.look(&[Ask::Heads]), &setting, unfit),
                    "{setting} {value}"
                );
                let fetched = b.fetch(&RemoteRef::ledger(), &one, None);
                assert!(is_refused(fetched, &setting, unfit), "{setting} {value}");
            }
            let calls = std::fs::read_to_string(&mark).unwrap();
            assert!(calls.contains(" config --get-regexp -z "), "{calls}");
            for call in calls.lines() {
                let is_reading = ["version", "rev-parse ", " config --get-regexp "];
                assert!(is_reading.iter().any(|word| call.contains(word)), "{call}");
            }
            if is_push {
                // To look and to fetch does no harm, and the mapping does not count for it.
                assert_eq!(b.ledger(), Some(one.clone()));
                assert_eq!(
                    b.fetch(&RemoteRef::ledger(), &one, None),
                    Ok(Fetched::Whole)
                );
            }
            assert_same(&before, &b.footprint());
            assert_eq!(field.value(crate::LEDGER), one.as_str());
            std::fs::remove_dir_all(&b.code).unwrap();
        }
    });
}

// REQ-SYNC-009, REQ-NFR-008: Git takes a name that it does not know for a path.
#[test]
fn a_name_that_is_no_remote_is_refused() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        // A repository with the name of the remote, in the directory where Git runs.
        git(
            "/",
            &[
                "clone",
                "-q",
                "--bare",
                &field.remote,
                &format!("{}/other", a.code),
            ],
        );
        let other = register_core::event::RemoteName::new("other").unwrap();
        let seen = a.transport().look(&other, &[Ask::Heads]);
        assert!(is_refused(seen, "remote.other.url", Unfit::NoUrl));
        let place = a.transport().remote(&other).map(|_| ());
        assert!(is_refused(place, "remote.other.url", Unfit::NoUrl));
    });
}
