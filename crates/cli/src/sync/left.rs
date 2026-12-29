//! What is said of a purged session that is not known to be gone from this clone (ARCHITECTURE section 5.6).

use register_host::{Layout, Locked, MOST_KEEPERS, Unreached};

use super::leaving::open_here;
use crate::fetch::fail;
use crate::machine::Machine;
use crate::output::{Answer, integer};
use crate::shell;

/// Says that the store has something which is not gitregister's to keep, what keeps it, and what to do. Whose content it is
/// nobody knows, so that is not said. Without locks nothing was deleted, so nobody knows what would keep it either.
pub fn kept_by(layout: &Layout, unreached: &Unreached, lock: Locked, program: &str) -> String {
    if lock == Locked::Unsupported {
        return format!(
            "the store of this clone holds objects that are under no ref of gitregister, and they may be content of the session. This file system has no locks, so another command can be using them, and none was deleted. When no other gitregister or Git command is at work in this repository, run '{program} repair --nothing-running'."
        );
    }
    let store = layout.store();
    let mut sentences = vec![
        "the store of this clone holds objects that are under no ref of gitregister, and they may be content of the session."
            .to_string(),
    ];
    let named = |names: &[String]| {
        let more = match names.len() >= MOST_KEEPERS {
            true => " and perhaps others",
            false => "",
        };
        format!("{}{more}", names.join(", "))
    };
    if !unreached.refs.is_empty() {
        let refs = unreached.refs.iter();
        let names: Vec<String> = refs.clone().map(|(name, _)| shell::shown(name)).collect();
        sentences.push(format!(
            "Refs that gitregister neither reads nor deletes lead to some: {}.",
            named(&names)
        ));
        // Everything that they lead to was read by the `git gc` before this (DECISIONS D101).
        sentences.extend(refs.zip(&names).map(|((name, id), shown)| {
            format!(
                "If nothing needs {shown}, delete it with: {}; everything that only it leads to goes with the next run then, also what is not of this session (to keep that, run first: {}).",
                shell::delete_ref(layout, name, Some(id)),
                shell::keep_ref(layout, name)
            )
        }));
    }
    if !unreached.files.is_empty() {
        sentences.push(format!(
            "Files there keep some: {}. A HEAD or a reflog names a commit, and '.promisor' says that Git keeps the whole of a pack that came from a partial clone. Remove each of them that nothing else needs, and let a HEAD name a branch again.",
            named(&unreached.files)
        ));
    }
    if unreached.refs.is_empty() && unreached.files.is_empty() {
        sentences.push(format!(
            "No ref there leads to them, so an index or another repository keeps them. Look in {store} for what is not of gitregister."
        ));
    }
    sentences.push("Then run the command again.".to_string());
    sentences.join(" ")
}

/// Adds to the answer of a command how many purged sessions are not known to be gone from this clone, a sentence for each, and
/// what went wrong when they were removed again.
pub fn tell(
    machine: &mut impl Machine,
    layout: &Layout,
    problems: Vec<String>,
    answer: &mut Answer,
    program: &str,
) -> Result<(), String> {
    let notes = open_here(machine, layout, program)?;
    let count = integer(notes.len() as u64);
    // The error, if there is one already, stays the last.
    let place = answer.json.iter().position(|(name, _)| name == "error");
    let place = place.unwrap_or(answer.json.len());
    answer
        .json
        .insert(place, ("purgingHere".to_string(), count));
    let mut sentences = problems;
    // One without a key has a sentence of its own.
    let sessions = notes
        .iter()
        .filter_map(|(_, note)| note.session().map(|session| (session, note.kind())));
    sentences.extend(sessions.map(|(session,kind)| {
        let session = session.as_str();
        if kind==register_core::sync::purge::Kind::Scrub{
            return format!("Content of {session} may still be in this clone. Run '{program} scrub {session}' again.");
        }
        format!(
            "{session} is purged, and it is not known that all of its content is gone from this clone: '{program} purge {session}' says why."
        )
    }));
    let all = match sentences.as_slice() {
        [] => return Ok(()),
        [one] => one.clone(),
        _ => format!("not done in this clone: {}", sentences.join(" ")),
    };
    fail(answer, sentences, all);
    Ok(())
}
