//! The files of the sessions that a session started. The adapters say where they can lie (`sub_sessions`), and this module
//! looks there.

use std::collections::BTreeMap;

use register_adapters::{
    Format, Limits, Moment, Name, claude_transcripts, codex_transcripts, entries, own_directory,
    sub_session, sub_sessions,
};
use register_core::drain::Fault;
use register_core::ids::SessionKey;
use register_host::{EntryKind, Host, HostError};

use crate::place::list;

/// How much of a file is read to find out whose it is. Nearly always the first is enough.
const STARTS: [u64; 2] = [64 * 1024, 1024 * 1024];

/// How the name of a file ends that Codex has compressed.
const PACKED: &str = ".zst";

/// The format of the transcripts of a provider. Any other program writes the format that anybody can write.
pub fn format_of(session: &SessionKey) -> Format {
    match session.provider() {
        "claude-code" => Format::ClaudeCodeJsonl,
        "codex" => Format::CodexJsonl,
        _ => Format::GenericJsonl,
    }
}

/// What the start of a transcript says.
#[derive(Clone)]
pub struct Started {
    pub session: SessionKey,
    /// The session that started this one.
    pub parent: Option<SessionKey>,
}

/// A file that can be that of a session that another one started.
#[derive(Clone)]
pub struct Child {
    pub path: String,
    /// Which session it is by its place alone. What is in the file decides.
    pub guess: Option<SessionKey>,
}

/// The places that a round has looked at.
#[derive(Default)]
pub struct Places {
    /// The files in a directory that all sessions share, by the session that started theirs.
    shared: BTreeMap<String, BTreeMap<SessionKey, Vec<Child>>>,
}

impl Places {
    /// The files, in the order of their places and names, of the sessions that `session` can have started, whose own file
    /// is at `path`.
    pub fn children(
        &mut self,
        host: &mut impl Host,
        format: Format,
        session: &SessionKey,
        path: &str,
    ) -> Result<Vec<Child>, Fault> {
        // A directory that is not there holds nothing. Any other failure, also that it has more entries than are read,
        // must not look like a session that started fewer.
        let found = self.look(host, format, session, path);
        found.map_err(|_| Fault::Unreadable)
    }

    fn look(
        &mut self,
        host: &mut impl Host,
        format: Format,
        session: &SessionKey,
        path: &str,
    ) -> Result<Vec<Child>, HostError> {
        let today = Moment::from_seconds(host.now() / 1_000_000_000);
        let mut found = Vec::new();
        for place in today.map_or(Vec::new(), |today| sub_sessions(format, path, today)) {
            let Some((file, steps)) = place.names.split_last() else {
                continue;
            };
            for directory in directories(host, place.directory, steps)? {
                if format == Format::CodexJsonl {
                    if !self.shared.contains_key(&directory) {
                        let shared = by_parent(host, format, &directory, file)?;
                        self.shared.insert(directory.clone(), shared);
                    }
                    let shared = self.shared.get(&directory);
                    let children = shared.and_then(|shared| shared.get(session));
                    found.extend(children.into_iter().flatten().cloned());
                    continue;
                }
                let names = names(host, &directory, is_file)?.into_iter();
                found.extend(names.filter(|name| file.matches(name)).map(|name| Child {
                    path: format!("{directory}/{name}"),
                    guess: sub_session(format, session, &name),
                }));
            }
        }
        Ok(found)
    }
}

/// The transcript of a session that only the marker of a commit in `worktree` names (ARCHITECTURE section 5.3): the first
/// file at the places that the adapter knows that says it is of that session.
pub fn find(
    host: &mut impl Host,
    session: &SessionKey,
    worktree: &str,
) -> Result<Option<String>, HostError> {
    let format = format_of(session);
    let Some(own) = own_directory(format, |name| host.env(name)) else {
        return Ok(None);
    };
    let today = Moment::from_seconds(host.now() / 1_000_000_000);
    let candidates = match (format, today) {
        (Format::ClaudeCodeJsonl, _) => claude_transcripts(session.native(), worktree, &own),
        (Format::CodexJsonl, Some(today)) => codex_transcripts(session.native(), &own, today),
        _ => Vec::new(),
    };
    for candidate in candidates {
        let Some((file, steps)) = candidate.names.split_last() else {
            continue;
        };
        // One that goes on with a thread is not its beginning.
        if matches!(file, Name::Around { .. }) {
            continue;
        }
        for directory in directories(host, candidate.directory, steps)? {
            for name in names(host, &directory, is_file)? {
                // Nothing here can unpack a file.
                if !file.matches(&name) || name.ends_with(PACKED) {
                    continue;
                }
                let path = format!("{directory}/{name}");
                match started(host, format, &path, STARTS[1]) {
                    Ok(Some(started)) if started.session == *session => return Ok(Some(path)),
                    Ok(_) => {}
                    Err(error) if error.is_not_found() => {}
                    Err(error) => return Err(error),
                }
            }
        }
    }
    Ok(None)
}

/// The directories below `top` that the names lead to.
fn directories(
    host: &mut impl Host,
    top: String,
    steps: &[Name],
) -> Result<Vec<String>, HostError> {
    let mut found = vec![top];
    for step in steps {
        let mut next = Vec::new();
        for directory in found {
            match step {
                Name::Exact(name) => next.push(format!("{directory}/{name}")),
                step => {
                    let names = names(host, &directory, |kind| kind == EntryKind::Dir)?.into_iter();
                    let names = names.filter(|name| step.matches(name));
                    next.extend(names.map(|name| format!("{directory}/{name}")));
                }
            }
        }
        found = next;
    }
    Ok(found)
}

/// The files in a directory that name a session that started theirs. One that cannot be read can be anybody's, and would
/// keep every other session from being captured.
fn by_parent(
    host: &mut impl Host,
    format: Format,
    directory: &str,
    file: &Name,
) -> Result<BTreeMap<SessionKey, Vec<Child>>, HostError> {
    let mut found: BTreeMap<SessionKey, Vec<Child>> = BTreeMap::new();
    for name in names(host, directory, is_file)? {
        if !file.matches(&name) {
            continue;
        }
        let path = format!("{directory}/{name}");
        if let Ok(Some(Started {
            session,
            parent: Some(parent),
        })) = started(host, format, &path, STARTS[1])
        {
            let guess = Some(session);
            found.entry(parent).or_default().push(Child { path, guess });
        }
    }
    Ok(found)
}

/// What the start of a file says about its session, or none when it is no transcript. At most `limit` bytes are read.
pub fn started(
    host: &mut impl Host,
    format: Format,
    path: &str,
    limit: u64,
) -> Result<Option<Started>, HostError> {
    let sizes = STARTS.into_iter().filter(|size| *size < limit);
    for size in sizes.chain([limit]) {
        let start = host.read_start(path, size)?;
        let is_whole = u64::try_from(start.len()).is_ok_and(|length| length < size);
        let end = match is_whole {
            true => Some(start.len()),
            // The last line can be cut.
            false => start
                .iter()
                .rposition(|byte| *byte == b'\n')
                .map(|at| at + 1),
        };
        let lines = end.and_then(|end| start.get(..end)).unwrap_or_default();
        if let Ok(entries) = entries(format, lines, Limits::TRANSCRIPT) {
            let header = entries.header();
            return Ok(Some(Started {
                session: header.session.clone(),
                parent: header.parent.clone(),
            }));
        }
        // Codex says it in the first line and nowhere else.
        if is_whole || (format == Format::CodexJsonl && !lines.is_empty()) {
            break;
        }
    }
    Ok(None)
}

fn is_file(kind: EntryKind) -> bool {
    matches!(kind, EntryKind::File | EntryKind::Link)
}

/// The names in a directory of the entries of a kind, or none when it is not there.
fn names(
    host: &mut impl Host,
    directory: &str,
    is_wanted: fn(EntryKind) -> bool,
) -> Result<Vec<String>, HostError> {
    let listing = list(host, directory)?;
    let entries = listing.map_or(Vec::new(), |listing| listing.entries);
    let wanted = entries.into_iter().filter(|entry| is_wanted(entry.kind));
    Ok(wanted.map(|entry| entry.name).collect())
}
