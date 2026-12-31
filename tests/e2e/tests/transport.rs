//! ARCHITECTURE §9.1, "Transport" and the footprint of sharing: what `share`, `fetch` and `sync` do with the remotes that
//! people have. Written from the specification before the commands existed (packet M4-6a).
//!
//! The first tests run plain Git alone and show that the scenes of `e2e::scene` are what they say they are. Their
//! requirement tags stand inside the test, where `req-trace.sh` does not count them: they test no command.
//!
//! Every test runs a second time with the Git named by `GITREGISTER_TEST_OLD_GIT`.

use e2e::scene::{
    Gate, Held, LOGIN, Scene, Session, a_level_says_what_goes, a_second_clone_reads, about,
    assert_held, assert_no_records, assert_said, credential_helper, document, let_in, lines, links,
    login_transport, pairs, quiet, refuse, refused, settings, share, shared_refs, ssh_program,
    ssh_stand_in, ssh_url, state, sync, sync_well, why,
};
use e2e::transport::{
    Call, LEDGER, logging_hooks, push_leased, refusal, register_commit, script, take_log, url,
    with_each_git,
};
use e2e::{Format, Json, Repo, Store, text};

const SESSION: &str = "refs/register/sessions/ab/abcdef";

/// Makes the store of a clone by hand, with the empty hooks directory that [`Call`] names.
fn store_by_hand(scene: &Scene, repo: &Repo) {
    let register = repo.register_dir();
    std::fs::create_dir_all(register.join("no-hooks")).unwrap();
    let store = register.join("store.git");
    let format = format!("--object-format={}", scene.format.name());
    repo.git(&["init", "-q", "--bare", &format, text(&store)]);
}

/// A push of a branch and of a register ref by one clone, and a fetch of both by the other, all with plain Git.
#[track_caller]
fn both_clones_reach_the_remote(scene: &Scene) {
    let (a, b) = (&scene.a, &scene.b);
    for repo in [a, b] {
        if !repo.store().exists() {
            store_by_hand(scene, repo);
        }
    }
    let before = scene.remote.head();
    let commit = scene.push_commit(a, &format!("after-{before}"));
    assert_eq!(scene.remote.head(), commit, "the push");
    b.git(&["pull", "-q", "origin", "main"]);
    assert_eq!(b.head(), commit, "the pull");

    let old = scene.shared().ledger_head().unwrap_or_default();
    let parents: Vec<&str> = Some(old.as_str())
        .filter(|old| !old.is_empty())
        .into_iter()
        .collect();
    let record = register_commit(a, &before, &parents);
    push_leased(a, &record, LEDGER, &old).ok();
    assert_eq!(scene.shared().ledger_head(), Some(record.clone()));
    Call::fetch(b).run(&["origin", LEDGER]).ok();
    let files = b.store().files(&record);
    assert_eq!(files["note"], before.as_bytes());
    assert!(!b.refs().contains("register"));
}

// ----------------------------------------------------------------------------------------- the scenes, with plain Git

#[test]
fn scene_two_clones_reach_the_remote_by_every_url() {
    // REQ-SYNC-009
    with_each_git(|git| {
        for format in [Format::Sha1, Format::Sha256] {
            let scene = Scene::with(git, format, "a remote é.git");
            both_clones_reach_the_remote(&scene);
            scene.set_url(text(&scene.remote.dir));
            both_clones_reach_the_remote(&scene);
        }
    });
}

#[test]
fn scene_the_stand_in_for_ssh_serves_with_a_clean_environment() {
    // REQ-SYNC-009
    with_each_git(|git| {
        let scene = Scene::new(git);
        let log = ssh_stand_in(&scene.sandbox);
        scene.set_url(&ssh_url(&scene.remote));
        // What the other end sees of the caller, and which Git it runs.
        let seen = scene.sandbox.path("seen.log");
        script(
            &scene.remote.dir.join("hooks/post-receive"),
            &format!("env > '{0}'\ngit --version >> '{0}'\n", text(&seen)),
        );
        both_clones_reach_the_remote(&scene);
        assert!(
            lines(&log) >= 4,
            "{:?}",
            std::fs::read_to_string(&log).unwrap()
        );
        let seen = std::fs::read_to_string(&seen).unwrap();
        let store = text(&scene.a.register_dir()).to_string();
        assert!(
            !seen.contains(&store),
            "the caller's store is known:\n{seen}"
        );
        assert!(!seen.contains("GIT_AUTHOR_NAME"), "{seen}");
        assert!(
            seen.contains(&scene.a.git(&["--version"])),
            "another Git:\n{seen}"
        );
    });
}

#[test]
fn scene_the_transport_with_a_login_asks_the_credential_helper() {
    // REQ-SYNC-009
    with_each_git(|git| {
        let scene = Scene::new(git);
        login_transport(&scene.sandbox);
        scene.set_url(&format!("login::{}", text(&scene.remote.dir)));
        let run = Call::look(&scene.a).run(&["origin"]);
        assert_ne!(run.status, Some(0), "it serves without a login");
        for repo in [&scene.a, &scene.b] {
            let log = credential_helper(&scene.sandbox, repo);
            Call::look(repo)
                .run(&["origin"])
                .ok()
                .says("refs/heads/main");
            assert_eq!(take_log(&log), "asked\n");
        }
        both_clones_reach_the_remote(&scene);
    });
}

#[test]
fn scene_a_remote_refuses_or_delays_the_register_and_nothing_else() {
    // REQ-SYNC-005
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b) = (&scene.a, &scene.b);
        for repo in [a, b] {
            store_by_hand(&scene, repo);
        }
        let log = refuse(&scene.remote, "refs/register/", "no registers here");
        let one = register_commit(a, "one", &[]);
        let run = push_leased(a, &one, LEDGER, "");
        assert_eq!(
            refusal(&run),
            "[remote rejected] (pre-receive hook declined)"
        );
        run.says("no registers here");
        assert_eq!(lines(&log), 1);
        scene.push_commit(a, "branches-pass");
        assert_eq!(lines(&log), 1);
        assert!(shared_refs(&scene.shared()).is_empty());

        let only_sessions = refuse(&scene.remote, "refs/register/sessions/", "no transcripts");
        push_leased(a, &one, SESSION, "").status(1);
        push_leased(a, &one, LEDGER, "").ok();
        assert_eq!(lines(&only_sessions), 2);
        let_in(&scene.remote);

        // The first push waits inside the remote, the second overtakes it, and the first is then refused.
        let gate = Gate::new(&scene.sandbox, &scene.remote);
        let two = register_commit(a, "two", &[&one]);
        let lease = format!("--force-with-lease={LEDGER}:{one}");
        let first = Call::push(a).start(&[&lease, "origin", &format!("{two}:{LEDGER}")]);
        gate.wait();
        Call::fetch(b).run(&["origin", LEDGER]).ok();
        let other = register_commit(b, "other", &[&one]);
        push_leased(b, &other, LEDGER, &one).ok();
        gate.open();
        refusal(&first.wait());
        assert_eq!(scene.shared().ledger_head(), Some(other));
    });
}

#[test]
fn scene_incomplete_clones_are_incomplete() {
    // REQ-NFR-009
    with_each_git(|git| {
        let scene = Scene::new(git);
        let shallow =
            scene
                .sandbox
                .clone_of(&scene.remote, "s", &["--depth=1", "--no-single-branch"]);
        assert_eq!(shallow.git(&["rev-list", "--count", "HEAD"]), "1");
        let part = scene
            .sandbox
            .clone_of(&scene.remote, "p", &["--filter=blob:none"]);
        assert!(missing(&part) > 0, "the clone has every object");
    });
}

/// How many objects of its branches a partial clone lacks.
fn missing(repo: &Repo) -> usize {
    repo.git(&["rev-list", "--objects", "--all", "--missing=print"])
        .matches('?')
        .count()
}

// ------------------------------------------------------------------------------------------------------ the transports

// REQ-SYNC-009, REQ-SYNC-002, REQ-STORE-002: a user whose remote is reached by ssh could not share, or would send another
// thing than by a path. (Scenario 20, with 3.)
#[test]
fn over_ssh_a_level_says_what_goes() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let log = ssh_stand_in(&scene.sandbox);
        scene.set_url(&ssh_url(&scene.remote));
        a_level_says_what_goes(&scene);
        assert!(lines(&log) > 0, "ssh was not used");
    });
}

// REQ-SYNC-009, REQ-SYNC-007: a colleague would see no links over ssh. (Scenario 20, with 8.)
#[test]
fn over_ssh_a_second_clone_reads() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let log = ssh_stand_in(&scene.sandbox);
        scene.set_url(&ssh_url(&scene.remote));
        a_second_clone_reads(&scene);
        assert!(lines(&log) > 0, "ssh was not used");
    });
}

// REQ-SYNC-009: a remote on a mounted disk is named by its path, not by a URL.
#[test]
fn over_a_path_a_level_says_what_goes() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        scene.set_url(text(&scene.remote.dir));
        a_level_says_what_goes(&scene);
    });
}

// REQ-SYNC-009: the ssh command that a repository names for its key would not be used, and the login would fail.
#[test]
fn the_ssh_command_of_the_repository_is_used() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (program, log) = (
            scene.sandbox.path("home/my-ssh"),
            scene.sandbox.path("my-ssh.log"),
        );
        ssh_program(&scene.sandbox, &program, &log);
        scene.set_url(&ssh_url(&scene.remote));
        let a = &scene.a;
        // On the PATH there is one that serves nobody.
        script(&scene.sandbox.env.bin().join("ssh"), "exit 255\n");
        a.git(&["config", "ssh.variant", "ssh"]);
        a.git(&["config", "core.sshCommand", text(&program)]);
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "ledger");
        sync_well(a);
        assert_eq!(links(&scene.shared()), pairs(&[(&a.head(), &session)]));
        assert!(lines(&log) > 0);
    });
}

// REQ-SYNC-009: a repository that shortens its URLs, or keeps its login in a credential helper of its own, could not
// share. (Scenario 18.)
#[test]
fn a_url_rewrite_and_a_credential_helper_of_the_repository_are_used() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        login_transport(&scene.sandbox);
        let parent = scene.remote.dir.parent().unwrap();
        a.git(&[
            "config",
            &format!("url.login::{}/.insteadOf", text(parent)),
            "team:",
        ]);
        a.git(&["remote", "set-url", "origin", "team:remote.git"]);
        let log = credential_helper(&scene.sandbox, a);
        let session = scene.linked(a, "run_1", &a.head());
        share(a, "all");
        assert!(!log.exists(), "share used the network");
        sync_well(a);
        assert!(lines(&log) > 0, "the helper was not asked");
        session.is_on(&scene.shared());
        // The password that Git was given is nobody's business.
        let run = quiet(a, &["sync", "origin"]);
        run.ok().hides(LOGIN.1);
        assert!(a.store().find(LOGIN.1).is_empty());
    });
}

// ----------------------------------------------------------------------------------------------------- several push URLs

/// Gives `origin` of `repo` a second push URL, beside its own.
fn second_push_url(scene: &Scene, repo: &Repo) -> Repo {
    let second = scene
        .sandbox
        .clone_of(&scene.remote, "second.git", &["--bare"]);
    for dir in [&scene.remote.dir, &second.dir] {
        let url = url(dir);
        repo.git(&["remote", "set-url", "--add", "--push", "origin", &url]);
    }
    second
}

// REQ-SYNC-001, REQ-SYNC-005: a second repository that misses one push would stay behind for good, and nobody would see it.
// Two push URLs, and two URLs that Git pushes to because there is no push URL. (Scenario 15, list 1 and 26.)
#[test]
fn share_refuses_a_remote_with_several_push_urls() {
    with_each_git(|git| {
        for setting in ["remote.origin.pushurl", "remote.origin.url"] {
            let scene = Scene::new(git);
            let a = &scene.a;
            scene.linked(a, "run_1", &a.head());
            let second = if setting == "remote.origin.pushurl" {
                second_push_url(&scene, a)
            } else {
                let second = scene.sandbox.bare("second.git", scene.format);
                a.git(&["config", "--add", setting, &url(&second.dir)]);
                second
            };
            for level in ["ledger", "all"] {
                refused(a, &["share", "origin", level]).says(setting);
            }
            assert!(settings(a).is_empty());
            assert!(state(a, "origin", "consent").is_none());
            for remote in [scene.shared(), Store::of_remote(&second)] {
                assert!(shared_refs(&remote).is_empty());
            }
        }
    });
}

// REQ-SYNC-005, REQ-SYNC-001, REQ-SYNC-007: the second push URL came later, and the records would go to a place that was
// not agreed, or the user would no longer get what others share. (Scenario 15, list 1 and 11.)
#[test]
fn a_push_url_that_was_added_after_share_stops_the_push_alone() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let (a, b) = (&scene.a, &scene.b);
        let head = a.head();
        let theirs = scene.linked(b, "run_2", &head);
        share(b, "all");
        sync_well(b);
        let before = scene.shared().refs();
        let mine = scene.linked(a, "run_1", &head);
        share(a, "all");
        let second = second_push_url(&scene, a);

        let all = document(a, &["sync", "origin"], 2);
        let result = about(&all, "origin");
        assert_eq!(result.at("published").text(), "unfit", "{result:?}");
        assert_eq!(result.at("fetched").text(), "merged");
        assert_eq!(result.at("arrived.links").number(), 1);
        assert_eq!(result.at("urls.push").items().len(), 2);
        assert!(why(&all, "origin").contains("remote.origin.pushurl"));
        let run = quiet(a, &["sync"]);
        run.status(2);
        let said = assert_said(&run, &["origin"], &["origin"]);
        assert!(said.contains("remote.origin.pushurl"), "{said}");
        let both = pairs(&[(&head, &theirs), (&head, &mine)]);
        assert_eq!(links(&a.store()), both);
        assert_eq!(scene.shared().refs(), before);
        assert!(shared_refs(&Store::of_remote(&second)).is_empty());

        a.git(&["config", "--unset-all", "remote.origin.pushurl"]);
        assert_eq!(sync_well(a).at("published").text(), "done");
        assert_eq!(links(&scene.shared()), both);
    });
}

// ------------------------------------------------------------------------------------------------------- unfit remotes

/// A setting that makes a remote unfit.
struct Unfit {
    /// The commands of Git that make it.
    commands: Vec<Vec<String>>,
    /// A word that a message has when it names the setting.
    name: &'static str,
    /// Whether it makes the fetch unsafe or impossible as well.
    stops_the_fetch: bool,
}

/// The remotes that cannot be made safe (ARCHITECTURE §5.5). For the remote without a URL and with an empty one the
/// message is not known: there is no value to name.
fn unfit(scene: &Scene) -> Vec<Unfit> {
    let make = |commands: &[&[&str]], name, stops_the_fetch| Unfit {
        commands: commands
            .iter()
            .map(|words| words.iter().map(|word| word.to_string()).collect())
            .collect(),
        name,
        stops_the_fetch,
    };
    let ext = format!("ext::git %s {}", text(&scene.remote.dir));
    let refspec = "+refs/*:refs/remotes/origin/*";
    vec![
        make(
            &[&["config", "--add", "remote.origin.fetch", refspec]],
            "remote.origin.fetch",
            false,
        ),
        make(
            &[&["config", "remote.origin.mirror", "true"]],
            "remote.origin.mirror",
            false,
        ),
        make(
            &[
                &["config", "protocol.ext.allow", "always"],
                &["remote", "set-url", "origin", &ext],
            ],
            "ext::",
            true,
        ),
        make(&[&["remote", "set-url", "origin", "fd::17"]], "fd::", true),
        make(
            &[&["config", "--unset", "remote.origin.url"]],
            "origin",
            true,
        ),
        make(&[&["config", "remote.origin.url", ""]], "origin", true),
        // `-c` cannot turn off a hook of this name.
        make(
            &[
                &["config", "hook.a=b.command", "true"],
                &["config", "hook.a=b.event", "pre-push"],
            ],
            "hook.a=b",
            true,
        ),
    ]
}

/// Runs `test` once for each setting that makes a remote unfit, each time in a scene of its own.
fn with_each_unfit(git: Option<&std::path::Path>, test: impl Fn(&Scene, &Unfit)) {
    let mut n = 0;
    loop {
        let scene = Scene::new(git);
        let all = unfit(&scene);
        let Some(setting) = all.get(n) else { break };
        test(&scene, setting);
        n += 1;
    }
}

impl Unfit {
    fn set(&self, repo: &Repo) {
        for command in &self.commands {
            let command: Vec<&str> = command.iter().map(String::as_str).collect();
            repo.git(&command);
        }
    }
}

// REQ-SYNC-009, REQ-SYNC-006, REQ-STORE-004: a push would leave a ref in the user's repository that breaks `git gc`, or
// say that it worked although the remote lacks the objects. (Scenario 16.)
#[test]
fn share_refuses_a_remote_that_cannot_be_made_safe() {
    with_each_git(|git| {
        with_each_unfit(git, |scene, setting| {
            let a = &scene.a;
            scene.linked(a, "run_1", &a.head());
            setting.set(a);
            for level in ["ledger", "all"] {
                refused(a, &["share", "origin", level]).says(setting.name);
            }
            assert!(settings(a).is_empty());
            assert!(state(a, "origin", "consent").is_none());
            assert!(shared_refs(&scene.shared()).is_empty());
        });
    });
}

// REQ-SYNC-009, REQ-SYNC-006, REQ-STORE-004, REQ-SYNC-007: the same when the setting comes after `share`; and where only the
// push is unsafe, the user still gets what others share. (Scenario 16, list 11.)
#[test]
fn sync_refuses_a_remote_that_became_unfit() {
    with_each_git(|git| {
        with_each_unfit(git, |scene, setting| {
            let (a, name) = (&scene.a, setting.name);
            scene.linked(a, "run_1", &a.head());
            share(a, "all");
            setting.set(a);
            // Unfit comes before what is not as agreed: the last ones changed the URLs too.
            let expected = if setting.stops_the_fetch {
                ["unfit", "not tried"]
            } else {
                ["no ledger", "unfit"]
            };
            let all = document(a, &["sync", "origin"], 2);
            let result = about(&all, "origin");
            let said = [result.at("fetched").text(), result.at("published").text()];
            assert_eq!(said, expected, "{name}: {result:?}");
            assert!(why(&all, "origin").contains(name), "{name}: {all:?}");
            assert_no_records(&result);
            let run = quiet(a, &["sync"]);
            run.status(2).says(name);
            assert_said(&run, &["origin"], &["origin"]);

            let status = if setting.stops_the_fetch { 2 } else { 0 };
            let fetched = document(a, &["fetch", "origin"], status);
            let fetched = about(&fetched, "origin");
            assert_eq!(fetched.at("fetched").text(), expected[0], "{name}");
            assert!(shared_refs(&scene.shared()).is_empty(), "{name}");
            assert!(!a.refs().contains("register"), "{name}");
        });
    });
}

// --------------------------------------------------------------------------------------------------------------- hooks

const HOOKS: [&str; 6] = [
    "pre-push",
    "reference-transaction",
    "post-merge",
    "post-checkout",
    "post-commit",
    "post-rewrite",
];

// REQ-SYNC-009, REQ-SYNC-006: a user's test suite would run, or their policy hook refuse, when only the register is sent.
// (Scenario 17.)
#[test]
fn no_hook_of_the_code_repository_runs() {
    with_each_git(|git| {
        for place in ["hooks", "core.hooksPath", "configuration"] {
            let scene = Scene::new(git);
            let (a, b) = (&scene.a, &scene.b);
            // The programs are no part of the pictures of the repositories.
            let log = scene.sandbox.path("hooks.log");
            for repo in [a, b] {
                let own = repo.git_dir().join("hooks");
                let other = scene.sandbox.path("home/hooks");
                match place {
                    "hooks" => logging_hooks(&own, &HOOKS, &log),
                    "core.hooksPath" => {
                        logging_hooks(&other, &HOOKS, &log);
                        repo.git(&["config", "core.hooksPath", text(&other)]);
                    }
                    _ => {
                        logging_hooks(&other, &["any"], &log);
                        for (name, events) in [("lint", &HOOKS[..3]), ("My Tests.v2", &HOOKS[..2])]
                        {
                            let program = other.join("any");
                            repo.git(&["config", &format!("hook.{name}.command"), text(&program)]);
                            for event in events {
                                repo.git(&[
                                    "config",
                                    "--add",
                                    &format!("hook.{name}.event"),
                                    event,
                                ]);
                            }
                        }
                    }
                }
            }
            let known = place != "configuration"
                || a.git_run(&["hook", "list", "pre-push"]).status == Some(0);
            let session = scene.linked(a, "run_1", &a.head());
            take_log(&log);

            share(a, "all");
            sync_well(a);
            quiet(b, &["fetch", "origin"]).ok();
            scene.linked(b, "run_2", &b.head());
            share(b, "all");
            sync_well(b);
            sync_well(a);
            assert_eq!(take_log(&log), "", "hooks in {place} ran");
            session.is_on(&scene.shared());

            // They do run for the user's own push.
            a.git(&["push", "-q", "origin", "HEAD:refs/heads/mine"]);
            assert_eq!(!take_log(&log).is_empty(), known, "hooks in {place}");
        }
    });
}

// --------------------------------------------------------------------------------------------------- incomplete clones

/// Only Git 2.45 and later can disable lazy fetching while checking which commits are published (§7.3).
fn can_disable_lazy_fetch(repo: &Repo) -> bool {
    let version = repo.git(&["version"]);
    let mut parts = version.strip_prefix("git version ").unwrap().split('.');
    let major = parts.next().unwrap().parse::<u32>().unwrap();
    let minor = parts.next().unwrap().parse::<u32>().unwrap();
    (major, minor) >= (2, 45)
}

/// Scenario 19: the clone reads and records, shares when safe, and gets no code object.
#[track_caller]
fn an_incomplete_clone_shares(scene: &Scene, options: &[&str], is_shallow: bool) -> Repo {
    let a = &scene.a;
    let (old, head) = (a.git(&["rev-parse", "HEAD~1"]), a.head());
    let first = scene.linked(a, "run_1", &old);
    first.link(a, &head);
    share(a, "all");
    sync_well(a);

    let part = scene.sandbox.clone_of(&scene.remote, "part", options);
    let code = || {
        (
            part.git(&["count-objects", "-v"]),
            part.refs(),
            missing(&part),
        )
    };
    let before = code();
    if !is_shallow {
        assert!(before.2 > 0, "the clone has every object");
    }
    let fetched = about(&document(&part, &["fetch", "origin"], 0), "origin");
    assert_eq!(fetched.at("fetched").text(), "merged", "{fetched:?}");
    // The ledger is whole, whatever the clone leaves out of the code.
    let both = pairs(&[(&old, &first), (&head, &first)]);
    assert_eq!(links(&part.store()), both);
    part.store().assert_sound();
    let shown = document(&part, &["show", "HEAD"], 0);
    assert_eq!(shown.at("commits.0.sessions.0.key").text(), first.key);

    let second = scene.linked(&part, "run_2", &head);
    share(&part, "all");
    let all = if !is_shallow && !can_disable_lazy_fetch(&part) {
        // Advance the ledger after fetch: sync must still take this link while keeping the local one here.
        let third = scene.linked(a, "run_3", &head);
        sync_well(a);
        let remote = scene.remote.refs();
        let log = scene.sandbox.path("push.log");
        logging_hooks(&scene.remote.dir.join("hooks"), &["pre-receive"], &log);
        let received = sync(&part, 2);
        assert_eq!(received.at("fetched").text(), "merged", "{received:?}");
        assert_eq!(received.at("published").text(), "not tried", "{received:?}");
        let error = received.at("error").text();
        for reason in ["partial clone", "fetch", "Git 2.45"] {
            assert!(error.contains(reason), "{error}");
        }
        assert_no_records(&received);
        for field in ["transcripts", "refs"] {
            assert!(received.at(field).items().is_empty(), "{received:?}");
        }
        assert_eq!(take_log(&log), "", "the remote saw a push");
        assert_eq!(scene.remote.refs(), remote);
        second.is_not_on(&scene.shared());
        let shared = pairs(&[(&old, &first), (&head, &first), (&head, &third)]);
        let mut local = shared.clone();
        local.insert((head.clone(), second.key.clone()));
        assert_eq!(links(&part.store()), local);
        part.store().assert_sound();
        shared
    } else {
        let sent = sync_well(&part);
        assert_eq!(sent.at("published").text(), "done", "{sent:?}");
        assert_eq!(sent.at("isShallow"), &Json::Bool(is_shallow), "{sent:?}");
        second.is_on(&scene.shared());
        pairs(&[(&old, &first), (&head, &first), (&head, &second)])
    };
    first.is_on(&scene.shared());
    assert_eq!(code(), before, "the code repository changed");

    sync_well(a);
    assert_eq!(links(&a.store()), all);
    assert_eq!(links(&scene.shared()), all);
    scene.shared().assert_sound();
    part
}

// REQ-NFR-009, REQ-SYNC-009, REQ-STORE-004: a CI job's clone could not read or share, or would download the history; and a
// commit that it cannot show to be published would be held back without the reason. (Scenario 19, list 30.)
#[test]
fn a_shallow_clone_reads_and_shares() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let part = an_incomplete_clone_shares(&scene, &["--depth=1"], true);
        let is_shallow = || part.git(&["rev-parse", "--is-shallow-repository"]);
        assert_eq!(is_shallow(), "true", "the history was fetched");

        // The branch went on, and the clone got its new end without the way that leads there.
        let old = part.head();
        scene.push_commit(&scene.a, "newer");
        part.git(&["fetch", "-q", "--depth=1", "origin"]);
        let third = scene.linked(&part, "run_3", &old);
        let kept = sync_well(&part);
        assert_eq!(kept.at("isShallow"), &Json::Bool(true));
        assert_eq!(kept.at("headsNotHere").number(), 0, "{kept:?}");
        let expected = [
            (Held::Link(&old, &third), "unpublished", Some(1)),
            (Held::Session(&third), "unpublished", Some(1)),
        ];
        assert_held(&part, &kept, &expected);
        quiet(&part, &["sync", "origin"]).ok().says("shallow");
        third.is_not_on(&scene.shared());
        assert_eq!(is_shallow(), "true", "the history was fetched");
    });
}

// REQ-NFR-009, REQ-SYNC-009, REQ-STORE-004: the filter of the clone would drop the records, or a command download the
// files that the user left out. (Scenario 19.)
#[test]
fn a_partial_clone_reads_and_shares() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        an_incomplete_clone_shares(&scene, &["--filter=blob:none", "--no-checkout"], false);
    });
}

// ----------------------------------------------------------------------------------------------- footprint and network

// REQ-PRIV-001, REQ-SYNC-001: a query or a hook would connect to a server, which then learns when the user works.
#[test]
fn only_fetch_and_sync_connect() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        let log = ssh_stand_in(&scene.sandbox);
        scene.set_url(&ssh_url(&scene.remote));
        quiet(a, &["share", "origin"]).ok();
        a.register(&["init"]).ok();
        let session = scene.linked(a, "run_1", &a.head());
        // Nothing is enabled, so there is no remote to go to.
        quiet(a, &["sync"]).ok();
        share(a, "all");
        scene.commit(a, "with-hooks");
        for args in [
            &["show", "HEAD~1"][..],
            &["sessions"],
            &["transcript", &session.key],
            &["status"],
            &["verify"],
            &["unlink", "HEAD~1", &session.key],
            &["private", &session.key],
            &["allow", &session.key],
            &["drain"],
        ] {
            quiet(a, args).ok();
        }
        assert_eq!(lines(&log), 0, "{:?}", std::fs::read_to_string(&log));
        sync_well(a);
        assert!(lines(&log) > 0);

        // A session that is on the remote only is not fetched by a query that was not asked to.
        let b = &scene.b;
        session.link(a, "HEAD~1");
        sync_well(a);
        quiet(b, &["fetch", "origin"]).ok();
        take_log(&log);
        quiet(b, &["show", "HEAD"]).ok().says(&session.key);
        quiet(b, &["sessions"]).ok();
        quiet(b, &["transcript", &session.key]).status(2);
        quiet(b, &["share", "origin", "all"]).ok();
        assert_eq!(lines(&log), 0, "{:?}", std::fs::read_to_string(&log));
    });
}

// REQ-STORE-004, REQ-SYNC-006, REQ-STORE-001: a user would find the register in their log, their status or their own pushes
// after sharing. (Scenario 21.)
#[test]
fn after_sharing_plain_git_knows_nothing_of_it() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let clones = [&scene.a, &scene.b];
        for repo in clones {
            repo.register(&["init"]).ok();
        }
        let others = |repo: &Repo| -> Vec<String> {
            let all = repo.git(&["config", "--local", "--list"]);
            all.lines()
                .filter(|line| !line.starts_with("register."))
                .map(str::to_string)
                .collect()
        };
        let config = clones.map(others);
        for (repo, name) in clones.into_iter().zip(["one", "two"]) {
            repo.git(&["checkout", "-q", "-b", name]);
            let commit = scene.push_commit(repo, name);
            scene.linked(repo, name, &commit);
            share(repo, "all");
            sync_well(repo);
        }
        let expected = clones.map(Repo::refs);
        sync_well(&scene.a);
        quiet(&scene.b, &["sync"]).ok();
        assert_eq!(shared_refs(&scene.shared()).len(), 3);

        let empty = scene.sandbox.bare("empty.git", Format::Sha1);
        for ((repo, config), refs) in clones.into_iter().zip(config).zip(expected) {
            assert_eq!(repo.git(&["status", "--porcelain"]), "");
            assert_eq!(others(repo), config);
            assert_eq!(repo.refs(), refs);
            assert!(!refs.contains("register"), "{refs}");
            let authors = repo.git(&["log", "--all", "--format=%an %ae"]);
            assert!(!authors.contains("gitregister"), "{authors}");
            // To an empty repository: at `origin` a mirror push names the shared refs, because it deletes them
            // (REQ-SYNC-006).
            let mirror = ["push", "--mirror", "--dry-run", text(&empty.dir)];
            let run = repo.git_run(&mirror);
            run.ok().hides("refs/register");
            // The user's own fetch and pull bring nothing of it either.
            repo.git(&["fetch", "-q", "--all", "--tags"]);
            assert!(!repo.refs().contains("register"));
            repo.git(&["fsck", "--full", "--strict"]);
        }
        let plain = scene.sandbox.clone_of(&scene.remote, "plain", &[]);
        assert!(!plain.refs().contains("register"));
    });
}

// REQ-SYNC-009, REQ-NFR-009: a user who once fetched the ledger by hand would get a store that lacks what the clone has.
#[test]
fn a_ledger_that_was_fetched_by_hand_does_no_harm() {
    with_each_git(|git| {
        for depth in [&[][..], &["--depth=1"]] {
            let scene = Scene::new(git);
            let (a, b) = (&scene.a, &scene.b);
            let first = scene.linked(a, "run_1", &a.head());
            share(a, "ledger");
            sync_well(a);
            let second = Session::new(&a.dir, "run_2");
            second.import(&scene.sandbox, a);
            second.link(a, "HEAD");
            sync_well(a);
            let by_hand = [&["fetch", "-q"], depth, &["origin", LEDGER]].concat();
            b.git(&by_hand);
            quiet(b, &["fetch", "origin"]).ok();
            b.store().assert_sound();
            let head = b.head();
            assert_eq!(
                links(&b.store()),
                pairs(&[(&head, &first), (&head, &second)])
            );
        }
    });
}

// REQ-SYNC-005: a remote that cannot be reached would stop the work with the others, or be remembered as a refusal.
#[test]
fn a_remote_that_is_away_does_not_stop_the_others() {
    with_each_git(|git| {
        let scene = Scene::new(git);
        let a = &scene.a;
        let away = scene.add_remote(a, "away");
        let session = scene.linked(a, "run_1", &a.head());
        a.git(&["push", "-q", "away", "main"]);
        for remote in ["away", "origin"] {
            quiet(a, &["share", remote, "ledger"]).ok();
        }
        let elsewhere = scene.sandbox.path("elsewhere");
        std::fs::rename(&away.dir, &elsewhere).unwrap();
        let all = document(a, &["sync"], 2);
        let names: Vec<&str> = all
            .at("remotes")
            .items()
            .iter()
            .map(|remote| remote.at("remote").text())
            .collect();
        assert_eq!(names, ["away", "origin"]);
        let result = about(&all, "away");
        assert_eq!(result.at("fetched").text(), "unreachable", "{result:?}");
        assert_eq!(result.at("published").text(), "not tried", "{result:?}");
        why(&all, "away");
        let done = about(&all, "origin");
        assert_eq!(done.at("published").text(), "done");
        assert!(done.get("error").is_none(), "{done:?}");
        assert_eq!(links(&scene.shared()), pairs(&[(&a.head(), &session)]));
        assert!(state(a, "away", "error").is_none(), "it was remembered");
        // In text, each remote has its lines, and the one that was not done a sentence of its own (list 13).
        let run = quiet(a, &["sync"]);
        run.status(2);
        assert_said(&run, &["away", "origin"], &["away"]);

        std::fs::rename(&elsewhere, &away.dir).unwrap();
        quiet(a, &["sync"]).ok();
        assert_eq!(links(&Store::of_remote(&away)), links(&scene.shared()));
        assert_eq!(sync(a, 0).at("published").text(), "nothing to send");
    });
}
