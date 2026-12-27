//! What `tests/reading.rs` and `tests/reading_check.rs` need: scenes in which nothing of gitregister runs but the command that a test runs, commits
//! with any bytes as their message, and the documents of FORMATS §8 read strictly.

use std::path::{Path, PathBuf};

use crate::repo::FIRST_COMMIT;
use crate::sandbox::AUTHOR;
use crate::store::record;
use crate::transport::{script, with_each_git};
use crate::{
    Agent, Format, Json, LEDGER, Program, Repo, Run, Sandbox, Started, Transcript, link_record,
    next_second, session_id, text,
};

/// Evidence of an agent's own commit, as a hook would have recorded it.
pub const AGENT: &str = r#""kind":"agent","evidence":["env:my-agent"]"#;
/// The time of every record that a test writes by hand.
pub const AT: u64 = 1_766_431_000;

/// Runs `test` in a new sandbox with the Git on `PATH`, and in another with the old one.
pub fn on_each_git(test: impl Fn(&Sandbox)) {
    with_each_git(|git| test(&Sandbox::plain(git)));
}

// ------------------------------------------------------------------------------------------------------- scenes

impl Repo {
    /// Makes the register and takes the hooks away again, so that no drain in the background moves a file while a test
    /// compares two pictures.
    #[track_caller]
    pub fn init_without_hooks(&self) -> &Repo {
        self.register(&["init", "--no-agents"]).ok();
        for hook in [
            "prepare-commit-msg",
            "post-commit",
            "post-rewrite",
            "pre-push",
        ] {
            let path = self.common_dir().join("hooks").join(hook);
            if path.exists() {
                std::fs::remove_file(path).expect("a hook can be removed");
            }
        }
        self
    }

    /// Adds a commit on `HEAD` that changes `files`, with exactly these bytes as its message. Nothing cleans the message
    /// up, as nothing does on a forge.
    #[track_caller]
    pub fn commit_raw(&self, files: &[(&str, &str)], message: &[u8]) -> String {
        self.commit_of((AUTHOR.1, AUTHOR.1), files, message)
    }

    /// [`Repo::commit_raw`] with the addresses of the author and of the committer.
    #[track_caller]
    pub fn commit_of(
        &self,
        (author, committer): (&str, &str),
        files: &[(&str, &str)],
        message: &[u8],
    ) -> String {
        for (name, content) in files {
            self.write(name, content);
            self.git(&["add", "--", name]);
        }
        let tree = self.git(&["write-tree"]);
        let earlier: u64 = self
            .git(&["rev-list", "--count", "--all"])
            .parse()
            .expect("a number");
        let date = format!("{} +0000", FIRST_COMMIT + 60 * earlier);
        let mut command = self.env.command("git", &self.dir);
        command
            .args(["commit-tree", "-p", "HEAD", &tree])
            .env("GIT_AUTHOR_NAME", "Ada")
            .env("GIT_AUTHOR_EMAIL", author)
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_NAME", "Ada")
            .env("GIT_COMMITTER_EMAIL", committer)
            .env("GIT_COMMITTER_DATE", &date);
        let run = Started::new(command, message).wait();
        let id = run.ok().out().trim_end().to_string();
        self.git(&["update-ref", "HEAD", &id]);
        id
    }

    /// Puts records into the ledger as another clone would have written them.
    pub fn record(&self, records: &[(String, Vec<u8>)]) {
        self.store().add_records(records);
    }

    /// How many commits the ledger has.
    #[track_caller]
    pub fn ledger_commits(&self) -> usize {
        match self.store().ledger_head() {
            Some(_) => self.store().git(&["rev-list", LEDGER]).lines().count(),
            None => 0,
        }
    }

    /// Runs a query, and checks that it wrote nothing: not in the code repository, and not in the register.
    #[track_caller]
    pub fn ask(&self, args: &[&str]) -> Run {
        let register = || self.store().exists().then(|| self.store().whole_picture());
        let before = register();
        let run = self.register_watched(args);
        run.assert_no_panic();
        match (before, register()) {
            (Some(before), Some(after)) => {
                let lines = before.differences(&after);
                assert!(
                    lines.is_empty(),
                    "a query wrote in the register:\n{}\n{}",
                    lines.join("\n"),
                    run.describe()
                );
            }
            (None, None) => {}
            _ => panic!("a query made or removed the store\n{}", run.describe()),
        }
        run
    }

    /// [`Repo::ask`] with `--json` and status 0; the document has the shape of FORMATS §8.
    #[track_caller]
    pub fn ask_json(&self, args: &[&str]) -> Json {
        let run = self.ask(&with_json(args));
        shaped(args[0], run.ok())
    }

    /// What `resolve` answers, as lines (see [`resolved`]), one list for each commit. With `--write` it may write in the
    /// store; without it, it must not.
    #[track_caller]
    pub fn resolve(&self, args: &[&str]) -> Vec<Vec<String>> {
        let args = [&["resolve"], args].concat();
        let document = if args.contains(&"--write") {
            let run = self.register_watched(&with_json(&args));
            shaped("resolve", run.ok())
        } else {
            self.ask_json(&args)
        };
        document
            .at("commits")
            .items()
            .iter()
            .map(resolved)
            .collect()
    }

    /// The commits that one query says have these named sessions: `<commit> <key>…` for each commit of the answer.
    #[track_caller]
    pub fn named_by(&self, args: &[&str]) -> Vec<String> {
        let document = self.ask_json(args);
        let commits = document.at("commits").items().iter();
        commits
            .map(|commit| {
                let mut line = commit.at("id").text().to_string();
                for key in keys(commit.at("named")) {
                    line.push_str(&format!(" {key}"));
                }
                line
            })
            .collect()
    }
}

/// The arguments with `--json` behind the command, before a `--` that ends the options.
pub fn with_json<'a>(args: &[&'a str]) -> Vec<&'a str> {
    [&args[..1], &["--json"], &args[1..]].concat()
}

/// A Tombstone of a session, or of one of its snapshots (FORMATS §3.4).
pub fn tombstone(session: &str, snapshot: Option<&str>) -> (String, Vec<u8>) {
    let more = snapshot.map_or(String::new(), |id| format!(r#","snapshot":"{id}""#));
    let json = format!(r#"{{"t":"tombstone","v":1,"session":"{session}","at":{AT}{more}}}"#);
    record("tombstones", &session_id(session), &json)
}

/// A SessionEntry from its JSON (FORMATS §3.3).
pub fn session_record(session: &str, json: &str) -> (String, Vec<u8>) {
    record("sessions", &session_id(session), json)
}

/// A record of version 2 about a commit (`links`, `voids`) or a session (`sessions`, `tombstones`): of a newer format.
pub fn newer(class: &str, about: &str) -> (String, Vec<u8>) {
    let (kind, field) = match class {
        "links" => ("link", "commit"),
        "voids" => ("void", "commit"),
        "sessions" => ("session", "session"),
        "tombstones" => ("tombstone", "session"),
        _ => panic!("no such class: {class}"),
    };
    let key = match field {
        "session" => session_id(about),
        _ => about.to_string(),
    };
    let json = format!(r#"{{"t":"{kind}","v":2,"{field}":"{about}","what":"unknown"}}"#);
    record(class, &key, &json)
}

/// A `git` for one run that moves `refs/heads/main` to the next of `values` before each of its calls, and then is the
/// real one. Returns the `PATH` that has it first. The number of its calls is in `moving/calls` of the sandbox.
pub fn moving_git(sandbox: &Sandbox, repo: &Repo, values: &[String]) -> String {
    let caller = std::env::var_os("PATH").expect("the caller has a PATH");
    let own = sandbox.path("bin/git");
    let real = if own.is_file() {
        own
    } else {
        std::env::split_paths(&caller)
            .map(|dir| dir.join("git"))
            .find(|path| path.is_file())
            .expect("Git is on PATH")
    };
    let dir = sandbox.path("moving");
    std::fs::create_dir_all(&dir).expect("a directory");
    let calls = dir.join("calls");
    std::fs::write(&calls, "").expect("a file");
    let arms: String = values
        .iter()
        .enumerate()
        .map(|(n, id)| format!("{n}) to={id};;\n"))
        .collect();
    let body = format!(
        "echo x >>'{calls}'\nn=0\nwhile read -r _; do n=$((n+1)); done <'{calls}'\ncase $((n % {count})) in\n{arms}esac\n(unset GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_DIR; '{real}' --git-dir='{git}' update-ref refs/heads/main $to) </dev/null >/dev/null 2>&1\nexec '{real}' \"$@\"\n",
        calls = text(&calls),
        count = values.len(),
        real = text(&real),
        git = text(&repo.common_dir()),
    );
    script(&dir.join("git"), &body);
    let paths: Vec<PathBuf> = std::iter::once(dir)
        .chain(std::env::split_paths(&caller))
        .collect();
    let paths = std::env::join_paths(paths).expect("a PATH");
    paths.into_string().expect("a PATH in UTF-8")
}

/// An SSH key for signing: its private file, and its line for `gpg.ssh.allowedSignersFile`.
#[track_caller]
pub fn signing_key(sandbox: &Sandbox, name: &str) -> (PathBuf, String) {
    let path = sandbox.path(name);
    let mut command = sandbox.env.command("ssh-keygen", &sandbox.path("home"));
    command.args([
        "-q",
        "-t",
        "ed25519",
        "-N",
        "",
        "-C",
        name,
        "-f",
        text(&path),
    ]);
    Started::new(command, b"").wait().ok();
    let public = std::fs::read_to_string(path.with_extension("pub")).expect("the public key");
    (path, format!("* {public}"))
}

/// Makes the commit that a `sync` of another clone would have published: the tree of the local ledger, signed with `key`
/// or not at all. It lies in the store and has no ref.
#[track_caller]
pub fn published(repo: &Repo, key: Option<&Path>, parent: Option<&str>) -> String {
    let store = repo.store();
    let tree = store.git(&["rev-parse", &format!("{LEDGER}^{{tree}}")]);
    let mut command = repo.env.command("git", &repo.dir);
    command.args(["-c", "gpg.format=ssh", "commit-tree", "-m", "publish"]);
    if let Some(key) = key {
        command.arg(format!("-S{}", text(key)));
    }
    if let Some(parent) = parent {
        command.args(["-p", parent]);
    }
    command
        .arg(&tree)
        .env("GIT_OBJECT_DIRECTORY", store.path.join("objects"))
        .env(
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            repo.common_dir().join("objects"),
        );
    for who in ["AUTHOR", "COMMITTER"] {
        command
            .env(format!("GIT_{who}_NAME"), "gitregister")
            .env(format!("GIT_{who}_EMAIL"), "gitregister@localhost")
            .env(format!("GIT_{who}_DATE"), format!("{AT} +0000"));
    }
    let run = Started::new(command, b"").wait();
    run.ok().out().trim_end().to_string()
}

// ---------------------------------------------------------------------------------------------------- documents

/// The member `mark`, `session.key` and so on of an object, when it is there.
fn member<'a>(value: &'a Json, path: &str) -> Option<&'a Json> {
    path.split('.')
        .try_fold(value, |value, part| value.get(part))
}

/// The keys of an array of sessions.
pub fn keys(sessions: &Json) -> Vec<&str> {
    let sessions = sessions.items().iter();
    sessions.map(|one| one.at("key").text()).collect()
}

/// The IDs of the commits of a document.
pub fn ids(document: &Json) -> Vec<&str> {
    let commits = document.at("commits").items().iter();
    commits.map(|commit| commit.at("id").text()).collect()
}

/// True or false.
#[track_caller]
pub fn flag(value: &Json, path: &str) -> bool {
    match value.at(path) {
        Json::Bool(value) => *value,
        other => panic!("{path} is neither true nor false: {other:?}"),
    }
}

/// One commit of `resolve --json` as sorted lines: `named <key>`, `candidate <origin> <key>…`, `from <origin> <key>…`,
/// `write <evidence> <key> [<origin>]`, `leave <evidence> <key or -> [<origin>] (<reason>)`, `incomplete`.
pub fn resolved(commit: &Json) -> Vec<String> {
    let mut lines = Vec::new();
    for key in keys(commit.at("named")) {
        lines.push(format!("named {key}"));
    }
    for kind in ["candidates", "from"] {
        for source in commit.at(kind).items() {
            let mut line = format!(
                "{} {}",
                kind.trim_end_matches('s'),
                source.at("origin").text()
            );
            for key in keys(source.at("sessions")) {
                line.push_str(&format!(" {key}"));
            }
            lines.push(line);
        }
    }
    for (kind, word) in [("written", "write"), ("leftOut", "leave")] {
        for one in commit.at(kind).items() {
            let key = member(one, "session.key").map_or("-", Json::text);
            let mut line = format!("{word} {} {key}", one.at("evidence").text());
            if let Some(origin) = one.get("origin") {
                line.push_str(&format!(" {}", origin.text()));
            }
            if kind == "leftOut" {
                line.push_str(&format!(" ({})", one.at("reason").text()));
            }
            lines.push(line);
        }
    }
    if flag(commit, "mayBeIncomplete") {
        lines.push("incomplete".to_string());
    }
    lines.sort();
    lines
}

/// Whether one item of `failures` or `notChecked` has this reason and these members. A member is a path and a value:
/// `("session.key", "my-agent:run_1")`.
pub fn has_item(items: &Json, reason: &str, members: &[(&str, &str)]) -> bool {
    items.items().iter().any(|item| {
        item.at("reason").text() == reason
            && members
                .iter()
                .all(|(path, value)| member(item, path).is_some_and(|one| one.text() == *value))
    })
}

/// The document of a run, whose members are those that FORMATS §8 lists for `command`: none missing, none more, none
/// `null`. What a reader cannot see is escaped in it too.
#[track_caller]
pub fn shaped(command: &str, run: &Run) -> Json {
    run.is_safe_for_a_terminal();
    let document = run.json();
    let mut faults = Vec::new();
    no_nulls(&document, "the document", &mut faults);
    if document.keys() == ["error"] {
        return document;
    }
    let mut shape = Shape { faults };
    match command {
        "show" | "log" => {
            let more = if command == "log" { " hasMore" } else { "" };
            shape.members(
                &document,
                command,
                &format!("commits rangeIsCut mayBeIncomplete queueNotRead{more}"),
                "",
            );
            shape.commits(&document);
        }
        "blame" => shape.blame(&document),
        "resolve" => shape.resolve(&document),
        "check" => shape.check(&document),
        _ => panic!("no shape for {command}"),
    }
    assert!(
        shape.faults.is_empty(),
        "the document is not as FORMATS §8 says:\n{}\n{}",
        shape.faults.join("\n"),
        run.describe()
    );
    document
}

fn no_nulls(value: &Json, place: &str, faults: &mut Vec<String>) {
    match value {
        Json::Null => faults.push(format!("{place} is null")),
        Json::Array(items) => items.iter().for_each(|item| no_nulls(item, place, faults)),
        Json::Object(members) => members
            .iter()
            .for_each(|(name, value)| no_nulls(value, name, faults)),
        _ => {}
    }
}

/// Collects what is not as it should be.
struct Shape {
    faults: Vec<String>,
}

impl Shape {
    /// Checks the names of an object's members, given as words.
    fn members(&mut self, value: &Json, what: &str, required: &str, optional: &str) {
        let found = value.keys();
        for name in required.split_whitespace() {
            if !found.contains(&name) {
                self.faults.push(format!("{what} lacks {name}"));
            }
        }
        let known: Vec<&str> = required
            .split_whitespace()
            .chain(optional.split_whitespace())
            .collect();
        for name in found {
            if !known.contains(&name) {
                self.faults.push(format!("{what} has {name}"));
            }
        }
    }

    fn one_of(&mut self, value: &Json, what: &str, known: &[&str]) {
        if !known.contains(&value.text()) {
            self.faults.push(format!("{what} is {value:?}"));
        }
    }

    /// A session as `{key, id}`, with the ID that belongs to the key.
    fn session(&mut self, value: &Json, what: &str, more: &str) {
        self.members(value, what, &format!("key id{more}"), "");
        if value.at("id").text() != session_id(value.at("key").text()) {
            self.faults.push(format!("{what} has another ID"));
        }
    }

    fn commits(&mut self, document: &Json) {
        for commit in document.at("commits").items() {
            self.members(
                commit,
                "a commit",
                "id sessions named mayBeIncomplete",
                "subject subjectIsCut isHere",
            );
            for named in commit.at("named").items() {
                self.session(named, "a named session", " hasEntry");
            }
            for session in commit.at("sessions").items() {
                self.members(
                    session,
                    "a session",
                    "key id provider transcript diverged mayBeIncomplete links withdrawn withdrawals",
                    "startedAt endedAt tokens title steps parent withdrawnAt firstPrompt",
                );
                for link in session.at("links").items() {
                    self.members(link, "a link", "kind evidence at observations", "origin");
                }
            }
        }
    }

    fn blame(&mut self, document: &Json) {
        self.members(
            document,
            "blame",
            "path hunks commits historyIsCut mayBeIncomplete queueNotRead",
            "rev",
        );
        self.commits(document);
        let mut first: Vec<&str> = Vec::new();
        for hunk in document.at("hunks").items() {
            self.members(
                hunk,
                "a hunk",
                "start lines originalStart",
                "commit originalPath",
            );
            if let Some(commit) = hunk.get("commit").map(Json::text)
                && !first.contains(&commit)
            {
                first.push(commit);
            }
        }
        if first != ids(document) {
            self.faults
                .push("the commits are not those of the hunks, in their order".to_string());
        }
    }

    fn resolve(&mut self, document: &Json) {
        self.members(
            document,
            "resolve",
            "commits rangeIsCut isWritten candidatesNotSearched queueNotRead",
            "",
        );
        for commit in document.at("commits").items() {
            self.members(
                commit,
                "a commit",
                "id named candidates from written leftOut mayBeIncomplete",
                "subject subjectIsCut",
            );
            for named in commit.at("named").items() {
                self.session(named, "a named session", " hasEntry");
            }
            for source in [commit.at("candidates"), commit.at("from")] {
                for source in source.items() {
                    self.members(source, "an origin", "origin sessions", "");
                    for session in source.at("sessions").items() {
                        self.session(session, "a session of an origin", "");
                    }
                }
            }
            for (kind, required, optional) in [
                ("written", "session evidence", "origin"),
                ("leftOut", "evidence reason", "session origin"),
            ] {
                for one in commit.at(kind).items() {
                    self.members(one, kind, required, optional);
                    let evidence = one.at("evidence");
                    self.one_of(evidence, "evidence", &["trailer", "range", "patch-id"]);
                    // FORMATS §3.1: a trailer has no origin, the others have one.
                    if (evidence.text() == "trailer") == one.get("origin").is_some() {
                        self.faults.push(format!("the origin of {one:?}"));
                    }
                    if let Some(session) = one.get("session") {
                        self.session(session, kind, "");
                    }
                    if let Some(reason) = one.get("reason") {
                        self.one_of(
                            reason,
                            "a reason",
                            &[
                                "is the commit itself",
                                "withdrawn",
                                "already linked",
                                "already recorded",
                                "candidate not accepted",
                                "not stated",
                            ],
                        );
                    }
                }
            }
        }
    }

    fn check(&mut self, document: &Json) {
        self.members(
            document,
            "check",
            "result range policies queueNotRead",
            "error",
        );
        let results = ["holds", "violated", "not checked"];
        self.one_of(document.at("result"), "the result", &results);
        self.members(document.at("range"), "the range", "commits isCut", "");
        for policy in document.at("policies").items() {
            self.members(
                policy,
                "a policy",
                "policy result checked failures notChecked doesNotEstablish",
                "",
            );
            self.one_of(policy.at("result"), "the result of a policy", &results);
            let (failures, open): (&[&str], &[&str]) = match policy.at("policy").text() {
                "linked" => (
                    &["no link", "no link to the named session"],
                    &[
                        "range is cut",
                        "newer format",
                        "links not read",
                        "too many named sessions",
                        "queue not read",
                    ],
                ),
                "transcripts" => (
                    &[
                        "never captured",
                        "purged",
                        "scrubbed",
                        "damaged",
                        "no remote has it",
                    ],
                    &[
                        "not here",
                        "remote not reached",
                        "newer format",
                        "links not read",
                        "range is cut",
                        "queue not read",
                    ],
                ),
                "signed" => (
                    &["not signed", "not accepted"],
                    &["no remote ledger", "history not read", "cannot verify"],
                ),
                other => panic!("no such policy: {other}"),
            };
            for (kind, reasons) in [("failures", failures), ("notChecked", open)] {
                for item in policy.at(kind).items() {
                    self.members(
                        item,
                        kind,
                        "reason",
                        "commit session snapshot remote ledgerCommit mark",
                    );
                    self.one_of(item.at("reason"), "a reason", reasons);
                    if let Some(session) = item.get("session") {
                        self.session(session, kind, "");
                    }
                    if let Some(mark) = item.get("mark") {
                        self.one_of(mark, "a mark", &["named", "address"]);
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------- what the two test files of M5-6 share

pub const ONE: &str = "my-agent:run_1";

pub const TWO: &str = "my-agent:run_2";

pub const THREE: &str = "other-agent:run_3";

pub const MANUAL: &str = r#""kind":"manual","evidence":[]"#;

pub const TRAILER: &str = r#""kind":"derived","evidence":["trailer"]"#;

/// A repository with two commits and a register, in which nothing runs by itself.
pub fn quiet(sandbox: &Sandbox, name: &str) -> Repo {
    quiet_with(sandbox, name, Format::Sha1)
}

pub fn quiet_with(sandbox: &Sandbox, name: &str, format: Format) -> Repo {
    let repo = sandbox.repo_with(name, format);
    repo.init_without_hooks();
    repo
}

/// Records what a hook would have recorded for an agent's own commit.
pub fn agent_link(repo: &Repo, commit: &str, session: &str) {
    let provider = session.split(':').next().unwrap();
    let members = AGENT.replace("my-agent", provider);
    repo.record(&[link_record(commit, session, AT, &members)]);
}

/// A message whose last paragraph names the sessions.
pub fn naming(subject: &str, sessions: &[&str]) -> Vec<u8> {
    let lines: Vec<String> = sessions
        .iter()
        .map(|key| format!("Agent-Session: {key}\n"))
        .collect();
    format!("{subject}\n\n{}", lines.concat()).into_bytes()
}

/// Imports a transcript of `key` that worked in `repo`; `words` tell two states of one session apart.
pub fn capture(sandbox: &Sandbox, repo: &Repo, key: &str, words: &str) -> Transcript {
    let (provider, native) = key.split_once(':').unwrap();
    let transcript = Transcript::new(provider, native)
        .cwd(&repo.dir)
        .prompt(words)
        .response("All is done.");
    let file = transcript.save(&sandbox.path("t.jsonl"));
    repo.register(&["import", &file]).ok();
    transcript
}

/// The answer without the marks around option names and without line breaks, for sentences that a text may wrap.
pub fn plain(text: &str) -> String {
    let words = text.replace(['`', '\''], "");
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The commits that Git lists for a range.
pub fn rev_list(repo: &Repo, args: &[&str]) -> Vec<String> {
    let out = repo.git(&[&["rev-list"], args].concat());
    out.lines().map(str::to_string).collect()
}

/// A sandbox below another one for a second scene of the same test, with the same Git.
pub fn nested(outer: &Sandbox, _name: &str) -> Sandbox {
    let git = outer.path("bin/git");
    Sandbox::plain(git.is_file().then_some(git.as_path()))
}

/// Starts a branch at the tag `base` with one commit of its own, so that a change made there has another parent.
pub fn branch(repo: &Repo, name: &str) {
    repo.git(&["checkout", "-q", "-b", name, "base"]);
    let file = format!("{name}.own");
    repo.commit_raw(&[(&file, "own\n")], format!("Begin {name}\n").as_bytes());
}

/// The range that holds one commit.
pub fn only(commit: &str) -> String {
    format!("{commit}~1..{commit}")
}

/// Puts an event into the queue that the drain cannot handle, because a setting cannot be used (ARCHITECTURE §5.1). It is the
/// event of a commit in this worktree, so it may bring a link.
pub fn leave_the_queue_unread(repo: &Repo) {
    let events = repo.register_dir().join("events");
    std::fs::create_dir_all(&events).unwrap();
    let event = format!(
        r#"{{"at":{AT},"commit":"{}","markers":[],"t":"commit","v":1,"worktree":{}}}"#,
        repo.head(),
        crate::json::quote(text(&repo.dir))
    );
    std::fs::write(
        events.join(format!("{:020}-0000004242-000001", AT * 1_000_000_000)),
        event,
    )
    .unwrap();
    repo.git(&["config", "register.maxTranscriptBytes", "many"]);
}

/// What a forge made of the two commits of an agent, each fetched into the clone that has the register.
pub struct Lineage {
    pub repo: Repo,
    pub key: String,
    /// The agent's commits on `topic`.
    pub work: [String; 2],
    /// The first one, picked onto `main`.
    pub picked: String,
    /// Both, rebased onto `release`.
    pub rebased: [String; 2],
    /// The second one with a message that somebody typed anew.
    pub retold: String,
    /// Both in one commit, whose body has the messages of the two.
    pub squashed: String,
    /// Both in one commit, whose message names no session.
    pub bare_squash: String,
}

/// The message of a commit that an agent's address marks and that names no session.
pub const MARKED: &str = "Told anew\n\nCo-authored-by: Claude <noreply@anthropic.com>\n";

/// An agent works in a clone with the register and its hooks, and a second clone without either does what a forge does.
pub fn lineage(sandbox: &Sandbox) -> Lineage {
    std::fs::create_dir_all(sandbox.env.home().join(".claude")).unwrap();
    let repo = sandbox.repo("code");
    let remote = sandbox.bare("remote.git", Format::Sha1);
    repo.git(&["remote", "add", "origin", text(&remote.dir)]);
    repo.register(&["init"]).ok();
    repo.git(&["config", "register.trailer", "true"]);
    repo.git(&["checkout", "-q", "-b", "topic"]);
    next_second();
    let mut agent = Agent::new(sandbox, Program::ClaudeCode, &repo.dir, 1);
    agent.event("SessionStart");
    agent.prompt("Please add two parts");
    let work = ["part 1.txt", "part 2.txt"].map(|name| {
        agent.edit(&repo.dir.join(name), "new\n");
        repo.git(&["add", "--", name]);
        agent.commit(&repo, &format!("Add {name}"))
    });
    agent.end();
    repo.settle();
    let key = agent.key();
    let line = format!("Agent-Session: {key}");
    for commit in &work {
        let message = repo.git(&["log", "-1", "--format=%B", commit]);
        assert!(message.trim_end().ends_with(&line), "no trailer: {message}");
    }
    repo.git(&["push", "-q", "origin", "main", "topic"]);
    let forge = sandbox.clone_of(&remote, "forge", &[]);
    let git = |args: &[&str]| {
        forge.git_as(&[], args).ok();
        forge.head()
    };
    forge.write("main.txt", "somebody else\n");
    forge.git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "Work on main"]);
    let picked = git(&["cherry-pick", &work[0]]);
    git(&["checkout", "-q", "-b", "release", "main~2"]);
    forge.write("release.txt", "somebody else\n");
    forge.git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "Work on the release"]);
    git(&["checkout", "-q", "-b", "rebased", "origin/topic"]);
    let second = git(&["rebase", "-q", "release"]);
    let rebased = [forge.git(&["rev-parse", "HEAD~1"]), second];
    git(&["checkout", "-q", "-b", "retold", "release"]);
    git(&["cherry-pick", &work[1]]);
    let retold = git(&["commit", "-q", "--amend", "-m", MARKED]);
    let body = format!(
        "Squash (#7)\n\n* Add part 1\n\n{line}\n\n* Add part 2\n\n{line}\n\nReviewed by nobody\n"
    );
    let [squashed, bare_squash] =
        [("squashed", body.as_str()), ("bare-squash", MARKED)].map(|(name, message)| {
            git(&["checkout", "-q", "-b", name, "release"]);
            git(&["merge", "-q", "--squash", "origin/topic"]);
            // One more file, so that the two squashes are not copies of each other.
            forge.write(&format!("{name}.txt"), "somebody else\n");
            forge.git(&["add", "-A"]);
            git(&["commit", "-q", "-m", message])
        });
    forge.git(&["push", "-q", "--all", "origin"]);
    repo.git(&["fetch", "-q", "origin"]);
    Lineage {
        repo,
        key,
        work,
        picked,
        rebased,
        retold,
        squashed,
        bare_squash,
    }
}

impl Lineage {
    /// What `show` says of a commit: its links, and whether its message names the session without a link.
    #[track_caller]
    pub fn assert_shown(&self, commit: &str, links: &[String], is_named: bool) {
        assert_eq!(self.repo.links(commit), links, "{commit}");
        let named = if is_named {
            vec![self.key.as_str()]
        } else {
            vec![]
        };
        let range = only(commit);
        let is_kept = is_named || !links.is_empty();
        // That a query writes nothing is the matter of other tests, so there is no picture of the repository here.
        for (args, count) in [
            (&["show", commit][..], 1),
            (&["log", &range], 1),
            (&["log", &range, "--agent-only"], usize::from(is_kept)),
        ] {
            let run = self.repo.register(&with_json(args));
            let document = shaped(args[0], run.ok());
            let commits = document.at("commits").items();
            assert_eq!(commits.len(), count, "{args:?}");
            for one in commits {
                assert_eq!(one.at("id").text(), commit);
                assert_eq!(keys(one.at("named")), named, "{args:?}");
            }
        }
    }
}
