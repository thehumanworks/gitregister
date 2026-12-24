//! What a transcript says, by its adapter.

use std::collections::BTreeSet;

use register_adapters::{Format, Limits, detect, entries, facts as read_facts};
use register_core::capture::{Exclude, Facts};
use register_core::ids::SessionKey;
use register_host::Host;
use register_kernel::redact::Redacted;

use crate::real_paths::RealPaths;

/// The format and the session of a file, by its first lines and before redaction.
pub fn header(bytes: &[u8], asked: Option<&str>) -> Result<(Format, SessionKey), String> {
    let limits = Limits::TRANSCRIPT;
    let format = match asked {
        Some(name) => Format::parse(name).map_err(|error| format!("{error}."))?,
        // A file of no known format is measured by the one that anybody can write.
        None => detect(bytes, limits).unwrap_or(Format::GenericJsonl),
    };
    let entries = entries(format, bytes, limits);
    let entries = entries.map_err(|error| format!("the file cannot be imported: {error}."))?;
    Ok((format, entries.header().session.clone()))
}

/// The facts of a redacted transcript, as a capture asks for them.
pub fn facts(format: &str, transcript: &Redacted) -> Option<Facts> {
    let format = Format::parse(format).ok()?;
    let facts = read_facts(format, transcript.as_bytes(), Limits::TRANSCRIPT).ok()?;
    let directories = facts.directories.items.iter();
    Some(Facts {
        session: facts.session,
        parent: facts.parent,
        provider: facts.provider,
        times: facts.times.map(|times| (times.started, times.ended)),
        prompts: facts.prompts,
        responses: facts.responses,
        tools: facts.tools,
        tokens: facts.tokens,
        directories: directories.map(|one| one.to_string()).collect(),
        has_more_directories: facts.directories.left_out > 0,
        // What a call wrote whose result was not looked for is not known.
        has_more_files: facts.edits.left_out > 0 || facts.unpaired > 0,
        files: facts
            .edits
            .items
            .into_iter()
            .map(|edit| edit.path)
            .collect(),
        title: facts.title,
        prompt: facts.prompt,
    })
}

/// Whether the session changed a file that is excluded, by its name in the transcript or by where that leads now. The
/// names are those of the source, because redaction can change a name, and all that leaves here is yes or no.
pub fn is_excluded(
    host: &mut impl Host,
    bytes: &[u8],
    format: Format,
    exclude: &Exclude,
    worktrees: &[String],
    paths: &mut RealPaths,
) -> bool {
    if exclude.is_empty() {
        return false;
    }
    let Ok(entries) = entries(format, bytes, Limits::TRANSCRIPT) else {
        return false;
    };
    let roots: Vec<String> = exclude
        .roots()
        .iter()
        .map(|root| paths.of(host, root))
        .collect();
    let exclude = exclude.with_real_roots(&roots);
    let mut places = BTreeSet::new();
    for entry in entries {
        let directory = entry.cwd.as_deref();
        for file in entry.files.iter() {
            if exclude.matches(file, directory, worktrees) {
                return true;
            }
            places.extend(Exclude::places(file, directory, worktrees));
        }
    }
    let mut places = places.iter();
    places.any(|place| exclude.matches(&paths.of(host, place), None, worktrees))
}

/// Refuses a provider that is not the one of the file. `stated` has gone through redaction.
pub fn check_provider(asked: Option<&str>, stated: &str) -> Result<(), String> {
    match asked {
        Some(asked) if asked != stated => Err(format!(
            "--provider says '{asked}', and the file says '{stated}'. Leave the option out, or name the file of the session that you mean."
        )),
        _ => Ok(()),
    }
}
