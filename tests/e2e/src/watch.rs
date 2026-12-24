//! Git at the time of the clock, and what the register made of it: the links of a commit, and what still waits.

use std::path::Path;

use crate::agent::eventually;
use crate::sandbox::AUTHOR;
use crate::{Repo, Run, Sandbox, Started};

impl Sandbox {
    /// A sandbox whose home has the directories of both agents, by which `init` finds them (ARCHITECTURE §5.9).
    pub fn with_agents() -> Sandbox {
        let sandbox = Sandbox::new();
        for dir in [".claude", ".codex"] {
            std::fs::create_dir_all(sandbox.env.home().join(dir)).expect("a directory");
        }
        sandbox
    }
}

impl Repo {
    /// Runs Git here at the time of the clock with more variables: an agent's marker, or none for a person.
    #[track_caller]
    pub fn git_as(&self, variables: &[(&'static str, String)], args: &[&str]) -> Run {
        self.git_as_with(variables, args, b"")
    }

    /// [`Repo::git_as`] with something on standard input.
    #[track_caller]
    pub fn git_as_with(
        &self,
        variables: &[(&'static str, String)],
        args: &[&str],
        input: &[u8],
    ) -> Run {
        let mut command = self.env.command("git", &self.dir);
        command
            .args(args)
            .env("GIT_AUTHOR_NAME", AUTHOR.0)
            .env("GIT_AUTHOR_EMAIL", AUTHOR.1)
            .env("GIT_COMMITTER_NAME", AUTHOR.0)
            .env("GIT_COMMITTER_EMAIL", AUTHOR.1)
            .envs(variables.iter().map(|(name, value)| (*name, value)));
        Started::new(command, input).wait()
    }

    /// A person stages the named files and commits them, now. Returns the commit's ID.
    #[track_caller]
    pub fn commit_by_hand(&self, files: &[&str], message: &str) -> String {
        let mut add = vec!["add", "--"];
        add.extend_from_slice(files);
        self.git(&add);
        self.git_as(&[], &["commit", "-q", "-m", message]).ok();
        self.head()
    }

    /// What `show --json` says about a commit: a line `<session key> <kind> <evidence>…` for each link, sorted.
    #[track_caller]
    pub fn links(&self, commit: &str) -> Vec<String> {
        let shown = self.register(&["show", commit, "--json"]).ok().json();
        assert_eq!(shown.at("commits.0.id").text(), commit);
        let mut lines = Vec::new();
        for session in shown.at("commits.0.sessions").items() {
            for link in session.at("links").items() {
                let mut line = format!("{} {}", session.at("key").text(), link.at("kind").text());
                for tag in link.at("evidence").items() {
                    line.push(' ');
                    line.push_str(tag.text());
                }
                lines.push(line);
            }
        }
        lines.sort();
        lines
    }

    /// The keys of the sessions that `sessions --json` lists, sorted.
    #[track_caller]
    pub fn session_keys(&self) -> Vec<String> {
        let listed = self.register(&["sessions", "--json"]).ok().json();
        let mut keys: Vec<String> = listed
            .at("sessions")
            .items()
            .iter()
            .map(|session| session.at("key").text().to_string())
            .collect();
        keys.sort();
        keys
    }

    /// The events that wait for a drain, as `status` counts them: sessions, commits and rewrites. An event of a push
    /// is not handled by the drain (FORMATS §6).
    #[track_caller]
    pub fn waiting(&self) -> u64 {
        let status = self.register(&["status", "--json"]).ok().json();
        ["sessionEvents", "commitEvents", "rewriteEvents"]
            .iter()
            .map(|kind| status.at("waiting").at(kind).number())
            .sum()
    }

    /// Waits until nothing waits, without any command that drains: what the hooks started in the background has to do
    /// all of the work.
    #[track_caller]
    pub fn settle_in_the_background(&self) {
        eventually(
            "the background handled every event",
            || (self.waiting() == 0).then_some(()),
            || self.state_of_the_register(),
        );
        self.assert_nothing_failed();
    }

    /// Waits until nothing waits, and checks that no event was set aside. A query drains too, and one is made each
    /// time: a drain in the background may leave the last events to the next one (ARCHITECTURE §5.1).
    #[track_caller]
    pub fn settle(&self) {
        eventually(
            "nothing waits to be processed",
            || {
                self.register(&["sessions", "--json"]).ok();
                (self.waiting() == 0).then_some(())
            },
            || self.state_of_the_register(),
        );
        self.assert_nothing_failed();
    }

    #[track_caller]
    fn assert_nothing_failed(&self) {
        let status = self.register(&["status", "--json"]).ok().json();
        assert_eq!(
            status.at("waiting.failed").number(),
            0,
            "an event was set aside\n{}",
            self.state_of_the_register()
        );
    }

    /// Checks which links a commit has once everything is processed. Every session must have ended: a commit waits
    /// for one that is open (ARCHITECTURE §5.1).
    #[track_caller]
    pub fn assert_links(&self, commit: &str, expected: &[String]) {
        self.settle();
        let mut expected = expected.to_vec();
        expected.sort();
        let shown = self.links(commit);
        assert!(
            shown == expected,
            "the links of {commit}\nshown:     {shown:#?}\nspecified: {expected:#?}\n{}",
            self.state_of_the_register()
        );
    }

    /// Waits until a commit has these links, for a session that says nothing more to this repository: its commit may
    /// wait for it for a day (ARCHITECTURE §5.1), but the marker counts at once. When nothing waits any more the
    /// links are what they are, so a link that is missing then is missing for good.
    #[track_caller]
    pub fn assert_links_appear(&self, commit: &str, expected: &[String]) {
        eventually(
            "the commit has its links",
            || {
                let is_done = self.waiting() == 0;
                let shown = self.links(commit);
                assert!(
                    shown == expected || !is_done,
                    "nothing waits, and the links of {commit} are\n{shown:#?}\nspecified: {expected:#?}\n{}",
                    self.state_of_the_register()
                );
                (shown == expected).then_some(())
            },
            || self.state_of_the_register(),
        );
    }

    /// What helps to read a failure: the status, the log and what waits.
    pub fn state_of_the_register(&self) -> String {
        let read = |path: &Path| std::fs::read_to_string(path).unwrap_or_default();
        let mut text = self.register(&["status", "--json"]).describe();
        text.push_str("\nlog:\n");
        text.push_str(&read(&self.register_dir().join("log")));
        for name in ["events", "events/failed", "state/sessions", "state/facts"] {
            let Ok(entries) = std::fs::read_dir(self.register_dir().join(name)) else {
                continue;
            };
            for entry in entries.flatten().filter(|entry| entry.path().is_file()) {
                let file = entry.file_name().to_string_lossy().into_owned();
                text.push_str(&format!("\n{name}/{file}: {}", read(&entry.path())));
            }
        }
        text
    }
}
