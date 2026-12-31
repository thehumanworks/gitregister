//! What `purge` and `scrub` leave behind, what the background does after a push, and a signing key of a test's own:
//! helpers for `tests/deletion.rs` and `tests/reach.rs`, on top of the scenes of [`crate::scene`].

use std::path::PathBuf;

use crate::scene::{Scene, Session, document};
use crate::transport::url;
use crate::{Json, Repo, Store, fake, text};

/// Puts the content of a session that a remote holds into the store of `repo`, with plain Git: as the store's ref of
/// `origin`, where a transcript lies that was fetched to be read (ARCHITECTURE §5.5), and with `as_own` also as the
/// clone's own session ref, as if the clone had captured the same file. The store must be there.
#[track_caller]
pub fn bring(repo: &Repo, remote: &Repo, session: &Session, as_own: bool) {
    let name = session.name_of_ref();
    let url = url(&remote.dir);
    let kept = format!("+{name}:{}", session.name_at("origin"));
    let mut args = vec![
        "fetch",
        "-q",
        "--no-write-fetch-head",
        "--no-tags",
        &url,
        &kept,
    ];
    let own = format!("+{name}:{name}");
    if as_own {
        args.push(&own);
    }
    repo.store().git(&args);
}

/// Removes from a remote what no ref reaches, as a server does sooner or later. A deletion cannot do it from outside.
pub fn prune(remote: &Repo) {
    remote.git(&["gc", "-q", "--prune=now"]);
}

/// Checks that none of `words` is in any object or file of a store's register, or in any object of a remote.
#[track_caller]
pub fn assert_nowhere(words: &[&str], stores: &[&Store]) {
    for store in stores {
        for word in words {
            let places = store.find(word);
            assert!(places.is_empty(), "{word} is in {places:?}");
        }
    }
}

/// The refs of a store or a remote that belong to a session, its own and those that are kept for a remote.
pub fn refs_of(store: &Store, session: &Session) -> Vec<String> {
    let id = crate::session_id(&session.key);
    store
        .refs()
        .into_keys()
        .filter(|name| name.contains(&id))
        .collect()
}

/// The snapshots that the tombstones of a session name, sorted, with `whole session` for a purge.
pub fn tombstones(store: &Store, session: &Session) -> Vec<String> {
    let mut all: Vec<String> = store
        .records("tombstones")
        .iter()
        .filter(|(_, record)| record.at("session").text() == session.key)
        .map(|(_, record)| match record.get("snapshot") {
            Some(snapshot) => snapshot.text().to_string(),
            None => "whole session".to_string(),
        })
        .collect();
    all.sort();
    all
}

/// The file that says on which remotes a deletion is not finished (FORMATS §6).
pub fn unfinished(repo: &Repo, session: &Session) -> Option<Json> {
    let path = repo
        .register_dir()
        .join("state")
        .join("purging")
        .join(crate::session_id(&session.key));
    let text = std::fs::read_to_string(path).ok()?;
    Some(Json::parse(&text).expect("a state file is JSON"))
}

/// A session whose answer has a word that no rule of redaction knows, and that word.
pub fn with_codeword(scene: &Scene, repo: &Repo, name: &str) -> (Session, String) {
    let seed = u64::from_str_radix(&crate::sha256::hex(name.as_bytes())[..6], 16).expect("digits");
    let word = format!("velvet{}", fake::letters(seed + 7, 14));
    let session = Session::new(&repo.dir, name)
        .changed(|transcript| transcript.response(&format!("The codeword is {word}, he said")));
    session.import(&scene.sandbox, repo);
    (session, word)
}

/// Tells gitregister in `repo` that `word` is a secret (REQ-REDACT-003).
pub fn call_secret(repo: &Repo, word: &str) {
    repo.git(&["config", "--add", "register.redact.literal", word]);
}

/// What `status --json` says about a remote.
#[track_caller]
pub fn standing(repo: &Repo, remote: &str) -> Json {
    crate::scene::about(&document(repo, &["status"], 0), remote)
}

/// The lines of the log. Each run of the automatic sync adds one (ARCHITECTURE §4), and none has a word that was read from
/// anywhere: a time, an operation, a kind, and then numbers and IDs only (REQ-NFR-006).
#[track_caller]
pub fn log_lines(repo: &Repo) -> Vec<String> {
    let log = std::fs::read_to_string(repo.register_dir().join("log")).unwrap_or_default();
    let is_word = |word: &str| {
        let mut letters = word.chars();
        !word.is_empty() && letters.all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    };
    let is_value = |field: &str| {
        field.split_once('=').is_some_and(|(name, value)| {
            is_word(name) && !value.is_empty() && value.chars().all(|c| c.is_ascii_hexdigit())
        })
    };
    let check = |line: &str| {
        let fields: Vec<&str> = line.split(' ').collect();
        let good = fields.len() >= 3
            && fields[0].chars().all(|c| c.is_ascii_digit())
            && fields[1..3].iter().all(|field| is_word(field))
            && fields[3..].iter().all(|field| is_value(field));
        assert!(good, "not a line of the log: {line}");
        line.to_string()
    };
    log.lines().map(check).collect()
}

/// Pushes with plain Git, as the user does, and comes back when everything has ended that the push started, a process in the
/// background as well: each inherits a copy of the pipe that this function reads to its end. Gives back the status of the
/// push and what it printed.
#[track_caller]
pub fn push_to_the_end(repo: &Repo, args: &[&str]) -> (i32, String) {
    push_to_the_end_with(repo, args, &[])
}

/// [`push_to_the_end`] by a user who has more environment variables.
#[track_caller]
pub fn push_to_the_end_with(
    repo: &Repo,
    args: &[&str],
    variables: &[(&str, &str)],
) -> (i32, String) {
    let mut command = repo.env.command("sh", &repo.dir);
    command.envs(variables.iter().copied());
    let line = "git push -q \"$@\" 2>&1 9>&1; echo \"status $?\"";
    command.args(["-c", line, "sh"]).args(args);
    let run = crate::Started::new(command, b"").wait();
    let all = run.ok().out();
    let (printed, status) = all.rsplit_once("status ").expect("a status");
    (
        status.trim().parse().expect("a number"),
        printed.to_string(),
    )
}

/// A key for signing that the test made, in the format of ssh.
pub struct Signer {
    key: PathBuf,
    allowed: PathBuf,
}

impl Signer {
    /// Makes a key without a passphrase, and a file that allows it to sign for `principal`.
    #[track_caller]
    pub fn new(scene: &Scene, name: &str) -> Signer {
        let key = scene.sandbox.path(&format!("home/{name}"));
        let mut command = scene.sandbox.env.command("ssh-keygen", &scene.a.dir);
        command.args([
            "-q",
            "-t",
            "ed25519",
            "-N",
            "",
            "-C",
            name,
            "-f",
            text(&key),
        ]);
        crate::Started::new(command, b"").wait().ok();
        let public = std::fs::read_to_string(key.with_extension("pub")).expect("a public key");
        let allowed = scene.sandbox.path(&format!("home/{name}.allowed"));
        std::fs::write(&allowed, format!("{name}@example.com {public}")).expect("a file");
        Signer { key, allowed }
    }

    /// Configures `repo` as its user does who signs with this key, without asking for signatures yet.
    pub fn set(&self, repo: &Repo) {
        repo.git(&["config", "gpg.format", "ssh"]);
        repo.git(&["config", "user.signingkey", text(&self.key)]);
        repo.git(&["config", "gpg.ssh.allowedSignersFile", text(&self.allowed)]);
    }

    /// Whether Git takes the signature of a commit in `repository` for one of this key.
    pub fn signed(&self, repository: &Repo, commit: &str) -> bool {
        let allowed = format!("gpg.ssh.allowedSignersFile={}", text(&self.allowed));
        let args = [
            "-c",
            "gpg.format=ssh",
            "-c",
            &allowed,
            "verify-commit",
            commit,
        ];
        repository.git_run(&args).status == Some(0)
    }
}

/// Whether a commit carries any signature.
pub fn has_signature(store: &Store, commit: &str) -> bool {
    store
        .git(&["cat-file", "commit", commit])
        .lines()
        .take_while(|line| !line.is_empty())
        .any(|line| line.starts_with("gpgsig"))
}

/// Makes `repo` sign through a program that adds a line to the file that is given back each time that it is started. It
/// signs as `ssh-keygen` does, or it fails.
pub fn signing_program(scene: &Scene, repo: &Repo, works: bool) -> PathBuf {
    let log = scene.sandbox.path("signer.log");
    let program = scene.sandbox.path("home/signing-program");
    let end = if works {
        "exec ssh-keygen \"$@\"\n"
    } else {
        "exit 1\n"
    };
    crate::transport::script(&program, &format!("echo asked >> '{}'\n{end}", text(&log)));
    repo.git(&["config", "gpg.ssh.program", text(&program)]);
    log
}

/// Sets a credential helper in `repo` that knows the login of [`crate::scene::login_transport`] once, as a person who types
/// it at a push and is gone afterwards. Each time that it is asked it adds the values of `GIT_TERMINAL_PROMPT` and
/// `GCM_INTERACTIVE` to the file that is given back.
pub fn login_once(scene: &Scene, repo: &Repo) -> PathBuf {
    let log = scene.sandbox.path("asked.log");
    let program = scene.sandbox.path("home/once");
    let known = scene.sandbox.file("home/known", "");
    let (name, password) = crate::scene::LOGIN;
    crate::transport::script(
        &program,
        &format!(
            "cat >/dev/null\n[ \"$1\" = get ] || exit 0\necho \"prompt=${{GIT_TERMINAL_PROMPT:-}} manager=${{GCM_INTERACTIVE:-}}\" >> '{}'\n\
             rm '{known}' 2>/dev/null || exit 0\necho 'username={name}'\necho 'password={password}'\n",
            text(&log)
        ),
    );
    repo.git(&["config", "credential.helper", text(&program)]);
    log
}

/// A program that answers what Git asks for the login of [`crate::scene::login_transport`], as the window of a desktop does
/// where somebody types. Each time that it is started it adds a line to the file that is given back second.
pub fn password_window(scene: &Scene) -> (PathBuf, PathBuf) {
    let log = scene.sandbox.path("window.log");
    let program = scene.sandbox.path("home/window");
    let (name, password) = crate::scene::LOGIN;
    crate::transport::script(
        &program,
        &format!(
            "echo asked >> '{}'\ncase \"$1\" in Username*) echo '{name}' ;; *) echo '{password}' ;; esac\n",
            text(&log)
        ),
    );
    (program, log)
}
