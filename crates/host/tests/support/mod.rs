//! What a test needs to work with real Git: a directory of its own, repositories made without anybody's
//! configuration, and the footprint of a repository. It uses nothing of this crate, so that the tests of
//! another crate can include it with `#[path]`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Where the directories of the tests are. Git resolves symbolic links, so the tests compare resolved paths.
fn temporary() -> PathBuf {
    fs::canonicalize(std::env::temp_dir()).unwrap()
}

/// The variable that every process of a test gets. The temporary directory can lie in a repository, as a directory in the
/// repository of this project does, and Git looks for one in the directories above. With this it does not go up into the
/// temporary directory, so a place without a repository is one. The directory of the test itself would not do: Git does not
/// heed the name of the directory that it starts in, and tests work there too.
pub fn ceiling() -> (OsString, OsString) {
    ("GIT_CEILING_DIRECTORIES".into(), temporary().into())
}

/// A fresh directory, removed at the end of the test.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> TempDir {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("gitregister-test-{}-{number}", std::process::id());
        let path = temporary().join(name);
        fs::create_dir(&path).unwrap();
        TempDir(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// A path below the directory, as a string.
    pub fn at(&self, below: &str) -> String {
        self.0.join(below).to_str().unwrap().to_string()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // A drain that a hook started may still wait for the lock. With the directory gone in one step it finds no store
        // and ends. Deleted bit by bit, the lock file could go before the store, and the drain would make it again.
        let gone = self.0.with_extension("gone");
        let path = fs::rename(&self.0, &gone).map_or(&self.0, |()| &gone);
        let start = Instant::now();
        while let Err(error) = fs::remove_dir_all(path)
            && error.kind() == ErrorKind::DirectoryNotEmpty
            && start.elapsed() < Duration::from_secs(5)
        {}
    }
}

/// The environment of a user without any configuration, whose home is `home`.
pub fn plain_env(home: &Path) -> Vec<(OsString, OsString)> {
    vec![
        ("PATH".into(), std::env::var_os("PATH").unwrap()),
        ("HOME".into(), home.into()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ceiling(),
    ]
}

/// Runs Git for the setup of a test, with nobody's configuration, and gives what it printed.
pub fn git(dir: impl AsRef<Path>, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(&dir)
        .env_clear()
        .envs([ceiling()])
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "A U Thor")
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_AUTHOR_DATE", "1700000000 +0000")
        .env("GIT_COMMITTER_NAME", "C O Mitter")
        .env("GIT_COMMITTER_EMAIL", "committer@example.com")
        .env("GIT_COMMITTER_DATE", "1700000000 +0000")
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "git {args:?}: {errors}");
    String::from_utf8(output.stdout).unwrap()
}

/// Writes a program, or any file that is started: a hook, a stand-in for Git. Its directory is made when it is not there.
/// This is the one way in which a test of `host` or `cli` does that.
///
/// A second process writes it. Linux does not start a file that is open for writing in any process ("Text file busy"),
/// and a child that another test thread starts has a copy of every open file of this process until it runs its own
/// program. A file that this process never opens cannot be held by it.
pub fn put_program(path: impl AsRef<Path>, content: impl AsRef<[u8]>, mode: u32) {
    let script = "mkdir -p \"${1%/*}\" && cat > \"$1\" && chmod \"$2\" \"$1\"";
    let mut child = Command::new("/bin/sh")
        .envs([ceiling()])
        .args(["-c", script, "sh"])
        .arg(path.as_ref())
        .arg(format!("{mode:o}"))
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let written = child.stdin.take().unwrap().write_all(content.as_ref());
    assert!(child.wait().unwrap().success());
    written.unwrap();
}

/// Makes a repository at `path` that has something of everything: two commits, a branch, a tag, a note,
/// a staged change, an unstaged one and a file that Git does not know.
pub fn make_repository(path: &str, object_format: &str) {
    let format = format!("--object-format={object_format}");
    git("/", &["init", "-q", "--initial-branch=main", &format, path]);
    let write = |name: &str, text: &str| fs::write(Path::new(path).join(name), text).unwrap();
    for text in ["one\n", "two\n"] {
        write("file", text);
        git(path, &["add", "file"]);
        git(path, &["commit", "-q", "-m", text]);
    }
    git(path, &["branch", "side", "HEAD~1"]);
    git(path, &["tag", "-a", "-m", "tagged", "v1"]);
    git(path, &["notes", "add", "-m", "noted"]);
    write("staged", "staged\n");
    git(path, &["add", "staged"]);
    write("file", "changed\n");
    write("unknown", "unknown\n");
    fs::create_dir(Path::new(path).join("sub")).unwrap();
}

/// Everything about a repository that gitregister must leave as it is (REQ-STORE-001, REQ-STORE-004).
/// Take one before and one after, and compare them with `assert_eq!`.
#[derive(Debug, PartialEq, Eq)]
pub struct Footprint {
    /// Every file below the repository, also the index, `HEAD`, the refs, the objects and `config`, with
    /// its content. Only `register/` in the Git directory is left out.
    pub files: BTreeMap<PathBuf, Vec<u8>>,
    /// What Git says about it.
    answers: Vec<String>,
}

impl Footprint {
    /// The footprint of the repository at `path`, bare or not.
    pub fn of(path: impl AsRef<Path>) -> Footprint {
        let path = path.as_ref();
        // `status` would refresh the index, which is what this has to notice.
        let ask = |args: &[&str]| git(path, &[&["--no-optional-locks"], args].concat());
        let common_dir = ask(&["rev-parse", "--path-format=absolute", "--git-common-dir"]);
        let register = Path::new(common_dir.trim_end()).join("register");
        let mut answers = vec![
            ask(&["for-each-ref"]),
            ask(&["log", "--all", "--format=raw"]),
            ask(&["count-objects", "-v"]),
        ];
        if ask(&["rev-parse", "--is-bare-repository"]) == "false\n" {
            answers.push(ask(&["status", "--porcelain"]));
        }
        let mut files = BTreeMap::new();
        collect(path, &register, &mut files);
        Footprint { files, answers }
    }
}

/// The content of every file below `dir`, except below `without`. A symbolic link is not followed: its content is where it
/// leads. What another process takes away meanwhile is not there.
pub fn collect(dir: &Path, without: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
    let is_gone = |error: &Error| error.kind() == ErrorKind::NotFound;
    let entries = match fs::read_dir(dir) {
        Err(error) if is_gone(&error) => return,
        entries => entries.unwrap(),
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path == without {
            continue;
        }
        let kind = match fs::symlink_metadata(&path) {
            Err(error) if is_gone(&error) => continue,
            found => found.unwrap().file_type(),
        };
        let content = if kind.is_dir() {
            collect(&path, without, files);
            Ok(Vec::new())
        } else if kind.is_symlink() {
            fs::read_link(&path).map(|to| format!("link to {}", to.display()).into_bytes())
        } else {
            fs::read(&path)
        };
        match content {
            Err(error) if is_gone(&error) => {}
            content => drop(files.insert(path, content.unwrap())),
        }
    }
}
