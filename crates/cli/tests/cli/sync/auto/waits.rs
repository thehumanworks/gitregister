//! The wait for the push, and that nothing is asked and nothing is said.

use super::world::{follow_on, lines_of, machine, mark};
use super::*;

// REQ-SYNC-008, REQ-NFR-004, model: AutoSync.EveryRunEnds: the sync looks five times a second at the Git that pushes, and does
// nothing before it is gone.
#[test]
fn the_sync_begins_when_the_push_is_over() {
    for git_program in gits() {
        let two = without_key("ledger", git_program);
        let mut push = Push::begins(&two, "origin", 1);
        push.sends(&two, "origin");
        let (id, commit) = (push.id(), push.commit.clone());
        let mut machine = machine(&two);
        let remote = two.remote.clone();
        let mut looks = 0;
        machine.instead_of_pause = Some(Box::new(move || {
            looks += 1;
            assert!(!links_to(&remote, &commit));
            if looks == 7 {
                push.ends();
            }
        }));
        follow_on(&mut machine, "origin", Some(id));
        assert_eq!(machine.pauses, 7);
        drop(machine);
        assert!(links_to(&two.remote, &two.a.id("HEAD")));
        assert_eq!(
            (markers_of(&two, "origin"), log_of(&two)),
            (0, vec!["done".into()])
        );
    }
}

// REQ-SYNC-008, model: AutoSync.EveryRunEnds, AutoSync.NothingWaitsWithoutAReason: a push that takes longer than ten minutes is
// not followed by its own sync. That one looks at nothing and leaves the marker and a line in the log.
#[test]
fn a_push_without_an_end_is_waited_for_ten_minutes() {
    let two = without_key("ledger", gits()[0].clone());
    let push = Push::begins(&two, "origin", 1);
    push.sends(&two, "origin");
    let mut machine = machine(&two);
    follow_on(&mut machine, "origin", Some(push.id()));
    assert_eq!(machine.pauses, 3000);
    let of_remote = |line: &&String| line.contains("ls-remote") || line.contains("push");
    assert_eq!(machine.git.iter().find(of_remote), None);
    assert_eq!((two.refs(), markers_of(&two, "origin")), (vec![], 1));
    assert_eq!(log_of(&two), ["not-tried"]);
}

// REQ-SYNC-008: without a process to look at it waits five seconds, once. Its marker stays, because the push can have taken
// longer.
#[test]
fn a_push_that_nobody_can_look_at_is_waited_for_a_fixed_time() {
    let two = without_key("ledger", gits()[0].clone());
    let push = Push::is_made(&two, "origin", 1);
    let events = format!("{}/events", two.a.register());
    fs::remove_dir_all(events).unwrap();
    mark(&two, "origin", 1, None, world::NOW - 5);
    let mut machine = machine(&two);
    follow_on(&mut machine, "origin", None);
    assert_eq!(machine.pauses, 1);
    assert!(links_to(&two.remote, &push.commit));
    assert_eq!(
        (markers_of(&two, "origin"), log_of(&two)),
        (1, vec!["done".into()])
    );
}

// REQ-SYNC-008: one that nobody switched on publishes nothing, and neither does one for a remote that Git does not have or that
// was switched off while the push ran. They leave no line, because no remote was gone to.
#[test]
fn a_sync_that_is_not_wanted_does_nothing() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let push = Push::is_made(&two, "origin", 1);
    for value in [None, Some("false"), Some("no")] {
        if let Some(value) = value {
            sets_auto(&two, "origin", value);
        }
        for remote in ["origin", "other", "a/b", ""] {
            follow(&two, remote, &push);
        }
        assert_eq!((two.refs(), two.a.log()), (vec![], String::new()));
        assert_eq!(markers_of(&two, "origin"), 1);
    }
    let register = two.a.register();
    sets_auto(&two, "origin", "true");
    fs::rename(&register, two.a.dir.at("away")).unwrap();
    follow(&two, "origin", &push);
    assert!(!fs::exists(&register).unwrap());
}

// REQ-SYNC-008, DECISIONS D83, model: Sharing.EveryPushIsFollowedEverywhere: a push to the remote with the commits is followed at
// each remote that takes its commits from there, one after another. A failure at one ends the work at that one only.
#[test]
fn every_push_is_followed_by_a_sync() {
    for is_broken in [false, true] {
        let two = Two::new(gits()[0].clone());
        let first = two.a.dir.at("first.git");
        let second = two.a.dir.at("second.git");
        for (name, place) in [("first", &first), ("second", &second)] {
            git("/", &["init", "-q", "--bare", place]);
            git(&two.a.code, &["remote", "add", name, place]);
            let commits = format!("register.{name}.commits");
            git(&two.a.code, &["config", &commits, "origin"]);
            two.a.ok(&["share", name, "ledger"]);
            sets_auto(&two, name, "true");
        }
        let push = Push::is_made(&two, "origin", 1);
        for (number, name) in [(2, "first"), (3, "second")] {
            mark(&two, name, number, Some(push.id()), world::NOW);
        }
        if is_broken {
            fs::rename(&first, two.a.dir.at("away")).unwrap();
        }
        follow(&two, "origin", &push);
        assert!(links_to(&second, &push.commit));
        assert_eq!(!is_broken && links_to(&first, &push.commit), !is_broken);
        let words = if is_broken { "unreachable" } else { "done" };
        assert_eq!(log_of(&two), [words, "done"]);
        assert_eq!(
            ["first", "second"].map(|name| markers_of(&two, name)),
            [usize::from(is_broken), 0]
        );
        // Nothing is shared with the pushed one itself, and it follows nothing.
        assert_eq!(two.refs(), []);
    }
}

// REQ-SYNC-008, REQ-NFR-006: each sync leaves one line, also a good one, with the numbers of what it sent and no name.
#[test]
fn the_line_of_a_sync_says_how_much_it_sent() {
    for (level, sent) in [
        ("ledger", "done records=2"),
        ("all", "done records=2 transcripts=1"),
    ] {
        let two = without_key(level, gits()[0].clone());
        let push = Push::is_made(&two, "origin", 1);
        follow(&two, "origin", &push);
        follow(&two, "origin", &push);
        assert_eq!(lines_of(&two), [sent, "nothing-to-send"]);
    }
}

// REQ-SYNC-008: nothing that the sync starts can ask a question. ssh is told so on its command line, unless the user has a
// command of his own for it, and a program that asks for a password is never started.
#[test]
fn nothing_asks() {
    for own in [None, Some("core.sshCommand"), Some("GIT_SSH_COMMAND")] {
        let two = without_key("ledger", gits()[0].clone());
        let push = Push::is_made(&two, "origin", 1);
        let (ssh, asks) = (two.a.dir.at("bin/ssh"), two.a.dir.at("bin/asks"));
        let seen = two.a.dir.at("seen");
        let write = format!(
            "echo \"$* prompt=$GIT_TERMINAL_PROMPT gcm=$GCM_INTERACTIVE\" >> '{seen}'\n\"$SSH_ASKPASS\" password\n\"$GIT_ASKPASS\" password\nexit 255"
        );
        two.a.script(&ssh, &write);
        two.a.script(&asks, &format!("echo asked >> '{seen}'"));
        git(
            &two.a.code,
            &["remote", "set-url", "origin", "ssh://host.invalid/x"],
        );
        // The consent is for the URL that was there.
        two.a.ok(&["share", "origin", "ledger"]);
        git(&two.a.code, &["config", "core.askPass", &asks]);
        if own == Some("core.sshCommand") {
            git(
                &two.a.code,
                &["config", "core.sshCommand", &format!("{ssh} --mine")],
            );
        }
        let mut env = crate::support::plain_env(std::path::Path::new(&two.a.dir.at("home")));
        env.retain(|(name, _)| name != "PATH");
        let path = format!("{}:{}", two.a.dir.at("bin"), std::env::var("PATH").unwrap());
        env.push(("PATH".into(), path.into()));
        env.push(("SSH_ASKPASS".into(), (&asks).into()));
        env.push(("GIT_ASKPASS".into(), (&asks).into()));
        if own == Some("GIT_SSH_COMMAND") {
            env.push(("GIT_SSH_COMMAND".into(), format!("{ssh} --mine").into()));
        }
        let host = register_host::RealHost::new(
            two.a.code.as_str().into(),
            env,
            "/bin/sh".into(),
            register_host::Mode::Background,
        );
        let mut machine = Disturbed::on(host);
        machine.follows = true;
        follow_on(&mut machine, "origin", Some(push.id()));
        let seen = fs::read_to_string(&seen).unwrap();
        let first = seen.lines().next().unwrap();
        assert!(first.ends_with("prompt=0 gcm=never"), "{seen}");
        assert_eq!(first.contains("BatchMode=yes"), own.is_none(), "{seen}");
        assert_eq!(first.contains("--mine"), own.is_some(), "{seen}");
        assert!(!seen.contains("asked"), "{seen}");
        assert_eq!(log_of(&two), ["unreachable"]);
        assert_eq!((two.a.error(), markers_of(&two, "origin")), (None, 1));
    }
}
