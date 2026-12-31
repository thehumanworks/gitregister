//! What `scan` looks at: how far back, which files, which commits.

mod captured;
mod decided;
mod excluded;
mod files;
mod measure;
mod output;
mod rebased;
mod reflog;
mod refused;
mod since;
mod steps;
mod traces;
mod world;

use std::fs::File;
use std::time::{Duration, SystemTime};

use register_cli::scan::{bound, is_strict};
use register_core::ids::{CommitId, Time};
use register_core::json::Json;
use register_core::scan::Bound;

use crate::disturbed::Disturbed;
use crate::drain::commits::BEGIN;
use crate::drain::{CLAUDE, CLAUDE_ID, CODEX_ID};
use crate::{Fixture, Ran, git, real, run_on, write};

/// When the scans of the tests run, in seconds since 1970: a day after all that the fixtures tell of.
pub const SCANNED: u64 = BEGIN + 100_000;

/// How the files of a Codex thread of the fixtures are named.
pub fn rollout(id: &str) -> String {
    format!("c/2026/11/03/rollout-2026-11-03T08-00-00-{id}.jsonl")
}

impl Fixture {
    /// The directory in which Claude Code keeps the sessions of a directory.
    pub fn project(&self, of: &str) -> String {
        let to_dash = |one: char| match one.is_ascii_alphanumeric() {
            true => one,
            false => '-',
        };
        of.chars().map(to_dash).collect()
    }

    /// Writes a file of [`Fixture::of_agent`] that was changed last at this second.
    pub fn place_at(&self, name: &str, seconds: u64, content: impl AsRef<[u8]>) -> String {
        let path = self.of_agent(name);
        write(&path, content.as_ref());
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(BEGIN + seconds);
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(time).unwrap();
        path
    }

    /// Writes the transcript of the session of Claude Code where that keeps it.
    pub fn place_claude(&self, content: impl AsRef<[u8]>) -> String {
        let name = format!("p/../{}/{CLAUDE_ID}.jsonl", self.project(&self.code));
        let path = self.place_at(&name, 700, content);
        path.replace("/p/../", "/")
    }

    /// The same for Codex.
    pub fn place_codex(&self, content: impl AsRef<[u8]>) -> String {
        self.place_at(&rollout(CODEX_ID), 700, content)
    }

    /// Notes that `init` ran at this second.
    pub fn begun_at(&self, seconds: u64) {
        let file = format!("{}/state/since", self.register());
        let since = format!("{{\"at\":{},\"t\":\"since\",\"v\":1}}", BEGIN + seconds);
        write(&file, since.as_bytes());
    }

    /// A machine that can scan, long after all that the fixtures tell of.
    pub fn scanner(&self) -> Disturbed {
        let mut machine = Disturbed::new(&self.code);
        machine.now = SCANNED * 1_000_000_000;
        machine.drains = true;
        machine
    }

    /// Runs `scan` with these arguments, which has nothing to complain of.
    pub fn scan(&self, arguments: &[&str]) -> Ran {
        let ran = run_on(&[&["scan"], arguments].concat(), &mut self.scanner());
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        ran
    }

    /// The document of a scan.
    pub fn scanned(&self, arguments: &[&str]) -> Json {
        self.scan(&[arguments, &["--json"]].concat()).json()
    }
}

/// Runs Git in a worktree at a second, with a clock that stands.
pub fn git_at(worktree: &str, seconds: u64, arguments: &[&str]) {
    let date = format!("{} +0000", BEGIN + seconds);
    let output = std::process::Command::new("git")
        .args(["-c", "user.name=x", "-c", "user.email=x@localhost"])
        .args(arguments)
        .current_dir(worktree)
        .env_clear()
        .envs([crate::support::ceiling()])
        .env("PATH", crate::binary::path())
        .env("HOME", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_EDITOR", "true")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .output()
        .unwrap();
    assert!(output.status.success(), "{arguments:?}: {output:?}");
}

/// The commit that is checked out.
pub fn head(worktree: &str) -> CommitId {
    CommitId::new(git(worktree, &["rev-parse", "HEAD"]).trim_end()).unwrap()
}

/// The transcript of Claude Code with a commit in it, whose ID it shows as that of the fixture for Codex does.
pub fn claude_commits() -> String {
    let text = CLAUDE.replace("cp notes.txt plan.txt && rm draft.txt", "git commit -qm x");
    text.replace("\"copied\"", "\"[main 3f78685] x\"")
}

/// The number at this path of a document.
pub fn number(document: &Json, path: &str) -> u64 {
    let step = |of: &Json, name: &str| of.get(name).unwrap_or_else(|| panic!("no {path}")).clone();
    let found = path
        .split('.')
        .fold(document.clone(), |of, name| step(&of, name));
    found.as_u64().unwrap()
}

// REQ-CAPTURE-007 (ARCHITECTURE section 5.10): what the user says counts, and else the first `init`. When nobody knows that, the
// words name the three forms.
#[test]
fn the_bound_is_what_the_user_says_or_the_first_init() {
    let fixture = Fixture::with_store("sha1");
    let layout = fixture.layout();
    let of = |asked| bound(&mut real(&fixture.code), &layout, asked);
    let from = |at| Ok(Bound::From(Time::new(at).unwrap()));
    let names_the_forms = |found: Result<Bound, String>| {
        let words = found.unwrap_err();
        assert!(words.ends_with("or the word all."), "{words}");
        for form in ["--since", " 2026-12-01 ", " 2026-12-01T09:30:00+01:00,"] {
            assert!(words.contains(form), "{words}");
        }
        words
    };
    let of_nobody = names_the_forms(of(None));
    assert!(of_nobody.contains("it is not known when"), "{of_nobody}");

    let file = format!("{}/state/since", fixture.register());
    write(&file, br#"{"at":1790000000,"t":"since","v":1}"#);
    assert_eq!(of(None), from(1_790_000_000));
    assert_eq!(of(Some("2026-12-01")), from(1_796_083_200));
    assert_eq!(of(Some("all")), Ok(Bound::All));
    let wrong = names_the_forms(of(Some("hunter2")));
    assert!(!wrong.contains("hunter2"), "{wrong}");
    // Of a file that says nothing nobody guesses.
    for content in ["", r#"{"at":1,"t":"since","v":2}"#, r#"{"at":1}"#] {
        write(&file, content.as_bytes());
        assert_eq!(names_the_forms(of(None)), of_nobody);
        assert_eq!(of(Some("2026-12-01")), from(1_796_083_200));
    }
}

// REQ-CAPTURE-008: every way in which Git writes a boolean, and which of several counts. A wrong value stops the command that asks, and
// not one that has no use for it.
#[test]
fn strict_is_a_boolean_of_git() {
    let fixture = Fixture::with_store("sha1");
    let config = format!("{}/.git/config", fixture.code);
    let own = std::fs::read_to_string(&config).unwrap();
    let set = |lines: &str| {
        write(&config, format!("{own}[register]\n{lines}").as_bytes());
        is_strict(&mut real(&fixture.code), "gitregister")
    };
    for (lines, expected) in [
        ("", false),
        ("strict = true\n", true),
        ("strict = YES\n", true),
        ("strict = on\n", true),
        ("strict = 1\n", true),
        ("strict = 2\n", true),
        ("strict\n", true),
        ("Strict = True\n", true),
        ("strict = false\n", false),
        ("strict = No\n", false),
        ("strict = off\n", false),
        ("strict = 0\n", false),
        ("strict =\n", false),
        ("strict = true\nstrict = false\n", false),
        ("strict = false\nstrict = true\n", true),
        ("stricter = true\n", false),
    ] {
        assert_eq!(set(lines), Ok(expected), "{lines:?}");
    }
    let words = set("strict = hunter2\n").unwrap_err();
    let expected = "register.strict is neither true nor false. Run 'git config --show-origin --get-all register.strict' to see where it is set, and correct it there.";
    assert_eq!(words, expected);
    let ran = fixture.run(&["drain"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    // The one that the user has for every repository holds here too.
    write(&config, own.as_bytes());
    let home = fixture.dir.at("home");
    write(
        &format!("{home}/.gitconfig"),
        b"[register]\nstrict = true\n",
    );
    let found = is_strict(&mut real(&fixture.code), "gitregister");
    assert_eq!(found, Ok(true));
    git(&fixture.code, &["config", "register.strict", "false"]);
    let found = is_strict(&mut real(&fixture.code), "gitregister");
    assert_eq!(found, Ok(false));
}
