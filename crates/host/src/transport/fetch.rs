//! Fetching a commit into the store, so that the store has all of it by itself.
//!
//! Git leaves out of a fetch what the code repository already has: a record with the bytes of a file of the project, or a
//! ledger that somebody fetched by hand. So after each fetch the store is looked at alone, and what is missing is copied
//! from the code repository. When that does not have it either (a ledger that was fetched by hand without its history, or
//! into a clone that leaves files out), everything is fetched once more with that repository out of sight.

use register_core::event::RemoteName;
use register_core::ids::CommitId;
use register_core::sync::transport::{Ask, Offer, RemoteRef, What};

use super::{Place, Transport, TransportError, failed};
use crate::code_commands::{LIST_FROM_BOTH, MEASURE_FROM_BOTH, PACK_FROM_BOTH};
use crate::{Host, Limits, Locked, Repo, Store, StoreError};

/// How many bytes of objects go into one pack, unless one object alone is larger. It is well below what the host takes
/// from a program.
const BYTES_AT_ONCE: u64 = 64 * 1024 * 1024;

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
    /// The ref has another commit now, which does not contain this one. Look again.
    Moved,
    /// The remote does not have the ref any more.
    Missing,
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
        if lock == Locked::Busy {
            return Err(StoreError::Busy.into());
        }
        let place = self.prepare(remote)?;
        let commit = wanted.commit.clone();
        let offer = wanted.tip.cloned().map_or(Offer::Nothing, Offer::Tip);
        let output = self.run(&place, What::Fetch(wanted.name.clone(), offer))?;
        if output.status != 0 {
            // It can have sent all of a large ledger. The next run of the caller tries again.
            let words = place.words(&output);
            let ended = self.look_for(&place, wanted)?;
            return ended.ok_or(TransportError::NotFetched { commit, words });
        }
        if self.is_whole(wanted.commit, wanted.tip)? {
            return Ok(Fetched::Whole);
        }
        let missing = match self.fill(wanted, limits)? {
            Filled::Yes if self.is_whole(wanted.commit, wanted.tip)? => return Ok(Fetched::Whole),
            Filled::Yes => None,
            Filled::No(missing) => missing,
        };
        if let Some(ended) = self.look_for(&place, wanted)? {
            return Ok(ended);
        }
        // The code repository has a part of it, and Git took that for all of it. Now everything comes from the remote. The
        // status says nothing here; what the store has does.
        let everything = What::Fetch(wanted.name.clone(), Offer::Alone);
        self.run(&place, everything)?;
        if self.is_whole(wanted.commit, None)? {
            return Ok(Fetched::Whole);
        }
        let ended = self.look_for(&place, wanted)?;
        ended.ok_or(TransportError::Incomplete { commit, missing })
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

    /// Whether the store alone has a commit with its history, trees and files. Git goes through all of them, or through
    /// those that came after `tip`, which the store has. A commit-graph would answer for commits that are gone, so it is
    /// not asked.
    fn is_whole(
        &mut self,
        commit: &CommitId,
        tip: Option<&CommitId>,
    ) -> Result<bool, TransportError> {
        let mut args = vec![
            "-c",
            "core.commitGraph=false",
            "rev-list",
            "--objects",
            "--quiet",
            commit.as_str(),
        ];
        if let Some(tip) = tip {
            args.extend(["--not", tip.as_str()]);
        }
        Ok(self.host.git(Repo::Store, &args, b"")?.status == 0)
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
        check_limits(wanted, &sizes, limits)?;

        let names: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        let here = Store::new(self.host, self.layout, limits).measure(&names)?;
        let all = ids.iter().zip(&sizes).zip(here);
        let missing = all.filter(|(_, here)| here.is_none());
        let missing: Vec<(&str, u64)> = missing.map(|((id, (_, size)), _)| (*id, *size)).collect();
        let mut rest = missing.as_slice();
        while !rest.is_empty() {
            let (now, later) = rest.split_at(how_many(rest));
            let ids: Vec<&str> = now.iter().map(|(id, _)| *id).collect();
            let pack = self.ask("pack-objects", &PACK_FROM_BOTH, &lines(&ids))?;
            self.ask("index-pack", &["index-pack", "--stdin"], &pack)?;
            rest = later;
        }
        Ok(Filled::Yes)
    }

    /// Whether each object is a file, and its size. One of the two repositories has it.
    fn measure(&mut self, ids: &[&str]) -> Result<Vec<(bool, u64)>, TransportError> {
        let printed = self.ask("cat-file", &MEASURE_FROM_BOTH, &lines(ids))?;
        let text = String::from_utf8_lossy(&printed);
        let sizes = text.lines().map(|line| {
            let (kind, size) = line.split_once(' ')?;
            Some((kind == "blob", size.parse().ok()?))
        });
        let sizes: Option<Vec<_>> = sizes.collect();
        let sizes = sizes.filter(|sizes| sizes.len() == ids.len());
        let operation = "cat-file";
        Ok(sizes.ok_or(StoreError::Unexpected { operation })?)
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

/// Refuses more files or more bytes than the store reads of such a commit (ARCHITECTURE section 7.2). Files in the history
/// count too.
fn check_limits(
    wanted: Wanted<'_>,
    sizes: &[(bool, u64)],
    limits: Limits,
) -> Result<(), StoreError> {
    let files = sizes.iter().filter(|(is_file, _)| *is_file);
    let files: Vec<u64> = files.map(|(_, size)| *size).collect();
    let (count, bytes, most_bytes) = if wanted.name.is_ledger() {
        let bytes = files.iter().copied().fold(0, u64::saturating_add);
        (limits.ledger_files, bytes, limits.ledger_bytes)
    } else {
        // In a session the limit is for each transcript.
        let largest = files.iter().copied().max().unwrap_or_default();
        (limits.session_files, largest, limits.transcript_bytes)
    };
    let limit = if files.len() > count {
        count as u64
    } else if bytes > most_bytes {
        most_bytes
    } else {
        return Ok(());
    };
    Err(StoreError::TooLarge {
        commit: wanted.commit.clone(),
        limit,
    })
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
