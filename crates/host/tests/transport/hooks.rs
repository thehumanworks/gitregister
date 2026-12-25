//! No hook of the user runs for a transport command, neither a file nor one of the configuration: acceptance (f).

use register_core::sync::transport::{Change, Refusal, RemoteRef, Unfit};
use register_host::transport::TransportError;

use crate::support::git;
use crate::{Clone, Field, each_git, script, session};

const EVENTS: [&str; 2] = ["pre-push", "reference-transaction"];

/// Looks, creates, fetches and deletes.
fn use_everything(field: &Field, code: &str) {
    let mut here: Clone = field.open(code);
    let one = here.commit(&[("one", code)], &[]);
    let old = here.ledger();
    if old.is_none() {
        here.publish(&one, None);
    }
    let _ = std::fs::remove_dir_all(here.layout.register());
    here = field.open(code);
    here.fetch_ledger(None);
    let two = here.commit(&[("two", code)], &[]);
    let made = Change::write(session('7'), two.clone(), None);
    let gone = Change::delete(session('7'), two).unwrap();
    for change in [made, gone] {
        assert_eq!(here.push_one(change), register_host::transport::End::Taken);
    }
}

// REQ-SYNC-006, REQ-CAPTURE-008
#[test]
fn hook_files_do_not_run() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let a = field.clone("a");
        let mark = field.at("mark");
        for event in EVENTS {
            let body = format!("echo {event} >> '{mark}'; exit 1");
            script(&format!("{}/.git/hooks/{event}", a.code), &body);
            script(&field.at(&format!("hooks/{event}")), &body);
        }
        use_everything(&field, &a.code);
        // The same for a directory of hooks. It is set for this clone alone, because the remote has the user's home as well.
        git(&a.code, &["config", "core.hooksPath", &field.at("hooks")]);
        use_everything(&field, &a.code);
        assert!(!std::fs::exists(&mark).unwrap());
        // They do run for a push of the user.
        let mut git = std::process::Command::new("git");
        git.envs([crate::support::ceiling()]);
        git.env("PATH", field.path())
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        let pushed = git
            .current_dir(&a.code)
            .args(["push", "-q", "origin", "HEAD:refs/heads/new"]);
        assert!(!pushed.output().unwrap().status.success());
        assert_eq!(std::fs::read_to_string(&mark).unwrap(), "pre-push\n");
    });
}

// REQ-SYNC-006, REQ-CAPTURE-008: an empty hooks path does not stop these. Git 2.34 has none, and takes the settings that
// turn them off without a word.
#[test]
fn hooks_of_the_configuration_do_not_run() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let a = field.clone("a");
        let mark = field.at("mark");
        let commands = [
            ("mine", "sh -c"),
            ("With.dots and space", "sh -c"),
            ("-x", "sh -c"),
        ];
        for (name, shell) in commands {
            let command = format!("{shell} \"echo ran >> '{mark}'\"");
            for event in EVENTS {
                git(
                    &a.code,
                    &["config", "--add", &format!("hook.{name}.event"), event],
                );
            }
            git(
                &a.code,
                &["config", &format!("hook.{name}.command"), &command],
            );
        }
        // The same name for every repository, turned on there.
        field.configure("hook.mine.enabled", "true");
        use_everything(&field, &a.code);
        assert!(!std::fs::exists(&mark).unwrap());
        if program.is_empty() {
            git(&a.code, &["push", "-q", "origin", "HEAD:refs/heads/new"]);
            assert!(std::fs::exists(&mark).unwrap(), "they run for the user");
        }
    });
}

// REQ-SYNC-006, REQ-CAPTURE-008: Git has no way to turn off a hook with such a name for one command, so nothing starts.
#[test]
fn a_hook_that_cannot_be_turned_off_stops_the_call() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        git(&a.code, &["config", "hook.a=b.command", "true"]);
        let is_right = |error| {
            let TransportError::Refused(refusal) = error else {
                panic!("{error:?}");
            };
            let refusal: Refusal = refusal;
            assert_eq!(
                (refusal.setting(), refusal.unfit()),
                ("hook.a=b", Unfit::HookName)
            );
        };
        let name = RemoteRef::ledger();
        is_right(
            a.look(&[register_core::sync::transport::Ask::Heads])
                .unwrap_err(),
        );
        is_right(a.fetch(&name, &one, None).unwrap_err());
        is_right(a.push(&[Change::write(name, one, None)]).unwrap_err());
    });
}
