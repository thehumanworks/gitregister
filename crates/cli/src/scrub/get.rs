//! Find and redact each current snapshot once. A failed look can never turn a network fault into a deletion (D57).

use crate::config::Config;
use crate::machine::Machine;
use crate::sync::leaving;
use crate::{advice, import, redact, source};
use register_core::capture::Settings;
use register_core::ids::SnapshotId;
use register_core::ledger::{Ledger, SessionState};
use register_core::sync::purge::Waiting;
use register_core::sync::scrub::{self, Item};
use register_host::{Layout, Limits, Locked, SessionManifests, Store};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Read<'a> {
    pub layout: &'a Layout,
    pub state: &'a SessionState,
    pub program: &'a str,
    pub lock: Option<Locked>,
    pub config: &'a Config,
    pub source: Option<&'a str>,
    pub ledger: &'a Ledger,
}

impl Read<'_> {
    pub(super) fn limits(&self) -> Limits {
        Limits {
            transcript_bytes: u64::try_from(self.config.max_bytes).unwrap_or(u64::MAX),
            ..Limits::default()
        }
    }

    pub(super) fn items(
        &self,
        machine: &mut impl Machine,
        remotes: &[Waiting],
    ) -> Result<Vec<Item>, String> {
        let session = self.state.session();
        let mut items = BTreeMap::new();
        let file = self
            .source
            .and_then(|path| source::read(machine, path, self.config.max_bytes).ok());
        let source = self.source.zip(file.as_deref());
        let of_store = |error| advice::of_store(&error, self.program);
        let refs = leaving::refs(machine, self.layout, session.id()).map_err(of_store)?;
        let commits: BTreeSet<_> = refs.into_iter().map(|(_, commit)| commit).collect();
        for commit in commits {
            let tree = Store::new(machine, self.layout, self.limits())
                .read_session_at(session, &commit)
                .map_err(of_store)?;
            self.read(machine, &tree, source, &mut items)?;
        }
        if let Some((_, bytes)) = source {
            for id in self.state.current() {
                if !items.contains_key(id)
                    && let Some(entry) = self.state.entries(id).first()
                    && let Some(prefix) = scrub::plain_prefix(entry, bytes)
                {
                    items.insert(id.clone(), self.redact(entry, prefix, source)?);
                }
            }
        }
        let mut failed = Vec::new();
        if let Some(lock) = self.lock {
            for one in remotes {
                if items.len() == self.state.current().len() {
                    break;
                }
                if lock == Locked::Unsupported {
                    return Err("This file system has no locks. Scrub the session in a clone with locks so that a purge cannot cross the fetch.".to_string());
                }
                let opened = crate::sync::scrubbing::before_fetch(
                    machine,
                    self.layout,
                    session,
                    self.ledger,
                    self.program,
                )?;
                let result = self.fetch(machine, &one.remote, lock);
                let read = match result {
                    Ok(Some(tree)) => self.read(machine, &tree, source, &mut items),
                    Ok(None) => Ok(()),
                    Err(problem) => {
                        failed.push(format!("{}: {problem}", one.remote.as_str()));
                        Ok(())
                    }
                };
                // The fetched commit never becomes a ref of this clone, also when validation fails.
                self.remove(machine, lock)?;
                if opened {
                    crate::sync::scrubbing::after_fetch(
                        machine,
                        self.layout,
                        session,
                        self.program,
                    )?;
                }
                read?;
            }
        }
        if !failed.is_empty() && items.len() != self.state.current().len() {
            return Err(format!(
                "Not every current snapshot could be obtained. {} Run '{} scrub {}' again when the remote answers.",
                failed.join(" "),
                self.program,
                session.as_str()
            ));
        }
        for id in self.state.current() {
            items
                .entry(id.clone())
                .or_insert_with(|| Item::missing(id, self.lock.is_none()));
        }
        Ok(items.into_values().collect())
    }

    fn read(
        &self,
        machine: &mut impl Machine,
        tree: &SessionManifests,
        source: Option<(&str, &[u8])>,
        items: &mut BTreeMap<SnapshotId, Item>,
    ) -> Result<(), String> {
        for id in tree.snapshots() {
            if items.contains_key(id) || !self.state.current().contains(id) {
                continue;
            }
            let entry = tree.manifest(id).map(|one| one.entry());
            let entry=entry.filter(|entry|self.state.entries(id).contains(entry))
                .ok_or_else(||format!("The ledger does not describe a snapshot of this session. Check it with '{} verify'.",self.program))?;
            let mut store = Store::new(machine, self.layout, self.limits());
            let bytes = store
                .read_transcript(tree, id)
                .map_err(|e| advice::of_store(&e, self.program))?;
            if let Some(bytes) = bytes {
                items.insert(id.clone(), self.redact(entry, &bytes, source)?);
            }
        }
        Ok(())
    }

    fn redact(
        &self,
        entry: &register_core::record::SessionEntry,
        bytes: &[u8],
        source: Option<(&str, &[u8])>,
    ) -> Result<Item, String> {
        let settings = Settings {
            rules: &self.config.rules,
            limits: redact::limits(self.config),
            worktrees: &[],
        };
        scrub::redact(entry, bytes, source, &settings, import::read::facts)
            .map_err(|e| advice::of_refusal(&e))
    }
}
