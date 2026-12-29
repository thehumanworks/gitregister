//! The store of a repository, read and written with plain Git (`git --git-dir=<store>`) and nothing else.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::repo::FIRST_COMMIT;
use crate::{Env, Json, Picture, Repo, Run, sha256};

pub const LEDGER: &str = "refs/register/ledger";
pub const LEDGER_FORMAT: &str = "gitregister-ledger 1\n";
pub const SESSION_FORMAT: &str = "gitregister-session 1\n";

/// The files of a tree by path.
pub type Files = BTreeMap<String, Vec<u8>>;

/// A change of one file in a commit made by hand: its path, and its content or none to remove it.
pub type Change = (String, Option<Vec<u8>>);

/// One snapshot in a session tree.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub id: String,
    pub manifest: Json,
    pub transcript: Vec<u8>,
}

impl Snapshot {
    /// The transcript as text.
    pub fn text(&self) -> String {
        String::from_utf8(self.transcript.clone()).expect("a stored transcript is UTF-8")
    }
}

/// `<git common dir>/register` and the Git repository in it.
#[derive(Clone, Debug)]
pub struct Store {
    env: Env,
    /// The register's directory, which holds the store, its state files and its log.
    pub register: PathBuf,
    /// The bare repository.
    pub path: PathBuf,
}

/// The session ID of a session key: the SHA-256 of its bytes (FORMATS §2).
pub fn session_id(key: &str) -> String {
    sha256::hex(key.as_bytes())
}

/// The path and the bytes of a Link record (FORMATS §3.1). `members` are the keys that depend on its kind, in JSON:
/// `"kind":"agent","evidence":["env:my-agent"]`.
pub fn link_record(commit: &str, session: &str, at: u64, members: &str) -> (String, Vec<u8>) {
    let json = format!(
        r#"{{"t":"link","v":1,"commit":"{commit}","session":"{session}","at":{at},{members}}}"#
    );
    record("links", commit, &json)
}

/// The path and the bytes of a Void record (FORMATS §3.2).
pub fn void_record(commit: &str, session: &str, at: u64) -> (String, Vec<u8>) {
    let json =
        format!(r#"{{"t":"void","v":1,"commit":"{commit}","session":"{session}","at":{at}}}"#);
    record("voids", commit, &json)
}

/// The path and the canonical bytes of any record.
pub(crate) fn record(class: &str, key: &str, json: &str) -> (String, Vec<u8>) {
    let bytes = Json::parse(json)
        .expect("a record is JSON")
        .canonical()
        .into_bytes();
    (
        format!("{class}/{}/{key}/{}", &key[..2], sha256::hex(&bytes)),
        bytes,
    )
}

impl Store {
    pub(crate) fn new(env: &Env, register: PathBuf) -> Store {
        let path = register.join("store.git");
        Store {
            env: env.clone(),
            register,
            path,
        }
    }

    /// What a bare repository that is somebody's remote holds under `refs/register/`, read as a store is read. The
    /// repository is its own register directory here.
    pub fn of_remote(remote: &Repo) -> Store {
        Store {
            env: remote.env.clone(),
            register: remote.dir.clone(),
            path: remote.dir.clone(),
        }
    }

    /// Whether this is a remote, which has branches beside the register's refs.
    pub(crate) fn is_remote(&self) -> bool {
        self.register == self.path
    }

    pub fn exists(&self) -> bool {
        self.path.join("HEAD").is_file()
    }

    /// Runs Git on the store, whatever its status is.
    #[track_caller]
    pub fn git_run(&self, args: &[&str], input: &[u8]) -> Run {
        let git_dir = format!("--git-dir={}", crate::text(&self.path));
        let mut all = vec![git_dir.as_str()];
        all.extend_from_slice(args);
        // The register's own directory, because the store has no working tree.
        self.env.git_at(&self.register, FIRST_COMMIT, &all, input)
    }

    /// Runs Git on the store and returns its standard output without the last line end. Git must succeed.
    #[track_caller]
    pub fn git(&self, args: &[&str]) -> String {
        let run = self.git_run(args, b"");
        assert_eq!(run.status, Some(0), "Git failed\n{}", run.describe());
        run.out().trim_end_matches('\n').to_string()
    }

    /// Every ref of the store with its value.
    pub fn refs(&self) -> BTreeMap<String, String> {
        self.git(&["for-each-ref", "--format=%(refname) %(objectname)"])
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    /// The commit at the end of the ledger, when there is one.
    pub fn ledger_head(&self) -> Option<String> {
        self.refs().remove(LEDGER)
    }

    /// Every file of the ledger: `format` and the records. Empty when nothing was recorded.
    pub fn ledger(&self) -> Files {
        self.ledger_head()
            .map(|head| self.files(&head))
            .unwrap_or_default()
    }

    /// The records of one class (`links`, `voids`, `sessions`, `tombstones`) with their paths.
    pub fn records(&self, class: &str) -> Vec<(String, Json)> {
        self.ledger()
            .into_iter()
            .filter(|(path, _)| path.starts_with(&format!("{class}/")))
            .map(|(path, bytes)| {
                let text = String::from_utf8(bytes).expect("a record is UTF-8");
                (path, Json::parse(&text).expect("a record is JSON"))
            })
            .collect()
    }

    /// The SessionEntry records of one session.
    pub fn entries(&self, key: &str) -> Vec<Json> {
        self.records("sessions")
            .into_iter()
            .map(|(_, entry)| entry)
            .filter(|entry| entry.at("session").text() == key)
            .collect()
    }

    /// The snapshots that the session's ref holds.
    pub fn snapshots(&self, key: &str) -> Vec<Snapshot> {
        let id = session_id(key);
        match self
            .refs()
            .get(&format!("refs/register/sessions/{}/{id}", &id[..2]))
        {
            Some(commit) => snapshots_of(&self.files(commit)),
            None => Vec::new(),
        }
    }

    /// The one snapshot of a session that was captured once, or grew.
    #[track_caller]
    pub fn snapshot(&self, key: &str) -> Snapshot {
        let mut all = self.snapshots(key);
        assert_eq!(all.len(), 1, "{key} has {} snapshots, not one", all.len());
        all.remove(0)
    }

    /// The files of a commit's tree, with their contents.
    pub fn files(&self, commit: &str) -> Files {
        self.files_of(&[commit]).remove(0)
    }

    /// The files of the trees of several commits, with their contents. All trees are read together, level by level, so
    /// that a store with many sessions takes a handful of runs of Git and not some for each session.
    pub fn files_of(&self, commits: &[&str]) -> Vec<Files> {
        let mut all = vec![Files::new(); commits.len()];
        // What is to be read next: the object, the commit it belongs to and its path.
        let mut next: Vec<(String, usize, String)> = commits
            .iter()
            .enumerate()
            .map(|(n, commit)| (format!("{commit}^{{tree}}"), n, String::new()))
            .collect();
        while !next.is_empty() {
            let names: Vec<&str> = next.iter().map(|(name, _, _)| name.as_str()).collect();
            let objects = self.contents(&names);
            let mut below = Vec::new();
            for ((_, n, path), (kind, content)) in next.iter().zip(objects) {
                if kind == "blob" {
                    all[*n].insert(path.clone(), content);
                    continue;
                }
                for (mode, name, id) in tree_entries(&content, commits[*n].len() / 2) {
                    let path = if path.is_empty() {
                        name
                    } else {
                        format!("{path}/{name}")
                    };
                    assert!(
                        mode == "100644" || mode == "40000",
                        "{path} has the mode {mode}"
                    );
                    below.push((id, *n, path));
                }
            }
            next = below;
        }
        all
    }

    /// The types and contents of objects, in the order asked for.
    pub fn contents(&self, names: &[&str]) -> Vec<(String, Vec<u8>)> {
        let input = names
            .iter()
            .map(|name| format!("{name}\n"))
            .collect::<String>();
        let run = self.git_run(&["cat-file", "--batch"], input.as_bytes());
        run.ok();
        batch(&run.stdout)
            .into_iter()
            .map(|(_, kind, bytes)| (kind, bytes))
            .collect()
    }

    /// The name and the content of every object in the store: loose and packed, reachable or not.
    pub fn objects(&self) -> Vec<(String, Vec<u8>)> {
        let run = self.git_run(&["cat-file", "--batch-all-objects", "--batch"], b"");
        run.ok();
        batch(&run.stdout)
            .into_iter()
            .map(|(name, _, bytes)| (name, bytes))
            .collect()
    }

    /// Where `needle` stands: in an object of the store, or in a plain file of the register (state, log, a crash
    /// report of Git). Empty when it is nowhere.
    pub fn find(&self, needle: &str) -> Vec<String> {
        let mut places = Vec::new();
        for (name, bytes) in self.objects() {
            if holds(&bytes, needle) {
                places.push(format!("object {name}"));
            }
        }
        for path in files_below(&self.register) {
            let bytes = std::fs::read(&path).expect("a file can be read");
            if holds(&bytes, needle) || path.to_string_lossy().contains(needle) {
                places.push(path.display().to_string());
            }
        }
        places
    }

    /// Every file of the store's repository with its content, to show that a command wrote nothing there.
    pub fn picture(&self) -> Picture {
        let refs = self.git(&["for-each-ref", "--format=%(refname) %(objectname)"]);
        Picture::take(&[("store", self.path.clone())], &refs, "")
    }

    /// Every file of the register with its content: the store, the state, the queue, the lock and the log.
    pub fn whole_picture(&self) -> Picture {
        let refs = self.git(&["for-each-ref", "--format=%(refname) %(objectname)"]);
        Picture::take(&[("register", self.register.clone())], &refs, "")
    }

    /// What a writer that was killed can leave and the next writer removes (ARCHITECTURE §5.1, "Leftovers").
    /// A `.keep` file counts only with the content that `git fast-import` gives it.
    pub fn leftovers(&self) -> Vec<String> {
        let mut found: Vec<String> = self
            .refs()
            .into_keys()
            .filter(|name| name.starts_with("refs/register/tmp/"))
            .collect();
        for path in files_below(&self.path) {
            let name = path
                .file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned();
            let is_keep = name.ends_with(".keep")
                && std::fs::read(&path)
                    .expect("a file")
                    .starts_with(b"fast-import");
            if name.ends_with(".lock")
                || name.starts_with("tmp_")
                || name == "packed-refs.new"
                || name.starts_with("fast_import_crash_")
                || is_keep
            {
                let short = path.strip_prefix(&self.path).expect("below the store");
                found.push(short.display().to_string());
            }
        }
        found.sort();
        found
    }

    /// Adds records to the ledger as another clone or a later version would have written them.
    pub fn add_records(&self, records: &[(String, Vec<u8>)]) {
        let mut changes: Vec<Change> = Vec::new();
        if self.ledger_head().is_none() {
            changes.push((
                "format".to_string(),
                Some(LEDGER_FORMAT.as_bytes().to_vec()),
            ));
        }
        changes.extend(
            records
                .iter()
                .map(|(path, bytes)| (path.clone(), Some(bytes.clone()))),
        );
        self.change(LEDGER, "records", &changes);
    }

    /// Replaces the commit of a session's ref by one with other files, in the fixed form of FORMATS §4.
    pub fn write_session(&self, key: &str, files: &Files, ended: u64) {
        let id = session_id(key);
        let changes: Vec<Change> = files
            .iter()
            .map(|(path, bytes)| (path.clone(), Some(bytes.clone())))
            .collect();
        // A ref that does not exist yet gets a commit without a parent.
        let stand_in = "refs/register/tmp/by-hand";
        self.commit(stand_in, &format!("session {id}"), ended, &changes);
        let commit = self
            .refs()
            .remove(stand_in)
            .expect("the commit that was just made");
        self.git(&[
            "update-ref",
            &format!("refs/register/sessions/{}/{id}", &id[..2]),
            &commit,
        ]);
        self.git(&["update-ref", "-d", stand_in]);
    }

    /// Adds a commit to a ref of the store: files that are written, or removed where there is no content.
    pub fn change(&self, name: &str, message: &str, changes: &[Change]) {
        self.commit(name, message, 1_766_440_000, changes);
    }

    fn commit(&self, name: &str, message: &str, at: u64, changes: &[Change]) {
        let mut stream = format!(
            "commit {name}\ncommitter gitregister <gitregister@localhost> {at} +0000\ndata {}\n{message}\n\n",
            message.len() + 1
        )
        .into_bytes();
        if let Some(head) = self.refs().get(name) {
            stream.extend_from_slice(format!("from {head}\n").as_bytes());
        }
        for (path, content) in changes {
            match content {
                Some(bytes) => {
                    stream.extend_from_slice(
                        format!("M 100644 inline {path}\ndata {}\n", bytes.len()).as_bytes(),
                    );
                    stream.extend_from_slice(bytes);
                    stream.push(b'\n');
                }
                None => stream.extend_from_slice(format!("D {path}\n").as_bytes()),
            }
        }
        stream.extend_from_slice(b"\ndone\n");
        self.git_run(&["fast-import", "--quiet", "--done", "--force"], &stream)
            .ok();
    }
}

/// The snapshots in the files of a session tree.
pub(crate) fn snapshots_of(files: &Files) -> Vec<Snapshot> {
    files
        .iter()
        .filter_map(|(path, manifest)| {
            let id = path.strip_prefix("snapshots/")?.strip_suffix("/manifest")?;
            let text = String::from_utf8(manifest.clone()).expect("a manifest is UTF-8");
            Some(Snapshot {
                id: id.to_string(),
                manifest: Json::parse(&text).expect("a manifest is JSON"),
                transcript: files
                    .get(&format!("snapshots/{id}/transcript"))
                    .cloned()
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// The mode, the name and the ID of each entry in a tree object, whose IDs have `width` bytes.
fn tree_entries(mut tree: &[u8], width: usize) -> Vec<(String, String, String)> {
    let mut entries = Vec::new();
    while !tree.is_empty() {
        let end = tree
            .iter()
            .position(|b| *b == 0)
            .expect("the end of a name");
        let head = String::from_utf8(tree[..end].to_vec()).expect("a name in UTF-8");
        let (mode, name) = head.split_once(' ').expect("a mode and a name");
        let id = tree[end + 1..end + 1 + width]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        entries.push((mode.to_string(), name.to_string(), id));
        tree = &tree[end + 1 + width..];
    }
    entries
}

/// The names, types and contents in the output of `git cat-file --batch`.
fn batch(mut output: &[u8]) -> Vec<(String, String, Vec<u8>)> {
    let mut objects = Vec::new();
    while !output.is_empty() {
        let end = output
            .iter()
            .position(|b| *b == b'\n')
            .expect("a header line");
        let header = String::from_utf8_lossy(&output[..end]).into_owned();
        let parts: Vec<&str> = header.split(' ').collect();
        let [name, kind, size] = parts[..] else {
            panic!("Git cannot give an object: {header}");
        };
        let size: usize = size.parse().expect("a size");
        output = &output[end + 1..];
        objects.push((name.to_string(), kind.to_string(), output[..size].to_vec()));
        output = &output[size + 1..];
    }
    objects
}

/// True when `needle` stands somewhere in `bytes`.
pub(crate) fn holds(bytes: &[u8], needle: &str) -> bool {
    let needle = needle.as_bytes();
    let first = needle.first().expect("a text to look for");
    let mut from = 0;
    while let Some(next) = bytes[from..].iter().position(|b| b == first) {
        if bytes[from + next..].starts_with(needle) {
            return true;
        }
        from += next + 1;
    }
    false
}

/// Every file below a directory. One that goes away while it is looked at (a Git that is still at work) is left out.
pub(crate) fn files_below(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => files.extend(files_below(&entry.path())),
            Ok(_) => files.push(entry.path()),
            Err(_) => {}
        }
    }
    files
}
