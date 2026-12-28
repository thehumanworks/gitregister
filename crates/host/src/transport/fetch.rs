//! Fetching a commit into the store, so that the store has all of it by itself.
//!
//! Git leaves out of a fetch what the code repository already has: a record with the bytes of a file of the project, or a
//! ledger that somebody fetched by hand. So after each fetch the store is looked at alone, and what is missing is copied
//! from the code repository. When that does not have it either (a ledger that was fetched by hand without its history, or
//! into a clone that leaves files out), everything is fetched once more with that repository out of sight.

use std::collections::BTreeSet;

use register_core::event::RemoteName;
use register_core::ids::CommitId;
use register_core::sync::transport::{Ask, Offer, RemoteRef, What};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use super::{Place, Transport, TransportError, failed};
use crate::code_commands::{LIST_FROM_BOTH, MEASURE_FROM_BOTH, PACK_FROM_BOTH};
use crate::{Host, Limits, Locked, Repo, Store, StoreError};

/// How many bytes of objects go into one pack, unless one object alone is larger. It is well below what the host takes
/// from a program.
const BYTES_AT_ONCE: u64 = 64 * 1024 * 1024;

/// The name of the file that is made to see whether the store can be written. It has this name from the start, so that
/// `git prune` removes it, as every file here that begins with `tmp_`, when a look at the store was ended in between.
const PROBE: &str = "tmp_gitregister";

/// The name of a transcript in the tree of its snapshot (FORMATS section 4).
const TRANSCRIPT: &str = "transcript";

/// What to fetch.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'a> {
    /// The ref of the remote.
    pub name: &'a RemoteRef,
    /// The commit that a look found there.
    pub commit: &'a CommitId,
    /// The last commit of this ref that the store holds whole. Only what is new since then is sent, and only that is looked
    /// at afterwards. So the caller answers for it: a commit that this module called whole is.
    pub tip: Option<&'a CommitId>,
}

/// What came of a fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fetched {
    /// The store has the commit, its history, and every tree and file of them, by itself. No ref names it yet.
    ///
    /// The remote can have a newer one by now that contains it.
    Whole,
    /// The ref has another commit now. After a fetch of the ref that is the one that Git brought: what came is in the store, and
    /// nothing says what it is worth. Look again.
    Moved,
    /// The remote does not have the ref any more.
    Missing,
}

/// The size of an object, and whether it is a file or a tree.
struct Size {
    is_file: bool,
    is_tree: bool,
    size: u64,
}

impl Size {
    /// Reads `<kind> <bytes>`.
    fn read(line: &str) -> Option<Size> {
        let (kind, size) = line.split_once(' ')?;
        Some(Size {
            is_file: kind == "blob",
            is_tree: kind == "tree",
            size: size.parse().ok()?,
        })
    }
}

/// Whether the objects of both repositories together were enough.
enum Filled {
    Yes,
    /// The first object that is missing, when Git can name it.
    No(Option<String>),
}

impl<H: Host> Transport<'_, H> {
    /// Gets the objects of a commit that a remote has at a ref. They go into the store, and no ref is written anywhere.
    ///
    /// `lock` is what [`Host::try_lock`] answered for the lock of the store, as for [`Store::apply`]. What is copied from
    /// the code repository is within `limits`, or nothing is copied. What the remote sends is not measured here, because
    /// Git has no option for that: the store measures it before it reads it.
    pub fn fetch(
        &mut self,
        remote: &RemoteName,
        wanted: Wanted<'_>,
        lock: Locked,
        limits: Limits,
    ) -> Result<Fetched, TransportError> {
        self.get(remote, wanted, false, lock, limits)
    }

    /// The same for the commit itself, given by its ID and not by the ref: Git brings this commit or fails, whatever the ref has
    /// by then (DECISIONS D93 point 5). So [`Fetched::Whole`] says nothing about the ref: a remote with protocol 2 also gives a
    /// commit that no ref has any more. The ref is asked for only after a fetch that failed.
    pub fn fetch_commit(
        &mut self,
        remote: &RemoteName,
        (name, commit): (&RemoteRef, &CommitId),
        lock: Locked,
        limits: Limits,
    ) -> Result<Fetched, TransportError> {
        let wanted = Wanted {
            name,
            commit,
            tip: None,
        };
        self.get(remote, wanted, true, lock, limits)
    }

    /// Whether the store has this commit of a ref whole and by itself, so that nothing has to be fetched for it. The error is that
    /// it has something else than a commit under the ID.
    pub fn has(&mut self, name: &RemoteRef, commit: &CommitId) -> Result<bool, TransportError> {
        self.is_whole(name, commit, None)
    }

    fn get(
        &mut self,
        remote: &RemoteName,
        wanted: Wanted<'_>,
        is_by_id: bool,
        lock: Locked,
        limits: Limits,
    ) -> Result<Fetched, TransportError> {
        if lock == Locked::Busy {
            return Err(StoreError::Busy.into());
        }
        let place = self.prepare(remote)?;
        let commit = wanted.commit.clone();
        let fetching = |offer| match is_by_id {
            true => What::FetchCommit {
                commit: wanted.commit.clone(),
                is_alone: offer == Offer::Alone,
            },
            false => What::Fetch(wanted.name.clone(), offer),
        };
        let offer = wanted.tip.cloned().map_or(Offer::Nothing, Offer::Tip);
        // By the name Git brings what the ref has by then. A commit that was here before does not show that it still is this one.
        let was_here =
            !is_by_id && Store::new(self.host, self.layout, limits).has_commit(wanted.commit)?;
        let output = self.run(&place, fetching(offer))?;
        if output.status != 0 {
            self.check_store()?;
            // It can have sent all of a large ledger. The next run of the caller tries again.
            let words = place.words(&output);
            let ended = self.look_for(&place, wanted)?;
            return ended.ok_or(TransportError::NotFetched { commit, words });
        }
        if self.is_whole(wanted.name, wanted.commit, wanted.tip)? {
            return self.whole(&place, wanted, !was_here);
        }
        let missing = match self.fill(wanted, limits)? {
            Filled::Yes if self.is_whole(wanted.name, wanted.commit, wanted.tip)? => {
                return self.whole(&place, wanted, is_by_id);
            }
            Filled::Yes => None,
            Filled::No(missing) => missing,
        };
        if !is_by_id && let Some(ended) = self.look_for(&place, wanted)? {
            return Ok(ended);
        }
        // The code repository has a part of it, and Git took that for all of it. Now everything comes from the remote. The
        // status says nothing here; what the store has does.
        let output = self.run(&place, fetching(Offer::Alone))?;
        if self.is_whole(wanted.name, wanted.commit, None)? {
            return self.whole(&place, wanted, is_by_id);
        }
        if output.status != 0 {
            self.check_store()?;
        }
        let ended = self.look_for(&place, wanted)?;
        ended.ok_or(TransportError::Incomplete { commit, missing })
    }

    /// Whether the store can be written, after a Git that writes to it has failed. That is tried and not read from what Git
    /// says. A disk that is full can still take an empty file, and is not noticed here.
    fn check_store(&mut self) -> Result<(), TransportError> {
        let objects = format!("{}/objects", self.layout.store());
        let packs = format!("{objects}/pack");
        for directory in [&objects, &packs] {
            let probe = format!("{directory}/{PROBE}");
            // One that was left behind would hide that a new one cannot be made.
            let removed = self.host.remove_file(&probe);
            // To append makes the file at once under its name, and no directory for it.
            match removed.and_then(|()| self.host.append(&probe, b"")) {
                // One that cannot be removed, or that somebody else has removed, was made all the same.
                Ok(()) => drop(self.host.remove_file(&probe)),
                // Git makes the one for packs itself, and a store without the other one is none.
                Err(error) if directory == &packs && error.is_not_found() => {}
                Err(_) => {
                    return Err(TransportError::StoreNotWritten {
                        directory: directory.clone(),
                    });
                }
            }
        }
        Ok(())
    }

    /// The answer when the store has all of the commit. Unless it is certain that this is what came, the ref is looked for: Git can
    /// have brought something else beside a commit that was here.
    fn whole(
        &mut self,
        place: &Place<'_>,
        wanted: Wanted<'_>,
        is_what_came: bool,
    ) -> Result<Fetched, TransportError> {
        if is_what_came {
            return Ok(Fetched::Whole);
        }
        Ok(self.look_for(place, wanted)?.unwrap_or(Fetched::Whole))
    }

    /// What became of the ref when the commit did not come, or none when it is still there.
    fn look_for(
        &mut self,
        place: &Place<'_>,
        wanted: Wanted<'_>,
    ) -> Result<Option<Fetched>, TransportError> {
        let seen = self.look_with(place, &[Ask::Ref(wanted.name.clone())])?;
        Ok(match seen.at(wanted.name) {
            None => Some(Fetched::Missing),
            Some(now) if now != wanted.commit => Some(Fetched::Moved),
            Some(_) => None,
        })
    }

    /// Copies what the store lacks of a commit from the code repository. Nothing is copied unless both together have all of
    /// it, and unless all of it is within the limits.
    fn fill(&mut self, wanted: Wanted<'_>, limits: Limits) -> Result<Filled, TransportError> {
        let of_both = format!("{}\n", wanted.commit.as_str());
        let listed = self
            .host
            .git(Repo::Store, &LIST_FROM_BOTH, of_both.as_bytes())?;
        let text = String::from_utf8_lossy(&listed.stdout);
        if let Some(missing) = text.lines().find_map(|line| line.strip_prefix('?')) {
            return Ok(Filled::No(Some(missing.to_string())));
        }
        if listed.status != 0 {
            return Ok(Filled::No(None));
        }
        let ids: Vec<&str> = text.lines().collect();
        let sizes = self.measure(&ids)?;
        self.check_limits(wanted, &ids, &sizes, limits)?;

        let names: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        let here = Store::new(self.host, self.layout, limits).measure(&names)?;
        let all = ids.iter().zip(&sizes).zip(here);
        let missing = all.filter(|(_, here)| here.is_none());
        let missing: Vec<(&str, u64)> = missing
            .map(|((id, object), _)| (*id, object.size))
            .collect();
        let mut rest = missing.as_slice();
        while !rest.is_empty() {
            let (now, later) = rest.split_at(how_many(rest));
            let ids: Vec<&str> = now.iter().map(|(id, _)| *id).collect();
            let pack = self.ask("pack-objects", &PACK_FROM_BOTH, &lines(&ids))?;
            if let Err(error) = self.ask("index-pack", &["index-pack", "--stdin"], &pack) {
                self.check_store()?;
                return Err(error);
            }
            rest = later;
        }
        Ok(Filled::Yes)
    }

    /// The kind and the size of each object. One of the two repositories has it.
    fn measure(&mut self, ids: &[&str]) -> Result<Vec<Size>, TransportError> {
        let printed = self.ask("cat-file", &MEASURE_FROM_BOTH, &lines(ids))?;
        let text = String::from_utf8_lossy(&printed);
        let sizes = text.lines().map(Size::read);
        let sizes: Option<Vec<_>> = sizes.collect();
        let sizes = sizes.filter(|sizes| sizes.len() == ids.len());
        let operation = "cat-file";
        Ok(sizes.ok_or(StoreError::Unexpected { operation })?)
    }

    /// Refuses more files than the store reads of such a commit, or larger ones (ARCHITECTURE section 7.2). Files in the
    /// history count too.
    fn check_limits(
        &mut self,
        wanted: Wanted<'_>,
        ids: &[&str],
        sizes: &[Size],
        limits: Limits,
    ) -> Result<(), TransportError> {
        let too_large = |limit| {
            let commit = wanted.commit.clone();
            Err(StoreError::TooLarge { commit, limit }.into())
        };
        let files = || ids.iter().zip(sizes).filter(|(_, object)| object.is_file);
        let count = files().count();
        if wanted.name.is_ledger() {
            let bytes = files().map(|(_, file)| file.size);
            let bytes = bytes.fold(0, u64::saturating_add);
            return if count > limits.ledger_files {
                too_large(limits.ledger_files as u64)
            } else if bytes > limits.ledger_bytes {
                too_large(limits.ledger_bytes)
            } else {
                Ok(())
            };
        }
        if count > limits.session_files {
            return too_large(limits.session_files as u64);
        }
        let most = MAX_CANONICAL_BYTES as u64;
        let is_large = |size: u64| size > most.min(limits.transcript_bytes);
        if !files().any(|(_, file)| is_large(file.size)) {
            // Right for a transcript and for any other file.
            return Ok(());
        }
        let trees = ids.iter().zip(sizes).filter(|(_, object)| object.is_tree);
        let transcripts = self.transcripts(&trees.map(|(id, _)| *id).collect::<Vec<_>>())?;
        for (id, file) in files() {
            let limit = match transcripts.contains(*id) {
                true => limits.transcript_bytes,
                false => most,
            };
            if file.size > limit {
                return too_large(limit);
            }
        }
        Ok(())
    }

    /// The IDs of the files that these trees have under the name of a transcript. One that has another name too is among
    /// them.
    fn transcripts(&mut self, trees: &[&str]) -> Result<BTreeSet<String>, TransportError> {
        let names: Vec<String> = trees
            .iter()
            .map(|tree| format!("{tree}:{TRANSCRIPT}"))
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let printed = self.ask("cat-file", &MEASURE_FROM_BOTH, &lines(&names))?;
        let text = String::from_utf8_lossy(&printed);
        if text.lines().count() != names.len() {
            let operation = "cat-file";
            return Err(StoreError::Unexpected { operation }.into());
        }
        // For a tree without one the line says that it is missing.
        let there = names.into_iter().zip(text.lines());
        let there = there.filter(|(_, line)| Size::read(line).is_some_and(|object| object.is_file));
        let there: Vec<&str> = there.map(|(name, _)| name).collect();
        if there.is_empty() {
            return Ok(BTreeSet::new());
        }
        let listed = self.ask("rev-list", &LIST_FROM_BOTH, &lines(&there))?;
        let listed = String::from_utf8_lossy(&listed);
        Ok(listed.lines().map(str::to_string).collect())
    }

    /// What a command on the store printed that has to succeed.
    fn ask(
        &mut self,
        operation: &'static str,
        args: &[&str],
        stdin: &[u8],
    ) -> Result<Vec<u8>, TransportError> {
        let output = self.host.git(Repo::Store, args, stdin)?;
        match output.status {
            0 => Ok(output.stdout),
            status => Err(failed(operation, status).into()),
        }
    }
}

/// How many objects from the first one on go into one pack: at least one.
fn how_many(objects: &[(&str, u64)]) -> usize {
    let mut bytes = 0u64;
    let fits = |(_, size): &&(&str, u64)| {
        bytes = bytes.saturating_add(*size);
        bytes <= BYTES_AT_ONCE
    };
    objects.iter().take_while(fits).count().max(1)
}

fn lines(ids: &[&str]) -> Vec<u8> {
    let lines: Vec<String> = ids.iter().map(|id| format!("{id}\n")).collect();
    lines.concat().into_bytes()
}
