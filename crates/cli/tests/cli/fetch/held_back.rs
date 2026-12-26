//! Words of Git and of a remote that are held back, because a URL of the remote has a password or a name that is not plain
//! (ARCHITECTURE section 5.5). A search for a secret in them finds only the forms that somebody thought of.

use std::path::Path;

use register_host::{Mode, RealHost};

use super::words::script;
use super::*;
use crate::processes::gits;
use crate::random::{Rng, check};
use crate::support::{plain_env, put_program};

/// In everything that the stand-in for the connection says.
const SAID: &str = "sTaNdIn";

/// A repository whose remote is asked through a stand-in, which answers a number of times and then fails.
struct Asked {
    pair: Pair,
    program: String,
    git: std::path::PathBuf,
}

/// What came of two runs: the text form, standard error, the document, its standard error, and every file under the register.
struct Told {
    texts: Vec<String>,
    files: Vec<String>,
}

impl Asked {
    /// It says whom it was to connect to and what for: as it was given it, and as OpenSSH does it, the host alone, in lower
    /// case and cut after 100 bytes. Then it repeats its arguments.
    fn new(git: &Path, answers: usize) -> Asked {
        let pair = Pair::new("sha1");
        pair.share(None, &[link(1, 1, 0)]);
        let body = format!(
            r#"echo run >> "$0.runs"
if [ $(wc -l < "$0.runs") -le {answers} ]; then exec git upload-pack '{remote}'; fi
for arg; do whom=$last; last=$arg; done
host=$(printf %s "${{whom##*@}}" | tr A-Z a-z | cut -c1-100)
echo "{SAID}: Could not resolve hostname $host: nodename nor servname provided" >&2
echo "{SAID}: $whom: Permission denied (publickey)." >&2
echo "{SAID}: $last: is no repository" >&2
printf '{SAID} %s\n' "$@" >&2
exit 255
"#,
            remote = pair.remote,
        );
        let program = script(&pair, "connect", &body);
        crate::git(&pair.here.code, &["config", "core.sshCommand", &program]);
        crate::git(&pair.here.code, &["config", "ssh.variant", "ssh"]);
        let git = git.to_path_buf();
        Asked { pair, program, git }
    }

    fn machine(&self) -> RealHost {
        let code = &self.pair.here.code;
        let mut env = plain_env(&crate::home_of(code));
        let path = std::env::var("PATH").unwrap();
        let bin = self.git.parent().unwrap().display();
        env.push(("PATH".into(), format!("{bin}:{path}").into()));
        RealHost::new(code.into(), env, "/bin/sh".into(), Mode::Foreground)
    }

    /// Fetches in both forms.
    fn fetch(&self) -> Told {
        let mut texts = Vec::new();
        for arguments in [&["fetch", "origin"][..], &["fetch", "origin", "--json"]] {
            let _ = fs::remove_file(format!("{}.runs", self.program));
            let ran = run_on(arguments, self.machine());
            assert_eq!(ran.status, 2, "{}{}", ran.out, ran.err);
            texts.extend([ran.out, ran.err]);
        }
        let files = crate::everything(&self.pair.here.register());
        let files = files
            .into_iter()
            .map(|(path, bytes)| format!("{}: {}", path.display(), String::from_utf8_lossy(&bytes)))
            .collect();
        Told { texts, files }
    }

    fn to(&self, url: &str) -> Told {
        let set = ["config", "remote.origin.url", url];
        crate::git(&self.pair.here.code, &set);
        self.fetch()
    }
}

impl Told {
    /// Checks that nothing that Git or the stand-in said is anywhere, and none of these. The command says so itself.
    fn has_none_of(&self, secrets: &[&str]) {
        let [out, err, json, _] = &self.texts[..] else {
            panic!("two runs");
        };
        for text in self.texts.iter().chain(&self.files) {
            let low = text.to_lowercase();
            for private in secrets.iter().chain(&[SAID, "fatal: ", "publickey"]) {
                assert!(!low.contains(&private.to_lowercase()), "{private}: {text}");
            }
        }
        assert!(!out.contains("Git: "), "{out}");
        for text in [err, json] {
            assert_eq!(text.matches(HELD).count(), 1 + usize::from(text == json));
            assert!(text.contains(SHOWS), "{text}");
        }
    }
}

const HELD: &str =
    " and its words are held back, because a URL of this remote may hold a password.";
const SHOWS: &str = "'git ls-remote origin' shows them.";

// REQ-PRIV-001, REQ-NFR-006: the forms that the fourth audit found, and those of the audits before it.
#[test]
fn words_about_a_url_with_a_password_are_held_back() {
    let long = "Zq7".repeat(32);
    let longer = "Kw9".repeat(47);
    let urls = [
        // Git gives the program `me@example.com:<password up to the slash>`, and ssh takes what is behind the last `@`.
        format!("ssh://me%40example.com:{long}%2Fxyzzy1@host.example/x"),
        format!("ssh://me%40example.com:{longer}%2Fxyzzy1@host.example/x"),
        format!("ssh://me@example.com:{long}%2Fxyzzy1@host.example/x"),
        // A shell quotes these, and a remote can say the command again.
        "me@example.com:Zq7Zq7!xyzzy1@host.example/x".to_string(),
        "me@example.com:Zq7Zq7'xyzzy1@host.example/x".to_string(),
        "ssh://ada:Zq7Zq7%C3%BCxyzzy1%2Fr@host.example/x".to_string(),
        // A host in brackets without a name.
        "[host.example:22]:Zq7Zq7xyzzy1@other.example/x".to_string(),
        "ssh://ada:Zq7Zq7xyzzy1@host.example/x".to_string(),
        "ssh://ada:Zq7Zq7xyzzy1%40host.example/x".to_string(),
        "ada:Zq7Zq7/xyzzy1@host.example:x".to_string(),
        "ada:Zq7Zq7xyzzy1@host.example/x".to_string(),
        // Git itself prints these, and no program is started.
        "git://ada:Zq7Zq7%2Fxyzzy1@127.0.0.1:1/x".to_string(),
        "ada:Zq7Zq7://xyzzy1@host.example:x".to_string(),
        // `share` hides what can be a password or a token in these too: the host was forgotten, the `@` is encoded twice, and
        // what follows a `?` (fifth audit of M4-2b).
        "ssh://ada:Zq7Zq7xyzzy1/x".to_string(),
        "ssh://ada:Zq7Zq7xyzzy1%2540host.example/x".to_string(),
        "ssh://host.example/x?token=Zq7Zq7xyzzy1".to_string(),
        "ssh://git@host.example/x#Zq7Zq7xyzzy1".to_string(),
    ];
    for git in gits() {
        let asked = Asked::new(&git, 0);
        for url in &urls {
            let told = asked.to(url);
            told.has_none_of(&["Zq7Zq7", "Kw9Kw9", "xyzzy1"]);
            assert!(told.texts[0].starts_with("origin  unreachable\n"));
            assert!(told.texts[1].contains("Git failed with status 128,"));
        }
        // The look has an answer and the fetch has none.
        let asked = Asked::new(&git, 1);
        for url in &urls {
            let told = asked.to(url);
            told.has_none_of(&["Zq7Zq7", "Kw9Kw9", "xyzzy1"]);
        }
    }
}

// REQ-PRIV-001, REQ-SYNC-005: the file `error` has the sentence and no more of what was said.
#[test]
fn what_is_remembered_says_that_words_were_held_back() {
    for git in gits() {
        let asked = Asked::new(&git, 1);
        // Every run but the second has an answer.
        let content = fs::read_to_string(&asked.program).unwrap();
        let content = content.replacen("-le 1", "-ne 2", 1);
        put_program(&asked.program, content, 0o755);
        let told = asked.to("ssh://ada:Zq7Zq7%2Fxyzzy1@host.example/x");
        told.has_none_of(&["Zq7Zq7", "xyzzy1", "ada"]);
        assert!(told.texts[0].starts_with("origin  incomplete\n"));
        let bytes = fs::read(asked.pair.error_path()).unwrap();
        let Ok(Parsed::Known(error)) = RemoteError::parse(&bytes) else {
            panic!("not an error");
        };
        let sentence = format!("Git failed with status 128,{HELD} {SHOWS}");
        assert_eq!(error.words(), Some(sentence.as_str()));
        // It is a part of what the command says, once.
        assert!(told.texts[1].ends_with(&format!("{sentence}\n")));
    }
}

// REQ-PRIV-001: the URL that the configuration has counts, and the one that Git makes of it.
#[test]
fn a_password_of_a_rewritten_url_counts_too() {
    for git in gits() {
        a_password_of_a_rewritten_url_counts(&git);
    }
}

fn a_password_of_a_rewritten_url_counts(git: &Path) {
    let asked = Asked::new(git, 0);
    let code = &asked.pair.here.code;
    let base = "url.ssh://ada:Zq7Zq7xyzzy1@host.example/.insteadOf";
    crate::git(code, &["config", base, "short:"]);
    asked.to("short:x").has_none_of(&["Zq7Zq7", "xyzzy1"]);
    crate::git(code, &["config", "--unset", base]);
    let away = "url.ssh://host.example/.insteadOf";
    let start = "https://ada:Zq7Zq7xyzzy1@old.example/";
    crate::git(code, &["config", away, start]);
    let told = asked.to(&format!("{start}x"));
    told.has_none_of(&["Zq7Zq7", "xyzzy1"]);
    // Also one that only a push goes to.
    let push = "https://ada:Zq7Zq7xyzzy1@push.example/x";
    crate::git(code, &["config", "remote.origin.pushurl", push]);
    asked
        .to("ssh://git@host.example/x")
        .has_none_of(&["Zq7Zq7", "xyzzy1"]);
    crate::git(code, &["config", "--unset", "remote.origin.pushurl"]);
    let told = asked.to("ssh://git@host.example/x");
    assert!(told.texts[0].contains(SAID), "{}", told.texts[0]);
    // And one that Git makes only for a push.
    let base = "url.https://ada:Zq7Zq7xyzzy1@push.example/.pushInsteadOf";
    crate::git(code, &["config", base, "ssh://git@host.example/"]);
    asked
        .to("ssh://git@host.example/x")
        .has_none_of(&["Zq7Zq7", "xyzzy1"]);
}

/// The URL of a remote with a password or with a name that is not plain, each part of which is marked.
fn any_url(rng: &mut Rng, size: usize) -> String {
    let odd = [
        "!", "'", "\"", "\\", "$", "*", "~", " ", "\t", "\u{1}", "\u{fc}", "%2F", "%2f", "%40",
        "%3A", "%01", "%C3%BC", "%ff", "%", "+", "&", ";", "(", "=", "@", ":", "/", "?", "#", "[",
        "]", ".", "-", "_",
    ];
    let mut secret = |least: usize| -> String {
        let pieces = least + rng.below(size);
        (0..pieces)
            .map(|_| match rng.below(3) {
                0 => rng.pick(&odd).to_string(),
                1 => "Zq7Zq7".repeat(1 + rng.below(20)),
                _ => "Zq7Zq7".to_string(),
            })
            .collect()
    };
    let (name, password) = (secret(0), secret(1));
    let person = ["ada", "me@example.com", "me%40example.com", name.as_str()];
    let person = *rng.pick(&person);
    let user = match rng.below(4) {
        // A name alone, with something in it that no plain one has.
        0 => format!("{name}%2FZq7Zq7"),
        _ => format!("{person}:{password}Zq7Zq7"),
    };
    let host = *rng.pick(&["host.example", "[::1]", "[host.example:22]"]);
    match rng.below(6) {
        0 => format!("{user}@{host}/x"),
        1 => format!("[{user}@host.example:22]:x"),
        2 => format!("[host.example:22]:{password}@other.example/x"),
        3 => format!("git+ssh://{user}@{host}/x"),
        _ => format!("ssh://{user}@{host}/x"),
    }
}

// REQ-PRIV-001, REQ-NFR-006: whatever the URL is and whatever is said about it, nothing of that reaches an output or a file.
#[test]
fn nothing_that_is_said_about_such_a_url_reaches_anybody() {
    for git in gits() {
        let asked = [0, 1].map(|answers| Asked::new(&git, answers));
        check(25, 8, any_url, |url| {
            for asked in &asked {
                asked.to(url).has_none_of(&["Zq7Zq7"]);
            }
            true
        });
    }
}

// REQ-NFR-006, REQ-SYNC-005: for a remote whose URL has a plain name or none, what Git says is passed on.
#[test]
fn words_about_a_plain_url_are_passed_on() {
    let token = "TOKENofFORTYbytes0123456789abcdefghijklm";
    let of_token = format!("{token}@host.example:org/repo");
    let long = "Abcdefghi_".repeat(14);
    let of_long = format!("ssh://{long}@host.example/x");
    let rows = [
        (
            "git@github.com:org/repo",
            "git@github.com: Permission denied",
        ),
        (
            "acmecorp@ssh.dev.azure.com:v3/acmecorp/project/app",
            "acmecorp@ssh.dev.azure.com: Permission denied",
        ),
        (
            "ssh://account-name@bitbucket.org/account-name/repository.git",
            "account-name@bitbucket.org: Permission denied",
        ),
        ("host.example:org/repo", "host.example: Permission denied"),
        (of_token.as_str(), " host.example: Permission denied"),
        (of_long.as_str(), " host.example: Permission denied"),
    ];
    for git in gits() {
        let asked = Asked::new(&git, 0);
        for (url, says) in rows {
            let Told { texts, files } = asked.to(url);
            let out = &texts[0];
            assert!(out.contains(&format!("  Git: {SAID}:")), "{out}");
            assert!(out.contains(says), "{url}: {out}");
            assert!(!texts[1].contains("held back"), "{}", texts[1]);
            for text in texts.iter().chain(&files) {
                let low = text.to_lowercase();
                assert!(!low.contains(&token[..12].to_lowercase()), "{text}");
                assert!(!low.contains(&long[..100].to_lowercase()), "{text}");
            }
        }
    }
}
