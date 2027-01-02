//! Making the signed commit that a remote gets as its ledger (ARCHITECTURE section 5.5, "Signing"; DECISIONS D99).
//!
//! A key can wait for a person for as long as it likes. So Git signs without the lock of the store, and in a directory that
//! only this run has, with its own copies of the tree and the parent: whatever other commands take away in the store meanwhile,
//! a failure there is one of the key. The run has a lock on a file in the directory, which says that it is still at work.

use std::fmt;

use register_core::event::RemoteName;
use register_core::ids::{CommitId, Time};
use register_core::plan::Run;
use register_core::sync::sign::{Key, Made, ToSign, TreeId, message};

use super::leftovers::Others;
use super::objects::unexpected;
use super::walk::COMMIT_BYTES;
use super::writable::probe_with;
use super::{Store, StoreError};
use crate::{EntryKind, Host, HostError, Locked, Repo, code_commands};

const HASH_OBJECT: &str = "hash-object";
const PACK_OBJECTS: &str = "pack-objects";

/// The file in the directory of a run whose lock the run has until it is over.
const LOCK: &str = "lock";

/// The first file in it, which makes the directory. It is not the one above: a file is written under a lock of its own, of
/// which a program that another thread starts at that moment has a copy.
const ABOUT: &str = "about";
const ABOUT_TEXT: &[u8] = b"A gitregister that waits for a signature works here.\n";

/// The file in it that names the remote whose ledger is signed, and nothing else. With it and a lock on the file above the run says
/// that it waits for the key of that remote, and that it looks for the pushes of the user when it is done there.
const REMOTE: &str = "remote";

/// More than any name of a remote has.
const MOST_OF_NAME: u64 = 1024;

/// How deep the directory of a run is gone into. Git makes one more level for its objects.
const DEPTH: usize = 3;

/// What the directory is asked to take after a failure: more than the commit, in one block of the disk, so that a full disk is
/// noticed.
const PROBE: [u8; 4096] = [0; 4096];

/// A commit with a signature that is exactly the one that was asked for. It is held here and not only in the store, where no
/// ref leads to it. Whether the signature is good was not looked at.
#[derive(Clone, PartialEq, Eq)]
pub struct Signed {
    id: CommitId,
    tree: TreeId,
    parent: Option<CommitId>,
    text: Vec<u8>,
}

impl Signed {
    /// Whether it is the commit with this tree and this parent. The time does not count: it is that of the signature.
    pub fn is_of(&self, tree: &TreeId, parent: Option<&CommitId>) -> bool {
        self.tree == *tree && self.parent.as_ref() == parent
    }
}

/// Without the signature, which can name a person.
impl fmt::Debug for Signed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Signed")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Why there is no signed commit.
#[derive(Clone, PartialEq, Eq)]
pub enum NotSigned {
    /// The user's Git gave no signature: the key, the program or the configuration is at fault.
    ByGit {
        /// Git's words, and those of the program that signs. They come from outside: whoever shows them cuts and escapes
        /// them, and they are never logged.
        words: String,
    },
    /// Git made a commit and said nothing against it, and there is no signature in it, or something that is none.
    Nothing {
        /// As above. Often there are none.
        words: String,
    },
    /// The directory of the run is gone, or takes no file any more, so nothing is known about the key. The caller starts again.
    Gone,
    /// Git could not be run. Nothing is known about the key either.
    Host(HostError),
}

impl std::error::Error for NotSigned {}

/// Without the words, which come from outside.
impl fmt::Debug for NotSigned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotSigned::ByGit { .. } => f.debug_struct("ByGit").finish_non_exhaustive(),
            NotSigned::Nothing { .. } => f.debug_struct("Nothing").finish_non_exhaustive(),
            NotSigned::Gone => f.write_str("Gone"),
            NotSigned::Host(error) => f.debug_tuple("Host").field(error).finish(),
        }
    }
}

impl fmt::Display for NotSigned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotSigned::ByGit { .. } => write!(
                f,
                "Git could not sign the commit. Try `git commit-tree -S HEAD^{{tree}} -m test`, which signs as your commits are signed. If that works, set user.signingkey to the key that it signs with."
            ),
            NotSigned::Nothing { .. } => write!(
                f,
                "The program that signs for Git ended without an error and gave no signature. Look at the program that gpg.program, gpg.ssh.program or gpg.x509.program names."
            ),
            NotSigned::Gone => write!(
                f,
                "The directory in which Git was to sign is gone or cannot be written. Check the free space on the disk of the repository."
            ),
            NotSigned::Host(error) => write!(f, "{error}"),
        }
    }
}

impl<H: Host> Store<'_, H> {
    /// The tree of a commit in the store.
    pub fn tree_id(&mut self, commit: &CommitId) -> Result<TreeId, StoreError> {
        let (_, tree) = self.commit_and_tree(commit)?;
        TreeId::new(&tree.id).ok_or(unexpected("cat-file"))
    }

    /// Makes the directory in which [`Store::sign`] has Git make the commit, with this tree and this parent of the store in it.
    /// `lock` is what [`Host::try_lock`] answered for the lock of the store: the caller has it since before the tree was made, so
    /// nobody has taken either away.
    pub fn prepare_to_sign(
        &mut self,
        tree: TreeId,
        parent: Option<CommitId>,
        at: Time,
        key: Key,
        lock: Locked,
    ) -> Result<ToSign, StoreError> {
        Others::with(lock)?;
        let wanted = ToSign {
            tree,
            parent,
            at,
            key,
            place: self.new_run(),
        };
        let copied = self.copy_to_own(&wanted);
        if copied.is_err() {
            self.leave(&wanted);
        }
        copied.map(|()| wanted)
    }

    /// Says in the directory of a run that it waits for the key of this remote. The caller has the lock of the store still in which
    /// it made the directory. Only a run that looks for pushes when it is done says it: another one steps back for it (model
    /// `AutoSync`, rule 7).
    pub fn name_remote(&mut self, wanted: &ToSign, remote: &RemoteName) -> Result<(), StoreError> {
        let path = format!("{}/{REMOTE}", self.own(wanted));
        let written = self
            .host
            .write_file_atomic(&path, remote.as_str().as_bytes());
        if written.is_err() {
            self.leave(wanted);
        }
        Ok(written?)
    }

    /// Whether another run of this clone waits for the key of this remote. The directory of a killed run has no lock, so it says
    /// nothing, and without locks nobody can tell.
    pub fn is_key_awaited(&mut self, remote: &RemoteName) -> Result<bool, StoreError> {
        let entries = match self.host.list_dir(&self.signing) {
            Ok(listing) => listing.entries,
            Err(error) if error.is_not_found() => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            if entry.kind != EntryKind::Dir || Run::parse(&entry.name).is_none() {
                continue;
            }
            let directory = format!("{}/{}", self.signing, entry.name);
            let named = self
                .host
                .read_start(&format!("{directory}/{REMOTE}"), MOST_OF_NAME);
            let is_named = match named {
                Ok(named) => named == remote.as_str().as_bytes(),
                Err(error) if error.is_not_found() => false,
                Err(error) => return Err(error.into()),
            };
            if is_named && self.is_at_work(&directory)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn copy_to_own(&mut self, wanted: &ToSign) -> Result<(), StoreError> {
        let own = self.own(wanted);
        let lock = format!("{own}/{LOCK}");
        self.host
            .write_file_atomic(&format!("{own}/{ABOUT}"), ABOUT_TEXT)?;
        // Without locks the name of the directory says how old it is.
        if self.host.try_lock(&lock)? == Locked::Busy {
            return Err(StoreError::Busy);
        }
        let parent = wanted.parent.iter().map(CommitId::as_str);
        let names: String = [wanted.tree.as_str()]
            .into_iter()
            .chain(parent)
            .map(|id| format!("{id}\n"))
            .collect();
        let args = code_commands::copy_to(wanted.place);
        let args = args.each_ref().map(String::as_str);
        let copied = self.ask(PACK_OBJECTS, &args, names.as_bytes());
        if copied.is_err() {
            // A disk without room says more than the status of Git.
            probe_with(self.host, &own, &PROBE)?;
        }
        copied.map(drop)
    }

    /// Makes the commit with the user's own Git and key, and gives it when it is signed and exactly the one that was asked for.
    /// The directory of [`Store::prepare_to_sign`] stays until the caller has noted what came of it, and calls [`Store::leave`]
    /// then: until that is noted, another run has to see that this one waits.
    ///
    /// Git can ask a person, who may take a long time: the caller has not the lock of the store meanwhile, and looks again at
    /// whatever may have changed. `waits` is called while Git still waits after [`crate::PATIENCE`].
    pub fn sign(&mut self, wanted: &ToSign, waits: &mut dyn FnMut()) -> Result<Signed, NotSigned> {
        let args = wanted.args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let message = message();
        let made = self
            .host
            .git_with_a_person(Repo::Code, &args, message.as_bytes(), waits);
        let made = match made {
            Ok(made) => made,
            Err(error @ HostError::NoStore) => return Err(NotSigned::Host(error)),
            Err(error) => return Err(self.or_gone(wanted, NotSigned::Host(error))),
        };
        let words = String::from_utf8_lossy(&made.stderr).into_owned();
        let id = last_id(&made.stdout, wanted.tree.as_str().len());
        // The status alone says nothing: Git 2.34 can end with 0 and leave a commit without a signature.
        if made.status == 0
            && let Some(id) = id
            && let Some(text) = self.read_own(wanted, &id)?
        {
            return match wanted.judge(&text) {
                Made::Signed => Ok(Signed {
                    id,
                    tree: wanted.tree.clone(),
                    parent: wanted.parent.clone(),
                    text,
                }),
                Made::NotSigned => Err(NotSigned::Nothing { words }),
                Made::Other => Err(NotSigned::ByGit { words }),
            };
        }
        // Git had all that it needs, so it is the key.
        Err(self.or_gone(wanted, NotSigned::ByGit { words }))
    }

    /// This reason, unless somebody took the directory of the run away or it takes no more.
    fn or_gone(&mut self, wanted: &ToSign, why: NotSigned) -> NotSigned {
        let directory = self.own(wanted);
        match probe_with(self.host, &directory, &PROBE) {
            Ok(()) => why,
            Err(_) => NotSigned::Gone,
        }
    }

    /// The commit that Git says it has made, or none when the directory has no such commit.
    fn read_own(&mut self, wanted: &ToSign, id: &CommitId) -> Result<Option<Vec<u8>>, NotSigned> {
        let args = code_commands::read_in(wanted.place, id);
        let args = args.each_ref().map(String::as_str);
        let read = self.host.git(Repo::Store, &args, b"");
        let read = read.map_err(NotSigned::Host)?;
        let is_small = u64::try_from(read.stdout.len()).is_ok_and(|size| size <= COMMIT_BYTES);
        Ok((read.status == 0 && is_small).then_some(read.stdout))
    }

    /// Writes a signed commit into the store, where no ref names it. `lock` is what [`Host::try_lock`] answered for the lock of
    /// the store.
    pub fn bring_in(&mut self, signed: &Signed, lock: Locked) -> Result<CommitId, StoreError> {
        Others::with(lock)?;
        // On the disk before a ref can name it, as what `fast-import` writes.
        let args = [
            "-c",
            "core.fsync=loose-object",
            HASH_OBJECT,
            "-t",
            "commit",
            "-w",
            "--stdin",
        ];
        let printed = self.ask(HASH_OBJECT, &args, &signed.text)?;
        match printed.strip_suffix(b"\n") == Some(signed.id.as_str().as_bytes()) {
            true => Ok(signed.id.clone()),
            false => Err(unexpected(HASH_OBJECT)),
        }
    }

    fn own(&self, wanted: &ToSign) -> String {
        format!("{}/{}", self.signing, wanted.place.name())
    }

    /// Removes the directory of a run and gives its lock back, also when the directory cannot be removed: the lock is what says that
    /// the run waits. Best effort: what stays is found by the next writer.
    pub fn leave(&mut self, wanted: &ToSign) {
        let directory = self.own(wanted);
        let _ = self.remove_own(&directory);
        let _ = self.host.unlock(&format!("{directory}/{LOCK}"));
    }

    /// Whether the run that made this directory is still at work, as far as its lock tells.
    pub(super) fn is_at_work(&mut self, directory: &str) -> Result<bool, StoreError> {
        let lock = self.host.probe_lock(&format!("{directory}/{LOCK}"))?;
        Ok(lock == Some(Locked::Busy))
    }

    /// Removes the directory of a run with everything in it.
    pub(super) fn remove_own(&mut self, directory: &str) -> Result<(), StoreError> {
        self.remove_below(directory, DEPTH)
    }

    fn remove_below(&mut self, directory: &str, depth: usize) -> Result<(), StoreError> {
        let entries = match self.host.list_dir(directory) {
            Ok(listing) => listing.entries,
            Err(error) if error.is_not_found() => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let path = format!("{directory}/{}", entry.name);
            match (entry.kind, depth.checked_sub(1)) {
                (EntryKind::Dir, Some(depth)) => self.remove_below(&path, depth)?,
                // Git makes no directory as deep as this. One stays, and is an error.
                _ => self.host.remove_file(&path)?,
            }
        }
        Ok(self.host.remove_dir(directory)?)
    }
}

/// The object ID of this length that Git prints last. The program that signs can have written before it, on the same line too.
fn last_id(printed: &[u8], length: usize) -> Option<CommitId> {
    let line = printed.strip_suffix(b"\n")?;
    let id = line.get(line.len().checked_sub(length)?..)?;
    CommitId::new(std::str::from_utf8(id).ok()?)
}
