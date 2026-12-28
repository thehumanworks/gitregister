//! Which of the packs that have an index are damaged, and which of the indexes (ARCHITECTURE section 5.1; DECISIONS D96, point 7,
//! and D101, point 4). Nothing but a whole copy puts a damaged pack right. An index is made anew from its pack, which can be whole,
//! and beside a damaged one Git finds nothing of that pack, or something else than what is there.
//!
//! Git tells the two apart when it makes the index of the pack alone once more and compares the two, which writes nothing. `git
//! show-index` does not: it reads an index that lost its end, or that has a wrong ID or a wrong place in it. Nor does it help to ask
//! the store for each object: from a wrong place Git often reads what looks like an object.

use std::collections::BTreeSet;

use super::index::{INDEX_PACK, NOWHERE, said};
use super::pack::PACKS;
use super::unreached::entries_of;
use super::{Store, StoreError};
use crate::{Host, MAX_OUTPUT_BYTES};

/// With these words Git says of an index that it is not that of its pack. It looks at the pack only when it can read the index, and
/// compares the two at the end.
const OF_INDEX: [&str; 2] = ["Cannot open existing pack idx file ", "sha1 file "];

/// With these words Git says of a pack that it is not as it was written. Whatever else ends it can be a lack of memory or room.
const OF_PACK: [&str; 6] = [
    "early EOF",
    "pack has ",
    "pack is corrupted",
    "pack signature mismatch",
    "pack version ",
    "premature end of pack file",
];

/// What is damaged of the packs that have an index. Every path is one in the store.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BadPacks {
    /// The damaged packs whose index names one of the objects that were asked for, with the IDs of these.
    pub packs: Vec<(String, BTreeSet<String>)>,
    /// The indexes that are not those of their packs. Nobody knows what is in the packs, which can be whole.
    pub indexes: Vec<String>,
    /// The indexes of the packs with which Git did not get to the end for another reason, and what it said.
    pub undecided: Vec<(String, String)>,
}

impl<H: Host> Store<'_, H> {
    /// Asks Git about each pack. `lost` has the IDs of objects that cannot be read. Git reads every pack whole, so this is for a
    /// store that something is wrong with.
    pub fn bad_packs(&mut self, lost: &BTreeSet<String>) -> Result<BadPacks, StoreError> {
        let mut bad = BadPacks::default();
        for (pack, index) in self.packs_with_index()? {
            let format = format!("--object-format={}", self.object_format.as_str());
            let path = self.path(&pack);
            let args = [
                NOWHERE,
                INDEX_PACK,
                "--verify",
                &format,
                "--no-rev-index",
                &path,
            ];
            let output = self.git(&args, b"")?;
            if output.status == 0 {
                continue;
            }
            // Another Git can have packed the store meanwhile. What this program may not read says nothing of either.
            let there = match self.host.read_file(&self.path(&index), MAX_OUTPUT_BYTES) {
                Err(error) if error.is_not_found() => continue,
                there => there?,
            };
            let said = said(&output.stderr).unwrap_or_default();
            let is_of = |words: &[&str]| words.iter().any(|words| said.starts_with(words));
            if is_of(&OF_INDEX) {
                bad.indexes.push(index);
            } else if !is_of(&OF_PACK) {
                bad.undecided.push((index, said));
            } else {
                let named: BTreeSet<String> = self.ids_in(&there)?;
                let named: BTreeSet<String> = named.intersection(lost).cloned().collect();
                if !named.is_empty() {
                    bad.packs.push((pack, named));
                }
            }
        }
        Ok(bad)
    }

    /// Each pack that has an index, and the index. Git asks for no index that has no pack.
    fn packs_with_index(&mut self) -> Result<Vec<(String, String)>, StoreError> {
        let entries = entries_of(self.host.list_dir(&self.path(PACKS)))?;
        let names: BTreeSet<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        let packs = names.iter().filter_map(|name| name.strip_suffix(".pack"));
        let packs = packs.filter(|pack| names.contains(format!("{pack}.idx").as_str()));
        Ok(packs
            .map(|pack| {
                (
                    format!("{PACKS}/{pack}.pack"),
                    format!("{PACKS}/{pack}.idx"),
                )
            })
            .collect())
    }

    /// The IDs in an index that Git could open.
    fn ids_in(&mut self, index: &[u8]) -> Result<BTreeSet<String>, StoreError> {
        let format = format!("--object-format={}", self.object_format.as_str());
        let output = self.git(&["show-index", &format], index)?;
        let text = String::from_utf8_lossy(&output.stdout);
        // `<offset> <id>`, and more in a newer index.
        let ids = text.lines().filter_map(|line| line.split(' ').nth(1));
        Ok(ids.map(str::to_string).collect())
    }
}
