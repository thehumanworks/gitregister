//! ARCHITECTURE §7.1, "`core.fsmonitor=false` in every Git command": Git asks a program of the user which files changed,
//! or starts a daemon of its own for that, as soon as it loads the index. A person who has set this for their own Git
//! would find gitregister doing it behind each of their commits.

use std::path::Path;

use e2e::transport::{script, with_each_git};
use e2e::{Agent, Program, Repo, Sandbox, next_second, text};

/// The commands that a person asks with. The first four drain when something waits.
const QUERIES: [&[&str]; 6] = [
    &["show", "HEAD"],
    &["log"],
    &["sessions"],
    &["verify"],
    &["status"],
    &["doctor"],
];

/// A repository after `init`, with the hooks of Git and of Claude Code, where `git` is the Git of everything.
fn registered(git: Option<&Path>) -> (Sandbox, Repo) {
    let sandbox = Sandbox::plain(git);
    let link = sandbox.env.bin().join("git-register");
    std::os::unix::fs::symlink(e2e::binary(), link).unwrap();
    std::fs::create_dir_all(sandbox.env.home().join(".claude")).unwrap();
    let repo = sandbox.registered("code");
    (sandbox, repo)
}

/// An agent edits a file and commits it, with these options for its Git, and is done.
fn agent_commits(sandbox: &Sandbox, repo: &Repo, n: u32, options: &[&str]) -> (Agent, String) {
    next_second();
    let mut agent = Agent::new(sandbox, Program::ClaudeCode, &repo.dir, n);
    agent.event("SessionStart");
    agent.prompt("Change the readme");
    agent.edit(&repo.dir.join("readme.txt"), &format!("change {n}\n"));
    let git = |args: &[&str]| {
        let run = repo.git_as(&agent.variables(), &[options, args].concat());
        run.ok();
        run.out()
    };
    git(&["add", "readme.txt"]);
    let call = "git commit -m 'Change the readme'";
    let printed = git(&["commit", "-m", "Change the readme"]);
    let commit = repo.head();
    let call = agent.open_call(&repo.dir, call);
    agent.close_call(call, &printed);
    agent.end();
    (agent, commit)
}

/// One commit whose events the background handles, and then one for each query, which finds them waiting. `check` looks
/// after each.
fn use_everything(sandbox: &Sandbox, repo: &Repo, options: &[&str], check: impl Fn(&str)) {
    let (agent, commit) = agent_commits(sandbox, repo, 1, options);
    repo.settle_in_the_background();
    check("a commit");
    // What each commit changed was asked, or this test would say nothing about it.
    let links = repo.links(&commit);
    let own = format!("{} agent ", agent.key());
    assert!(
        links.len() == 1 && links[0].starts_with(&own) && links[0].contains("files:1"),
        "{links:?}"
    );
    for (n, query) in (2..).zip(QUERIES) {
        // A drain can do nothing as long as the lock is held.
        let lock = std::fs::File::options()
            .write(true)
            .open(repo.register_dir().join("lock"))
            .unwrap();
        lock.lock().unwrap();
        agent_commits(sandbox, repo, n, options);
        assert_ne!(repo.waiting(), 0);
        drop(lock);
        repo.register(query).ok();
        repo.settle();
        check(query[0]);
    }
}

// REQ-CAPTURE-008, REQ-NFR-003, REQ-STORE-004: the program would run once more in each commit, and wait for whatever it
// waits for.
#[test]
fn the_monitor_program_of_the_user_runs_for_their_own_git_alone() {
    with_each_git(|git| {
        let (sandbox, repo) = registered(git);
        let (monitor, mark) = (sandbox.path("monitor"), sandbox.path("mark"));
        // It notes who started it, and says that anything can have changed.
        let body = format!(
            "echo \"${{GITREGISTER_OWN_GIT-user}} $(ps -o args= -p $PPID)\" >> '{}'\nprintf 'token\\0/\\0'\n",
            text(&mark)
        );
        script(&monitor, &body);
        repo.git(&["config", "core.fsmonitor", text(&monitor)]);
        use_everything(&sandbox, &repo, &[], |after| {
            let ran = std::fs::read_to_string(&mark).unwrap_or_default();
            let (own, others): (Vec<&str>, Vec<&str>) =
                ran.lines().partition(|line| !line.starts_with("user "));
            assert!(
                own.is_empty(),
                "after {after}, gitregister ran it: {own:#?}"
            );
            assert!(!others.is_empty(), "it does not even run for the user");
        });
    });
}

/// Stops the daemon of a repository at the end of a test, also of one that fails.
struct Stopped<'r>(&'r Repo);

impl Drop for Stopped<'_> {
    fn drop(&mut self) {
        // There is none to stop when all is well, and an older Git does not have one.
        let mut stop = self.0.env.command("git", &self.0.dir);
        drop(stop.args(["fsmonitor--daemon", "stop"]).output());
    }
}

// REQ-STORE-004, REQ-CAPTURE-008: a process would stay behind that watches the worktree, with files in the Git directory.
#[test]
fn no_daemon_of_git_is_started() {
    with_each_git(|git| {
        let (sandbox, repo) = registered(git);
        let _stopped = Stopped(&repo);
        repo.git(&["config", "core.fsmonitor", "true"]);
        let is_running = || repo.git_run(&["fsmonitor--daemon", "status"]).status == Some(0);
        // The person's own Git would start it as well, so it is told not to.
        let options = ["-c", "core.fsmonitor=false"];
        use_everything(&sandbox, &repo, &options, |after| {
            let entries = std::fs::read_dir(repo.git_dir()).unwrap();
            let names = entries.map(|entry| entry.unwrap().file_name());
            let names = names.map(|name| name.into_string().unwrap());
            let left: Vec<String> = names.filter(|name| name.contains("fsmonitor")).collect();
            assert!(left.is_empty(), "after {after}, there is {left:?}");
            assert!(!is_running(), "after {after}, a daemon runs");
        });
        // It does start for a Git without the rule, where Git has one, so the checks above can fail.
        if cfg!(target_os = "macos") && git.is_none() {
            repo.git(&["status", "--porcelain"]);
            assert!(is_running(), "this Git starts no daemon");
        }
    });
}
