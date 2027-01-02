//! The store beside a Git that gitregister did not start, with the built program, real hooks and a real `git gc`
//! (REQ-STORE-007, REQ-INST-006, ARCHITECTURE §5.1 "Packing").

use std::path::Path;

use e2e::transport::with_each_git;
use e2e::{Agent, Repo, Sandbox, Started, Store, Transcript, eventually, text};

/// The settings that the store has for a Git of somebody else, as Git prints them.
const SETTINGS: [(&str, &str); 6] = [
    ("gc.pruneExpire", "never"),
    ("gc.packRefs", "false"),
    ("gc.bigPackThreshold", "0"),
    ("gc.auto", "0"),
    ("repack.packKeptObjects", "true"),
    ("maintenance.strategy", "gc"),
];

/// A sandbox in which every `git` is this one.
fn sandbox(git: Option<&Path>) -> Sandbox {
    let sandbox = Sandbox::with_agents();
    if let Some(git) = git {
        let script = format!("exec '{}' \"$@\"\n", text(git));
        e2e::transport::script(&sandbox.path("bin").join("git"), &script);
    }
    sandbox
}

fn config(store: &Store) -> String {
    text(&store.path.join("config")).to_string()
}

#[track_caller]
fn assert_settings(store: &Store) {
    for (key, value) in SETTINGS {
        let there = store.git(&["config", "--file", &config(store), "--get-all", key]);
        assert_eq!(there, value, "{key}");
    }
}

/// Makes the store like one of a version that did not know the settings.
fn without_settings(store: &Store) {
    for (key, _) in SETTINGS {
        store.git(&["config", "--file", &config(store), "--unset-all", key]);
    }
}

// REQ-STORE-007, REQ-INST-006: a store that was made by an older version would lose content to the next `git gc` that somebody types.
#[test]
fn a_store_gets_its_settings_when_it_is_made_and_from_init_and_repair() {
    with_each_git(|git| {
        let sandbox = sandbox(git);
        let repo = sandbox.registered("code");
        let store = repo.store();
        assert_settings(&store);
        for command in ["init", "repair"] {
            without_settings(&store);
            store.git(&["config", "--file", &config(&store), "my.own", "stays"]);
            repo.register(&[command]).ok();
            assert_settings(&store);
            let own = store.git(&["config", "--file", &config(&store), "--get", "my.own"]);
            assert_eq!(own, "stays");
            let before = std::fs::read(config(&store)).unwrap();
            repo.register(&[command]).ok();
            assert_eq!(std::fs::read(config(&store)).unwrap(), before);
        }
    });
}

/// Starts a `git gc` in the store, as a person types it.
fn gc(sandbox: &Sandbox, repo: &Repo) -> Started {
    let mut command = sandbox.env.command("git", &repo.store().path);
    command.args(["gc", "--quiet"]);
    Started::new(command, b"")
}

/// Waits until the drains of the hooks are done.
fn at_rest(repo: &Repo) {
    let lock = std::fs::File::open(repo.register_dir().join("lock")).unwrap();
    let is_done = || (repo.waiting() == 0 && lock.try_lock().is_ok()).then_some(());
    let describe = || format!("{} events wait", repo.waiting());
    eventually("the drains end", is_done, describe);
    lock.unlock().unwrap();
}

// REQ-STORE-007, REQ-INST-006, REQ-CAPTURE-008: a person types `git gc` in the store while an import, the drain of a hook and a repair
// are at work. What they report would be lost, or a ref lead nowhere.
#[test]
fn a_gc_of_a_person_costs_nothing_beside_the_commands() {
    let rounds: u32 = 5;
    with_each_git(|git| {
        let sandbox = sandbox(git);
        let repo = sandbox.registered("code");
        let mut agent = Agent::claude(&sandbox, &repo.dir, 1);
        for round in 0..rounds {
            let name = format!("run_{round}");
            let one = Transcript::new("my-agent", &name)
                .cwd(&repo.dir)
                .prompt("Hello");
            let file = one.save(&sandbox.path(&format!("{name}.jsonl")));
            agent.prompt(&format!("Prompt {round}"));

            let typed = gc(&sandbox, &repo);
            let import = repo.start(&["import", &file]);
            agent.event("Stop");
            let repair = repo.start(&["repair"]);
            import.wait().ok();
            let repair = repair.wait();
            // Beside a `gc` that is at work, or was when ours began, something can remain, and nothing but what that one is the reason
            // for: a pack or the packing that waits for it, or its files that came while this ran.
            if repair.status != Some(0) {
                let said = repair.status(2).out();
                let remains = said.lines().filter(|line| line.starts_with("  remains: "));
                let remains: Vec<&str> = remains.collect();
                let is_of_gc = |line: &&str| {
                    line.contains("`git gc`")
                        || line.ends_with("that came while this ran; run this again when no other Git is at work in the store")
                };
                assert!(!remains.is_empty(), "{said}");
                assert!(remains.iter().all(is_of_gc), "{said}");
            }
            typed.wait().assert_no_panic();
            at_rest(&repo);

            repo.store().assert_readable();
            assert_eq!(repo.store().snapshot(&one.key()).text(), one.text());
            repo.register(&["verify", "--full"]).ok();
        }
        repo.register(&["repair"]).ok();
        repo.store().assert_sound();
        let recorded = repo.store().snapshot(&agent.key()).text();
        assert!(recorded.contains(&format!("Prompt {}", rounds - 1)));
    });
}
