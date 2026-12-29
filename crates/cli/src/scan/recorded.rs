//! Transcripts that are looked for because this clone captured them before (ARCHITECTURE section 5.10).

use std::collections::BTreeSet;

use register_adapters::Format;
use register_core::drain::Parsed;
use register_core::scan::Bound;
use register_host::{EntryKind, Layout};

use super::files::{Found, Transcript};
use crate::drain::folders::Folders;
use crate::import::captured;
use crate::machine::Machine;
use crate::place::list;

/// Adds the files of recorded Codex threads that were changed since the bound. Codex goes on with a thread in the directory of the day on
/// which it began, and those of the days before the bound were not listed. Which files a thread has is in `state/captured/`; where that
/// cannot be read, nothing is added.
pub fn add_recorded(machine: &mut impl Machine, layout: &Layout, found: &mut Found, bound: Bound) {
    if bound == Bound::All {
        return;
    }
    let directory = format!("{}/state/captured", layout.register());
    let Ok(Some(listing)) = list(machine, &directory) else {
        return;
    };
    let mut folders = Folders::default();
    let mut known: BTreeSet<String> = found.files.iter().map(|file| file.path.clone()).collect();
    for entry in listing.entries {
        let capture = captured(machine, &format!("{directory}/{}", entry.name));
        let Some(Parsed::Known(capture)) = capture else {
            continue;
        };
        let parts = capture.parts.into_iter().map(|part| part.path);
        for path in std::iter::once(capture.path).chain(parts) {
            let is_new = !known.contains(&path);
            if !is_new || !folders.have(machine, Format::CodexJsonl, &path) {
                continue;
            }
            let Ok(on_disk) = machine.target_metadata(&path) else {
                continue;
            };
            let file = Transcript {
                path: path.clone(),
                format: Format::CodexJsonl,
                size: on_disk.size,
                modified: on_disk.modified,
            };
            if on_disk.kind == EntryKind::File && file.can_be_within(bound) {
                known.insert(path);
                found.files.push(file);
            }
        }
    }
}
