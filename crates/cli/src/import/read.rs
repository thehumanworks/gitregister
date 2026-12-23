//! What a transcript says, by its adapter.

use register_adapters::{Format, Limits, detect, entries, facts as read_facts};
use register_core::capture::{Exclude, Facts};
use register_core::ids::SessionKey;
use register_kernel::redact::Redacted;

/// The format and the session of a file, by its first line and before redaction.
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
        first_prompt: facts.first_prompt,
    })
}

/// Whether the session changed a file that is excluded. The names are those of the source, because redaction can change
/// a name, and all that leaves here is yes or no.
pub fn is_excluded(bytes: &[u8], format: Format, exclude: &Exclude, worktrees: &[String]) -> bool {
    if exclude.is_empty() {
        return false;
    }
    let Ok(mut entries) = entries(format, bytes, Limits::TRANSCRIPT) else {
        return false;
    };
    entries.any(|entry| {
        let directory = entry.cwd.as_deref();
        let mut files = entry.files.iter();
        files.any(|file| exclude.matches(file, directory, worktrees))
    })
}

/// Refuses a provider that is not the one of the file. `stated` has gone through redaction.
pub fn check_provider(asked: Option<&str>, stated: &str) -> Result<(), String> {
    match asked {
        Some(asked) if asked != stated => Err(format!(
            "--provider says '{asked}', and the file says '{stated}'. Leave the option out, or correct the first line of the file."
        )),
        _ => Ok(()),
    }
}
