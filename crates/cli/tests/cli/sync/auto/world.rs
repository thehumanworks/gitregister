//! A user who pushes, and what the hook does for that: a marker in the queue, and a sync that is given the Git that pushes.

use std::process::{Child, Command, Stdio};

use register_core::event::{Body, EventName, Pairs, ProcessId, Pushed, RemoteName, Rewrite};
use register_core::ids::Time;
use register_core::record::Rewrite as How;

use super::*;
use crate::drain::absolute;

/// The time of the machines of these tests, in seconds.
pub const NOW: u64 = 1_800_000_000;

/// A push of the user. A process of the test stands for its Git, because that is what the marker names.
pub struct Push {
    git: Child,
    /// The commit that the push is about. A session is linked to it, or is once a drain has read the queue.
    pub commit: String,
    /// The number of the marker, which is its name too.
    number: u64,
}

impl Push {
    /// A push of a commit with a session of its own, which the ledger knows already. It is under way.
    pub fn begins(two: &Two, remote: &str, number: u64) -> Push {
        let commit = two.a.committed(&format!("commit {number}"));
        two.a.did(&format!("codex:1{number}"), "more", 1, "HEAD");
        Push::of(two, remote, number, commit)
    }

    /// The same of a commit that was amended just now. Only an event in the queue leads from the session to the new one.
    pub fn begins_with_an_event(two: &Two, remote: &str, number: u64) -> Push {
        let old = two.a.committed(&format!("commit {number}"));
        two.a.did(&format!("codex:1{number}"), "more", 1, "HEAD");
        let amend = ["commit", "-q", "--allow-empty", "--amend", "-m", "amended"];
        git(&two.a.code, &amend);
        let new = two.a.id("HEAD");
        let id = |id: &str| CommitId::new(id).unwrap();
        let rewrite = Body::Rewrite(Rewrite {
            at: Time::new(NOW).unwrap(),
            worktree: absolute(&two.a.code),
            how: How::Amend,
            pairs: Pairs::new(vec![(id(&old), id(&new))]).unwrap(),
        });
        two.a.queue(1000 + number, rewrite);
        Push::of(two, remote, number, new)
    }

    /// The same of a commit whose session is linked to it already.
    pub fn of(two: &Two, remote: &str, number: u64, commit: String) -> Push {
        let git = Command::new("/bin/sh")
            .args(["-c", "read line"])
            .envs([crate::support::ceiling()])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let push = Push {
            git,
            commit,
            number,
        };
        mark(two, remote, number, Some(push.id()), NOW);
        push
    }

    pub fn id(&self) -> u32 {
        self.git.id()
    }

    /// The remote gets the commits. The Git that sends them can live on.
    pub fn sends(&self, two: &Two, remote: &str) {
        // Each has a branch of its own, so that the order in which they end takes no commit away again.
        let what = format!("{}:refs/heads/push-{}", self.commit, self.number);
        git(&two.a.code, &["push", "-q", remote, &what]);
    }

    /// The Git that pushes is gone.
    pub fn ends(&mut self) {
        drop(self.git.stdin.take());
        self.git.wait().unwrap();
    }

    /// The whole of it for such a commit. It adds nothing to the ledger of the clone, so nothing moves for a run that is at work.
    pub fn is_made_of(two: &Two, remote: &str, number: u64, commit: String) -> Push {
        let mut push = Push::of(two, remote, number, commit);
        push.sends(two, remote);
        push.ends();
        push
    }

    /// The whole of it.
    pub fn is_made(two: &Two, remote: &str, number: u64) -> Push {
        let mut push = Push::begins(two, remote, number);
        push.sends(two, remote);
        push.ends();
        push
    }

    /// Whether its marker still waits.
    pub fn is_marked(&self, two: &Two) -> bool {
        two.a.queued().contains(&self.marker())
    }

    /// Whether that names no process.
    pub fn has_no_process(&self, two: &Two) -> bool {
        let path = format!("{}/events/{}", two.a.register(), self.marker());
        !fs::read_to_string(path).unwrap().contains("pusher")
    }

    fn marker(&self) -> String {
        EventName::new(self.number, 1, 0).unwrap().to_string()
    }
}

impl Drop for Push {
    fn drop(&mut self) {
        drop(self.git.stdin.take());
        let _ = self.git.wait();
    }
}

/// Commits that wait for their pushes, each with a session of its own.
pub fn commits(two: &Two, numbers: std::ops::Range<u64>) -> Vec<String> {
    let commit = |number| {
        let commit = two.a.committed(&format!("commit {number}"));
        two.a.did(&format!("codex:1{number}"), "more", 1, "HEAD");
        commit
    };
    numbers.map(commit).collect()
}

/// Puts the marker of a push in the queue as the hook does.
pub fn mark(two: &Two, remote: &str, number: u64, pusher: Option<u32>, at: u64) {
    let pushed = Pushed {
        at: Time::new(at).unwrap(),
        remote: RemoteName::new(remote).unwrap(),
        pusher: pusher.and_then(ProcessId::new),
    };
    two.a.queue(number, Body::Pushed(pushed));
}

/// Lets the pushes to a remote be followed.
pub fn sets_auto(two: &Two, remote: &str, value: &str) {
    let name = format!("register.{remote}.auto");
    git(&two.a.code, &["config", &name, value]);
}

/// A machine that may do all that a sync with its drain and its line in the log does.
pub fn machine(two: &Two) -> Disturbed {
    let mut machine = two.machine(&two.a);
    machine.follows = true;
    machine
}

/// Runs the sync that the hook starts for a push. It prints nothing and ends well, whatever comes of it.
#[track_caller]
pub fn follow(two: &Two, remote: &str, push: &Push) {
    follow_on(&mut machine(two), remote, Some(push.id()));
}

#[track_caller]
pub fn follow_on(machine: &mut Disturbed, remote: &str, pusher: Option<u32>) {
    let mut arguments = vec!["sync".to_string(), "--after-push".into(), remote.into()];
    arguments.extend(pusher.map(|id| format!("--pid={id}")));
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let ran = run_on(&arguments, machine);
    assert_eq!((ran.status, &*ran.out, &*ran.err), (0, "", ""));
}

/// A `sync` that a person typed, and what it says about the remote.
#[track_caller]
pub fn person(two: &Two, remote: &str, status: u8) -> Json {
    let ran = run_on(&["sync", remote, "--json"], &mut machine(two));
    assert_eq!(ran.status, status, "{} {}", ran.out, ran.err);
    about(&ran, remote)
}

/// The number of markers of a remote that wait.
pub fn markers_of(two: &Two, remote: &str) -> usize {
    let events = two.a.queued().into_iter();
    let texts = events.map(|name| {
        fs::read_to_string(format!("{}/events/{name}", two.a.register())).unwrap_or_default()
    });
    let of_remote = format!("\"remote\":\"{remote}\",\"t\":\"pushed\"");
    texts.filter(|text| text.contains(&of_remote)).count()
}

/// Whether a repository, by its path, has the link of a session to this commit in its ledger.
pub fn links_to(repository: &str, commit: &str) -> bool {
    if refs(repository, LEDGER_REF).is_empty() {
        return false;
    }
    let paths = git(repository, &["ls-tree", "-r", "--name-only", LEDGER_REF]);
    let mut links = paths.lines().filter(|path| path.starts_with("links/"));
    links.any(|path| git(repository, &["show", &format!("{LEDGER_REF}:{path}")]).contains(commit))
}

/// The lines that automatic syncs left in the log: what stands after the operation.
pub fn lines_of(two: &Two) -> Vec<String> {
    let lines = two.a.logged().into_iter();
    lines
        .filter_map(|line| line.strip_prefix("auto-sync ").map(str::to_string))
        .collect()
}

/// The word of each of them, which says how the sync ended.
pub fn log_of(two: &Two) -> Vec<String> {
    let words = lines_of(two).into_iter();
    words
        .map(|line| line.split(' ').next().unwrap().to_string())
        .collect()
}

/// Two clones of which the first follows its pushes to `origin`, and which sign nothing.
pub fn without_key(level: &str, git_program: PathBuf) -> Two {
    let two = Two::sharing(level, git_program);
    sets_auto(&two, "origin", "true");
    two
}

/// Runs something beside a key that waits already, and signs all that it asks for at once. Gives how often it asked. The numbers of
/// these come to [`Signer::run_beside`] too, after it.
pub fn nested(signer: &Signer, run: impl FnOnce()) -> usize {
    let before = signer.asked().len();
    let most = before + 1..before + 9;
    most.clone()
        .for_each(|number| signer.answer(number, Says::Yes));
    run();
    let after = signer.asked().len();
    for number in most.filter(|number| *number > after) {
        fs::remove_file(signer.at(&format!("answers/{number}"))).unwrap();
    }
    after - before
}
