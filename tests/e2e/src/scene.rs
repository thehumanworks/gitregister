//! Clones that share a register through bare remotes, written from ARCHITECTURE §5.5 and FORMATS §8 before `share`, `fetch`
//! and `sync` existed. What a remote holds is always read with plain Git.
//!
//! What the specification left open at first, and what was decided (DECISIONS D50), is numbered in
//! `docs/plan/reports/M4-6a-e2e-sharing.md`; the comments here say "list <n>".

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::sandbox::LocalTransport;

use crate::json::quote;
use crate::transport::{LEDGER, script, url};
use crate::{
    Agent, Env, Format, Json, Program, Repo, Run, Sandbox, Started, Store, Transcript, fake,
    sha256, text,
};

/// How long a wait for something that another process does may take. Each wait ends as soon as it is there.
const PATIENCE: Duration = Duration::from_secs(60);

/// Two clones of one bare remote, which is `origin` in both. No command of gitregister has run in them.
pub struct Scene {
    pub sandbox: Sandbox,
    pub format: Format,
    pub remote: Repo,
    pub a: Repo,
    pub b: Repo,
}

impl Scene {
    pub fn new(git: Option<&Path>) -> Scene {
        Scene::with(git, Format::Sha1, "remote.git")
    }

    /// A scene with object names of `format`, whose remote is the directory `name`.
    pub fn with(git: Option<&Path>, format: Format, name: &str) -> Scene {
        let sandbox = Sandbox::with_git(git);
        let seed = sandbox.repo_with("seed", format);
        let remote = sandbox.bare(name, format);
        seed.git(&["push", "-q", text(&remote.dir), "main"]);
        let a = sandbox.clone_of(&remote, "a", &[]);
        let b = sandbox.clone_of(&remote, "b", &[]);
        Scene {
            sandbox,
            format,
            remote,
            a,
            b,
        }
    }

    /// What `origin` holds of the register.
    pub fn shared(&self) -> Store {
        Store::of_remote(&self.remote)
    }

    /// One more bare repository, empty, as the remote `name` of `repo`.
    pub fn add_remote(&self, repo: &Repo, name: &str) -> Repo {
        let remote = self.sandbox.bare(&format!("{name}.git"), self.format);
        repo.git(&["remote", "add", name, &url(&remote.dir)]);
        remote
    }

    /// Gives `origin` another URL in both clones.
    pub fn set_url(&self, url: &str) {
        for repo in [&self.a, &self.b] {
            repo.git(&["remote", "set-url", "origin", url]);
        }
    }

    /// Commits a new file on the branch that is checked out, without pushing it.
    #[track_caller]
    pub fn commit(&self, repo: &Repo, name: &str) -> String {
        repo.write(&format!("{name}.txt"), &format!("{name}\n"));
        repo.commit(&format!("Add {name}"))
    }

    /// Commits and pushes.
    #[track_caller]
    pub fn push_commit(&self, repo: &Repo, name: &str) -> String {
        let commit = self.commit(repo, name);
        repo.git(&["push", "-q", "origin", "HEAD"]);
        commit
    }

    /// Records a session with a transcript in `repo` and links it to `commit`.
    #[track_caller]
    pub fn linked(&self, repo: &Repo, name: &str, commit: &str) -> Session {
        let session = Session::new(&repo.dir, name);
        session.import(&self.sandbox, repo);
        session.link(repo, commit);
        session
    }
}

/// An invented session whose texts occur nowhere else, so that a test can look for them.
#[derive(Clone, Debug)]
pub struct Session {
    pub key: String,
    /// The first prompt, of which the title is made.
    pub title: String,
    /// A word of the second prompt.
    pub prompt: String,
    /// A word of the answer.
    pub answer: String,
    /// What redaction has to replace.
    pub secret: String,
    name: String,
    transcript: Transcript,
}

impl Session {
    /// A session that worked in `dir` only.
    pub fn new(dir: &Path, name: &str) -> Session {
        Self::with_provider(dir, "my-agent", name)
    }

    fn with_provider(dir: &Path, provider: &str, name: &str) -> Session {
        let seed = u64::from_str_radix(&sha256::hex(name.as_bytes())[..6], 16).expect("hex digits");
        let mark = |what: &str, n: u64| format!("{what}{}", fake::letters(seed * 4 + n, 16));
        let (title, prompt, answer) = (mark("title", 1), mark("prompt", 2), mark("answer", 3));
        let secret = fake::secrets(seed)
            .into_iter()
            .find(|fake| fake.kind == "github-token")
            .expect("a token");
        let transcript = Transcript::new(provider, name)
            .header("agent", "My Agent")
            .header("model", "m-1")
            .cwd(dir)
            .prompt(&title)
            .prompt(&format!("Now {prompt}"))
            .shell("env", &secret.shown)
            .edit(&dir.join("readme.txt"))
            .response(&format!("Done: {answer}"));
        Session {
            key: transcript.key(),
            title,
            prompt,
            answer,
            secret: secret.secret,
            name: name.to_string(),
            transcript,
        }
    }

    /// The same session after one more answer that says `word`.
    pub fn grown(&self, word: &str) -> Session {
        self.changed(|transcript| transcript.response(word))
    }

    /// The same session with a transcript that `change` made of this one.
    pub fn changed(&self, change: impl FnOnce(Transcript) -> Transcript) -> Session {
        Session {
            transcript: change(self.transcript.clone()),
            ..self.clone()
        }
    }

    /// Writes the transcript where the agent would, and gives back its path.
    fn save(&self, sandbox: &Sandbox) -> String {
        self.transcript.save(&self.file(sandbox))
    }

    #[track_caller]
    pub fn import(&self, sandbox: &Sandbox, repo: &Repo) {
        repo.register(&["import", &self.save(sandbox)]).ok();
    }

    /// The same session in two formats: generic for explicit import, native in the agent's folder for the drain (§5.3).
    pub fn for_queue(sandbox: &Sandbox, repo: &Repo) -> (Session, Agent) {
        let mut agent = Agent::past(sandbox, Program::ClaudeCode, &repo.dir, 1, 1_766_430_000);
        let session = Self::with_provider(&repo.dir, agent.program.provider(), &agent.native);
        agent.prompt(&session.title);
        agent.prompt(&session.prompt);
        let call = agent.open_call(&repo.dir, "env");
        agent.close_call(call, &session.secret);
        agent.response(&session.answer);
        (session, agent)
    }

    /// Leaves in the queue of `repo` what an agent's hook writes at the end of the session (FORMATS §6). No hook runs, so
    /// no drain in the background takes it. Gives back the file of the event.
    pub fn leave_event(&self, agent: &Agent, repo: &Repo) -> PathBuf {
        assert_eq!(self.key, agent.key());
        let event = format!(
            r#"{{"at":1766430000,"cwd":{},"native":"{}","phase":"end","provider":"{}","t":"session","transcript":{},"v":1}}"#,
            quote(text(&repo.dir)),
            agent.native,
            agent.program.provider(),
            quote(text(&agent.transcript)),
        );
        let events = repo.register_dir().join("events");
        std::fs::create_dir_all(&events).expect("a directory");
        let file = events.join("01766430000000000000-0000000001-000001");
        std::fs::write(&file, event).expect("a file");
        file
    }

    #[track_caller]
    pub fn link(&self, repo: &Repo, commit: &str) {
        repo.register(&["link", commit, &self.key]).ok();
    }

    /// The name of the session's ref, on a remote and in a store.
    pub fn name_of_ref(&self) -> String {
        let id = crate::session_id(&self.key);
        format!("refs/register/sessions/{}/{id}", &id[..2])
    }

    /// The store's ref for what a remote's ref of the session holds.
    pub fn name_at(&self, remote: &str) -> String {
        let at = format!("refs/register/remotes/{remote}/");
        self.name_of_ref().replacen("refs/register/", &at, 1)
    }

    /// The path of the transcript that the last [`Session::import`] wrote.
    pub fn file(&self, sandbox: &Sandbox) -> PathBuf {
        sandbox.path(&format!("{}.jsonl", self.name))
    }

    /// The session as a document names it: its key and its ID.
    pub fn named(&self) -> String {
        let id = crate::session_id(&self.key);
        format!(r#"{{"key":"{}","id":"{id}"}}"#, self.key)
    }

    /// Every text of the session that a person or the agent wrote.
    pub fn marks(&self) -> [&str; 4] {
        [&self.title, &self.prompt, &self.answer, &self.secret]
    }

    /// Checks that no text of the session is on a remote, and no ref of it.
    #[track_caller]
    pub fn is_not_on(&self, remote: &Store) {
        for mark in self.marks() {
            let places = remote.find(mark);
            assert!(places.is_empty(), "{mark} of {} is in {places:?}", self.key);
        }
        assert!(!remote.refs().contains_key(&self.name_of_ref()));
    }

    /// Checks that the session's transcript is on a remote, with its one snapshot and without the secret.
    #[track_caller]
    pub fn is_on(&self, remote: &Store) {
        let stored = remote.snapshot(&self.key).text();
        for mark in [&self.title, &self.prompt, &self.answer] {
            assert!(
                stored.contains(mark.as_str()),
                "no {mark} in the transcript of {}",
                self.key
            );
        }
        assert!(stored.contains("[REDACTED:github-token]"), "no marker");
        let places = remote.find(&self.secret);
        assert!(places.is_empty(), "the secret is in {places:?}");
    }
}

// --------------------------------------------------------------------------------------------------- running commands

/// Runs `gitregister` and checks that the code repository is the same afterwards but for `register.*` in its configuration
/// (REQ-STORE-004): files, times, objects, refs, index and every other setting.
#[track_caller]
pub fn quiet(repo: &Repo, args: &[&str]) -> Run {
    let before = repo.picture();
    let run = repo.register(args);
    let mut lines = before.differences(&repo.picture());
    let is_ours = |line: &String| {
        line.split_once(':')
            .is_some_and(|(_, rest)| rest.trim_start().starts_with("config register."))
    };
    if lines.iter().any(is_ours) {
        // The file that holds these settings has other bytes then, and its directory is not looked at.
        lines.retain(|line| !line.starts_with("changed: git config\n"));
    }
    lines.retain(|line| !is_ours(line));
    assert!(
        lines.is_empty(),
        "the code repository changed:\n{}\n{}",
        lines.join("\n"),
        run.describe()
    );
    // Otherwise a test that expects a refusal passes as long as the command does not exist.
    assert!(
        !["there is no command", "has no option"]
            .iter()
            .any(|words| run.all().contains(words)),
        "the command is missing\n{}",
        run.describe()
    );
    run.assert_no_panic();
    run
}

/// Runs a command that must be refused with status 2 and change nothing at all in the code repository.
#[track_caller]
pub fn refused(repo: &Repo, args: &[&str]) -> Run {
    let before = repo.picture();
    let run = quiet(repo, args);
    run.refused(2);
    before.assert_same(&repo.picture());
    run
}

/// Runs a command with `--json` and gives back its document. The status must be `status`.
#[track_caller]
pub fn document(repo: &Repo, args: &[&str], status: i32) -> Json {
    let run = quiet(repo, &[args, &["--json"]].concat());
    run.status(status);
    run.json()
}

/// What `fetch` or `sync` says about one remote.
#[track_caller]
pub fn about(document: &Json, remote: &str) -> Json {
    let all = document.at("remotes").items();
    all.iter()
        .find(|item| item.at("remote").text() == remote)
        .unwrap_or_else(|| panic!("nothing about {remote} in {document:?}"))
        .clone()
}

/// Runs `sync origin --json` and gives back what it says about `origin`.
#[track_caller]
pub fn sync(repo: &Repo, status: i32) -> Json {
    about(&document(repo, &["sync", "origin"], status), "origin")
}

/// Runs a `sync` that finishes with every remote, and checks the store afterwards.
#[track_caller]
pub fn sync_well(repo: &Repo) -> Json {
    let document = sync(repo, 0);
    repo.store().assert_sound();
    document
}

/// The sentence that says why a remote was not done. The document has an `error` as well, which names the remote (list
/// 12).
#[track_caller]
pub fn why(document: &Json, remote: &str) -> String {
    let error = about(document, remote).at("error").text().to_string();
    assert!(!error.is_empty(), "an empty sentence");
    let all = document.at("error").text();
    assert!(all.contains(remote), "{remote} is not named: {all}");
    error
}

/// Checks that a run in text form has lines about every remote of `all` on standard output, and on standard error one
/// sentence for each of `not_done` and none for another (list 13). Gives back standard error.
#[track_caller]
pub fn assert_said(run: &Run, all: &[&str], not_done: &[&str]) -> String {
    let (out, err) = (run.out(), run.err());
    for remote in all {
        assert!(out.contains(remote), "{remote}\n{}", run.describe());
        let sentences = err.lines().filter(|line| line.contains(remote)).count();
        let expected = usize::from(not_done.contains(remote));
        assert_eq!(sentences, expected, "{remote}\n{}", run.describe());
    }
    err
}

/// Enables sharing with `origin`.
#[track_caller]
pub fn share(repo: &Repo, level: &str) {
    quiet(repo, &["share", "origin", level]).ok();
}

/// A thing that a `sync` holds back.
pub enum Held<'a> {
    /// The link of a commit with a session.
    Link(&'a str, &'a Session),
    /// The entries, the tombstones and the content of a session together.
    Session(&'a Session),
}

/// Checks everything that a `sync` or a dry run in `repo` held back: one item and one reason for each thing, in the shapes
/// of FORMATS §8 (list 14 to 17). Each expected item has its reason, and its number of commits when the reason counts them.
#[track_caller]
pub fn assert_held(repo: &Repo, remote: &Json, expected: &[(Held, &str, Option<u64>)]) {
    let links = repo.store().records("links");
    let mut items: Vec<String> = expected
        .iter()
        .map(|(thing, why, count)| {
            let thing = match thing {
                Held::Link(commit, session) => {
                    let is_it = |link: &Json| {
                        link.at("commit").text() == *commit
                            && link.at("session").text() == session.key
                    };
                    let (path, _) = links
                        .iter()
                        .find(|(_, link)| is_it(link))
                        .expect("the link is in the store");
                    format!(r#""what":"record","record":"{path}""#)
                }
                Held::Session(session) => {
                    format!(r#""what":"session","session":{}"#, session.named())
                }
            };
            let count = count.map_or(String::new(), |count| format!(r#","count":{count}"#));
            let item = format!(r#"{{{thing},"why":"{why}"{count}}}"#);
            Json::parse(&item).expect("an item is JSON").canonical()
        })
        .collect();
    items.sort();
    assert_eq!(sorted(remote.at("held")), items);
}

/// Checks that no record was sent, or would be: the numbers are 0 and there is no path.
#[track_caller]
pub fn assert_no_records(remote: &Json) {
    let records = remote.at("records");
    for kind in ["links", "sessions", "voids", "tombstones", "newerFormat"] {
        assert_eq!(records.at(kind).number(), 0, "{kind}: {remote:?}");
    }
    assert!(records.at("paths").items().is_empty(), "{remote:?}");
}

/// The items of an array in their canonical form, in the order of their bytes.
pub fn sorted(items: &Json) -> Vec<String> {
    let mut items: Vec<String> = items.items().iter().map(Json::canonical).collect();
    items.sort();
    items
}

/// The commit and the session of every Link in a store or on a remote.
pub fn links(store: &Store) -> BTreeSet<(String, String)> {
    store
        .records("links")
        .iter()
        .map(|(_, link)| {
            let field = |key: &str| link.at(key).text().to_string();
            (field("commit"), field("session"))
        })
        .collect()
}

/// The pairs that [`links`] should give back.
pub fn pairs(expected: &[(&str, &Session)]) -> BTreeSet<(String, String)> {
    expected
        .iter()
        .map(|(commit, session)| (commit.to_string(), session.key.clone()))
        .collect()
}

/// The names of the refs under `refs/register/` of a remote.
pub fn shared_refs(remote: &Store) -> Vec<String> {
    remote
        .refs()
        .into_keys()
        .filter(|name| name.starts_with("refs/register/"))
        .collect()
}

/// A state file of a remote (ARCHITECTURE §4.5), when it is there.
pub fn state(repo: &Repo, remote: &str, name: &str) -> Option<Json> {
    let path = repo
        .register_dir()
        .join("state/remotes")
        .join(remote)
        .join(name);
    let text = std::fs::read_to_string(path).ok()?;
    Some(Json::parse(&text).expect("a state file is JSON"))
}

/// Every file of the register but the objects of its store, by path: the refs of the store, the state files, the log.
pub fn register_files(repo: &Repo) -> BTreeMap<PathBuf, Vec<u8>> {
    let objects = repo.store().path.join("objects");
    crate::store::files_below(&repo.register_dir())
        .into_iter()
        .filter(|path| !path.starts_with(&objects))
        .map(|path| {
            let bytes = std::fs::read(&path).expect("a file can be read");
            (path, bytes)
        })
        .collect()
}

/// The settings `register.*` of a repository, one `<name>=<value>` each, sorted.
pub fn settings(repo: &Repo) -> Vec<String> {
    let all = repo.git(&["config", "--local", "--list"]);
    let mut ours: Vec<String> = all
        .lines()
        .filter(|line| line.starts_with("register."))
        .map(str::to_string)
        .collect();
    ours.sort();
    ours
}

/// Waits until `is_there` says so. The wait is bounded, and `what` is said when it was in vain.
#[track_caller]
pub fn wait_until(what: &str, mut is_there: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_there() {
        assert!(start.elapsed() < PATIENCE, "waited in vain for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

// ------------------------------------------------------------------------------------------------------ the other end

/// Runs a shell script as `pre-receive` of a remote when a push names a ref that starts with `refs`, and lets every other
/// push through.
pub fn guard(remote: &Repo, refs: &str, body: &str) {
    script(
        &remote.dir.join("hooks/pre-receive"),
        &format!("refs=$(cat)\ncase \"$refs\" in *' {refs}'*) ;; *) exit 0 ;; esac\n{body}"),
    );
}

/// Makes a remote refuse every push of a ref that starts with `refs`. It says `words`, and each time adds a line to the
/// file that is given back.
pub fn refuse(remote: &Repo, refs: &str, words: &str) -> PathBuf {
    let log = remote.dir.join("refused.log");
    guard(
        remote,
        refs,
        &format!(
            "echo refused >> '{}'\necho '{words}' >&2\nexit 1\n",
            text(&log)
        ),
    );
    log
}

/// Takes the guard of a remote away.
pub fn let_in(remote: &Repo) {
    std::fs::remove_file(remote.dir.join("hooks/pre-receive")).expect("a hook");
}

/// The number of lines in a file, 0 when there is none.
pub fn lines(path: &Path) -> usize {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .count()
}

/// A remote that keeps the first push of a register ref waiting inside the push, after the pusher has looked.
pub struct Gate {
    dir: PathBuf,
}

impl Gate {
    pub fn new(sandbox: &Sandbox, remote: &Repo) -> Gate {
        let dir = sandbox.path("gate");
        std::fs::create_dir_all(&dir).expect("a directory");
        let at = text(&dir);
        // `mkdir` succeeds for one process only. The loop ends after a minute, should the test have died.
        guard(
            remote,
            "refs/register/",
            &format!(
                "mkdir '{at}/first' 2>/dev/null || exit 0\n: > '{at}/waits'\nn=0\n\
                 while [ ! -e '{at}/open' ] && [ $n -lt 1200 ]; do sleep 0.05; n=$((n+1)); done\n"
            ),
        );
        Gate { dir }
    }

    /// Waits until the first push is at the gate.
    #[track_caller]
    pub fn wait(&self) {
        wait_until("the first push", || self.dir.join("waits").exists());
    }

    pub fn open(&self) {
        std::fs::write(self.dir.join("open"), "").expect("a file");
    }
}

/// The lines of a script that start the command `$command` as a server does: with nothing of the caller's environment but
/// what the protocol passes on.
fn as_a_server(env: &Env) -> String {
    let command = env.command("env", Path::new("/"));
    let path = command
        .get_envs()
        .find(|(name, _)| *name == "PATH")
        .and_then(|(_, value)| value)
        .expect("a PATH")
        .to_string_lossy()
        .into_owned();
    format!(
        "exec env -i PATH='{path}' HOME=/nonexistent GIT_CONFIG_NOSYSTEM=1 \
         GIT_PROTOCOL=\"${{GIT_PROTOCOL:-}}\" sh -c \"$command\"\n"
    )
}

/// Puts a stand-in for `ssh` on the `PATH` of the sandbox. It runs the command of the remote on this machine with a clean
/// environment, whatever the host is called, and adds its arguments to the file that is given back.
pub fn ssh_stand_in(sandbox: &Sandbox) -> PathBuf {
    let log = sandbox.path("ssh.log");
    ssh_program(sandbox, &sandbox.env.bin().join("ssh"), &log);
    log
}

/// Writes the stand-in to `path`, with a log of its own.
pub fn ssh_program(sandbox: &Sandbox, path: &Path, log: &Path) {
    // A `shift 2` that fails must not begin the round again: each round takes an argument away or ends the script, and there
    // are never more than 50.
    let body = r#"n=0
while [ $# -gt 0 ]; do
  n=$((n+1)); [ $n -le 50 ] || exit 255
  case "$1" in
    -o|-p|-i|-l|-F) [ $# -ge 2 ] || exit 255; shift 2 ;;
    -*) shift ;;
    *) break ;;
  esac
done
[ $# -ge 2 ] || exit 255
shift
# The same program under its other name, so that the `git` of the sandbox answers.
command="git ${*#git-}"
"#;
    script(
        path,
        &format!(
            "echo \"$*\" >> '{}'\n{body}{}",
            text(log),
            as_a_server(&sandbox.env)
        ),
    );
    sandbox.env.installed(LocalTransport::Ssh);
}

/// The ssh URL of a repository on this machine, for the stand-in.
pub fn ssh_url(remote: &Repo) -> String {
    format!("ssh://git@git.example.com{}", text(&remote.dir))
}

/// The name and the password that [`login_transport`] wants.
pub const LOGIN: (&str, &str) = ("ada", "correct-horse");

/// Puts a transport `login::<path>` on the `PATH` of the sandbox. It asks `git credential fill` for a password, as the
/// program for https does, and serves nothing without the right one (list 33).
pub fn login_transport(sandbox: &Sandbox) {
    // The loop ends with its input, and after 50 lines in any case.
    let ask = r#"n=0
while [ $n -lt 50 ] && read -r line; do
  n=$((n+1))
  case "$line" in
    capabilities) printf 'connect\n\n' ;;
    'connect '*)
      login=$(printf 'protocol=https\nhost=git.example.com\n\n' | git credential fill) || exit 128
      case "$login" in *"password=$password"*) ;; *) echo 'the login is wrong' >&2; exit 128 ;; esac
      echo
      command="git ${line#connect git-} '$path'"
"#;
    script(
        &sandbox.env.bin().join("git-remote-login"),
        &format!(
            "path=$2\npassword='{}'\n{ask}      {}      ;;\n    *) exit 128 ;;\n  esac\ndone\n",
            LOGIN.1,
            as_a_server(&sandbox.env)
        ),
    );
    sandbox.env.installed(LocalTransport::Login);
}

/// Sets a credential helper in the configuration of `repo` alone. It knows the login and adds a line to the file that is
/// given back each time that it is asked.
pub fn credential_helper(sandbox: &Sandbox, repo: &Repo) -> PathBuf {
    let log = sandbox.path("credential.log");
    let program = sandbox.path("home/credential");
    script(
        &program,
        &format!(
            "cat >/dev/null\n[ \"$1\" = get ] || exit 0\necho asked >> '{}'\necho 'username={}'\necho 'password={}'\n",
            text(&log),
            LOGIN.0,
            LOGIN.1
        ),
    );
    repo.git(&["config", "credential.helper", text(&program)]);
    log
}

// --------------------------------------------------------------------------- scenarios that more than one URL goes through

/// Scenario 3: `ledger` sends the link and no text, `all` sends the transcript as well, redacted.
#[track_caller]
pub fn a_level_says_what_goes(scene: &Scene) {
    let (a, remote) = (&scene.a, scene.shared());
    let head = a.head();
    let session = scene.linked(a, "run_1", &head);

    share(a, "ledger");
    let sent = sync_well(a);
    assert_eq!(sent.at("fetched").text(), "no ledger", "{sent:?}");
    assert_eq!(sent.at("published").text(), "done", "{sent:?}");
    assert_eq!(sent.at("level").text(), "ledger");
    assert_eq!(sent.at("tries").number(), 1);
    assert_eq!(sent.at("headsNotHere").number(), 0);
    assert_eq!(sent.at("isShallow"), &Json::Bool(false));
    assert_eq!(sent.at("records.links").number(), 1);
    assert_eq!(sent.at("records.sessions").number(), 1);
    assert_eq!(sent.at("records.paths").items().len(), 2);
    assert!(sent.at("transcripts").items().is_empty(), "{sent:?}");
    assert_eq!(shared_refs(&remote), [LEDGER]);
    assert_eq!(links(&remote), pairs(&[(&head, &session)]));
    assert_eq!(remote.entries(&session.key).len(), 1);
    session.is_not_on(&remote);
    remote.assert_sound();

    share(a, "all");
    let sent = sync_well(a);
    assert_eq!(sent.at("published").text(), "done", "{sent:?}");
    assert_eq!(sent.at("level").text(), "all");
    assert_no_records(&sent);
    let transcripts = sent.at("transcripts").items();
    assert_eq!(transcripts.len(), 1, "{sent:?}");
    let local = a.store().snapshot(&session.key);
    let transcript = &transcripts[0];
    assert_eq!(transcript.at("session.key").text(), session.key);
    assert_eq!(transcript.at("snapshot").text(), local.id);
    let bytes = local.transcript.len() as u64;
    assert_eq!(transcript.at("bytes").number(), bytes);
    assert_eq!(
        transcript.at("redactions"),
        local.manifest.at("stats.redactions")
    );
    assert_eq!(
        shared_refs(&remote),
        [LEDGER.to_string(), session.name_of_ref()]
    );
    session.is_on(&remote);
    remote.assert_sound();

    let before = remote.refs();
    let again = sync_well(a);
    assert_eq!(again.at("fetched").text(), "unchanged");
    assert_eq!(again.at("published").text(), "nothing to send");
    assert_no_records(&again);
    assert_eq!(remote.refs(), before, "a repeat changed the remote");
}

/// Scenario 8: a clone reads what another one shared with `fetch` alone, and sends nothing.
#[track_caller]
pub fn a_second_clone_reads(scene: &Scene) {
    let (a, b, remote) = (&scene.a, &scene.b, scene.shared());
    let head = a.head();
    let session = scene.linked(a, "run_1", &head);
    share(a, "all");
    quiet(a, &["sync", "origin"]).ok();
    let before = remote.refs();

    let fetched = about(&document(b, &["fetch", "origin"], 0), "origin");
    assert_eq!(fetched.at("fetched").text(), "merged");
    assert_eq!(fetched.at("ledger").text(), before[LEDGER]);
    assert_eq!(fetched.at("arrived.links").number(), 1);
    assert_eq!(fetched.at("arrived.sessions").number(), 1);
    assert_eq!(settings(b), ["register.origin.fetch=true"]);
    assert_eq!(links(&b.store()), links(&remote));

    // The ledger came without the transcript.
    assert!(b.store().find(&session.prompt).is_empty());
    let shown = document(b, &["show", "HEAD"], 0);
    let shown = shown.at("commits.0.sessions.0");
    assert_eq!(shown.at("key").text(), session.key);
    assert_eq!(shown.at("links.0.kind").text(), "manual");
    assert_eq!(shown.at("transcript.state").text(), "not here");
    quiet(b, &["show", "HEAD"])
        .ok()
        .says(&session.key)
        .hides(&session.title);

    // Without a name: the remotes that were fetched before.
    let again = about(&document(b, &["fetch"], 0), "origin");
    assert_eq!(again.at("fetched").text(), "unchanged");
    b.store().assert_sound();

    // What this clone recorded stays here, also in a `sync`: it never ran `share`.
    let own = scene.linked(b, "run_2", &head);
    quiet(b, &["fetch", "origin"]).ok();
    let kept = sync_well(b);
    assert_eq!(kept.at("published").text(), "not shared");
    own.is_not_on(&remote);
    assert_eq!(remote.refs(), before, "the remote changed");
}

/// Starts `sync origin --json` and does not wait for it.
pub fn start_sync(repo: &Repo) -> Started {
    repo.start(&["sync", "origin", "--json"])
}
