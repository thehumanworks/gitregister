//! Objects made with plain Git commands, without the code under test: good ones and bad ones.

use std::io::Write;
use std::process::{Command, Stdio};

use register_core::ids::CommitId;
use register_kernel::names::{LEDGER_FORMAT, SESSION_FORMAT};
use register_kernel::sha256::hex_digest;

/// A file for a tree.
#[derive(Clone)]
pub struct File {
    pub mode: &'static str,
    pub path: Vec<u8>,
    /// The content, or for the mode of a submodule the commit ID.
    pub content: Vec<u8>,
}

pub fn file(path: impl AsRef<[u8]>, content: impl AsRef<[u8]>) -> File {
    with_mode("100644", path, content)
}

pub fn with_mode(mode: &'static str, path: impl AsRef<[u8]>, content: impl AsRef<[u8]>) -> File {
    File {
        mode,
        path: path.as_ref().to_vec(),
        content: content.as_ref().to_vec(),
    }
}

/// The file `format` of a ledger.
pub fn ledger_format() -> File {
    file("format", LEDGER_FORMAT)
}

/// The file `format` of a session tree.
pub fn session_format() -> File {
    file("format", SESSION_FORMAT)
}

/// Runs Git in `store` with an input, and gives what it printed without the last line feed.
pub fn git_with(store: &str, args: &[&str], input: &[u8]) -> String {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(store)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_string()
}

/// A commit with these files, whose author and committer have the time `seconds`.
pub fn commit_at(
    store: &str,
    seconds: u64,
    message: &str,
    parent: Option<&CommitId>,
    files: &[File],
) -> CommitId {
    let mut stream = format!(
        "commit refs/planted\nmark :1\ncommitter gitregister <gitregister@localhost> {seconds} +0000\ndata {}\n{message}\n",
        message.len()
    )
    .into_bytes();
    if let Some(parent) = parent {
        stream.extend(format!("from {}\n", parent.as_str()).bytes());
    }
    stream.extend(b"deleteall\n");
    for File {
        mode,
        path,
        content,
    } in files
    {
        // Any byte can be written in octal between quotes.
        let path: String = path.iter().map(|byte| format!("\\{byte:03o}")).collect();
        if *mode == "160000" {
            let id = String::from_utf8(content.clone()).unwrap();
            stream.extend(format!("M {mode} {id} \"{path}\"\n").bytes());
        } else {
            stream.extend(format!("M {mode} inline \"{path}\"\ndata {}\n", content.len()).bytes());
            stream.extend(content);
            stream.push(b'\n');
        }
    }
    stream.extend(b"get-mark :1\n");
    let id = git_with(store, &["fast-import", "--quiet", "--force"], &stream);
    git_with(store, &["update-ref", "-d", "refs/planted"], b"");
    CommitId::new(&id).unwrap()
}

/// A commit with these files, like that of a ledger.
pub fn commit(store: &str, files: &[File]) -> CommitId {
    commit_at(store, 1, "records\n", None, files)
}

/// The path of a record of any class with this content.
pub fn record_path(class: &str, key: &str, content: &[u8]) -> String {
    format!("{class}/{}/{key}/{}", &key[..2], hex_digest(content))
}

pub fn point(store: &str, name: &str, id: &str) {
    git_with(store, &["update-ref", name, id], b"");
}

/// The object of a kind with these bytes, whether they make sense or not.
pub fn object(store: &str, kind: &str, bytes: &[u8]) -> String {
    let args = ["hash-object", "-t", kind, "-w", "--stdin", "--literally"];
    git_with(store, &args, bytes)
}

/// Adds a ref whose name can have any bytes that Git allows. Not every filesystem takes such a name for a file, so it is
/// written into the file with all refs, as `pack-refs` would.
pub fn point_packed(store: &str, name: &[u8], id: &str) {
    git_with(store, &["pack-refs", "--all"], b"");
    let path = format!("{store}/packed-refs");
    let packed = std::fs::read(&path).unwrap_or_default();
    // Without the first line, which says that the names are sorted.
    let lines = packed.split_inclusive(|byte| *byte == b'\n');
    let mut lines: Vec<u8> = lines
        .filter(|line| line[0] != b'#')
        .flatten()
        .copied()
        .collect();
    lines.extend([id.as_bytes(), b" ", name, b"\n"].concat());
    std::fs::write(&path, lines).unwrap();
}
