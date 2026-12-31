//! The files of the sessions that a session started, and the other files of a Codex thread. The adapters say where they can
//! lie, and this module looks there. No file is read before it is known to lie in a folder where its agent keeps transcripts.

use std::collections::BTreeMap;

use register_adapters::{
    Candidate, Format, Limits, Moment, Name, codex_transcripts, detect, entries, sub_session,
    sub_sessions,
};
use register_core::drain::Fault;
use register_core::ids::SessionKey;
use register_host::{EntryKind, Host, HostError};

use super::folders::{Folders, resolved};
use crate::antigravity::whole_beside;
use crate::place::list;

/// How much of a file is read to find out whose it is. Nearly always the first is enough.
pub const STARTS: [u64; 2] = [64 * 1024, 1024 * 1024];

/// The same where the first line can be the longest that there is, and its line end.
const LONGEST_START: u64 = Limits::TRANSCRIPT.line.max_bytes as u64 + 1;

/// How the name of a file ends that Codex has compressed.
pub const PACKED: &str = ".zst";

/// The format of the transcripts of a provider. Any other program writes the format that anybody can write.
pub fn format_of(session: &SessionKey) -> Format {
    match session.provider() {
        "claude-code" => Format::ClaudeCodeJsonl,
        "codex" => Format::CodexJsonl,
        "pi" => Format::PiJsonl,
        "antigravity" => Format::AntigravityJsonl,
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

/// The names in a directory, each with its kind.
type Names = Vec<(String, EntryKind)>;

/// The places that a round has looked at.
#[derive(Default)]
pub struct Places {
    pub folders: Folders,
    /// Whether whoever reads the files unpacks those that Codex has compressed. A drain does not (DECISIONS D36).
    pub unpacks: bool,
    /// The files in a directory that all sessions share, by the session that started theirs.
    shared: BTreeMap<String, BTreeMap<SessionKey, Vec<Child>>>,
    /// The directories for days, which all threads of Codex share.
    days: BTreeMap<String, Names>,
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
                        let shared = self.by_parent(host, format, &directory, file)?;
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

    /// The files in a directory that name a session that started theirs. One that cannot be read or that leads out of the
    /// folders can be anybody's, and would keep every other session from being captured.
    fn by_parent(
        &mut self,
        host: &mut impl Host,
        format: Format,
        directory: &str,
        file: &Name,
    ) -> Result<BTreeMap<SessionKey, Vec<Child>>, HostError> {
        let mut found: BTreeMap<SessionKey, Vec<Child>> = BTreeMap::new();
        for name in names(host, directory, is_file)? {
            let path = format!("{directory}/{name}");
            if !file.matches(&name) || !self.folders.have(host, format, &path) {
                continue;
            }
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

    /// The files of the session whose file is said to be at `path`, the first part of the session first. A Codex thread can
    /// have several, in the directories of different days (FORMATS section 5.4). Of the two files of a conversation of
    /// Antigravity it is the one that is whole (section 5.5).
    pub fn parts(
        &mut self,
        host: &mut impl Host,
        session: &SessionKey,
        path: &str,
    ) -> Result<Vec<String>, Fault> {
        let format = format_of(session);
        if format == Format::AntigravityJsonl
            && let Some(whole) = whole_beside(host, path)
            && self.folders.have(host, format, &whole)
        {
            // One that the program has only begun is no transcript yet.
            let is_one =
                |lines: &[u8]| detect(lines, Limits::TRANSCRIPT).filter(|is| *is == format);
            let found = first_lines(host, format, &whole, LONGEST_START, is_one);
            if found.map_err(|_| Fault::Unreadable)?.is_some() {
                return Ok(vec![whole]);
            }
        }
        let alone = vec![path.to_string()];
        let Some((own, file)) = path.rsplit_once('/') else {
            return Ok(alone);
        };
        let today = Moment::from_seconds(host.now() / 1_000_000_000);
        let (Format::CodexJsonl, Some(today)) = (format, today) else {
            return Ok(alone);
        };
        let folders = self.folders.of(host, Format::CodexJsonl).to_vec();
        let homes = folders.iter().map(|folder| folder.home.as_str());
        let candidates = homes.flat_map(|home| codex_transcripts(session.native(), home, today));
        let mut candidates: Vec<Candidate> = candidates.collect();
        // Every name that the files of the thread can have. By another name it is none that belongs to others.
        let mut names: Vec<Name> = Vec::new();
        for name in candidates.iter().filter_map(|one| one.names.last()) {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        if !names.iter().any(|name| name.matches(file)) {
            return Ok(alone);
        }
        // Beside the file that is named, and where the program puts what somebody archives.
        let flat = folders
            .iter()
            .map(|folder| folder.path.as_str())
            .chain([own]);
        let flat: Vec<&str> = flat.collect();
        candidates.extend(flat.into_iter().flat_map(|directory| {
            names.iter().map(|name| Candidate {
                directory: directory.to_string(),
                names: vec![name.clone()],
            })
        }));

        let mut found: Vec<(String, String)> = Vec::new();
        let real = resolved(host, path);
        for candidate in candidates {
            let files = self.files_of_days(host, candidate);
            for file in files.map_err(|_| Fault::Unreadable)?.0 {
                let at = resolved(host, &file);
                if found.iter().all(|(_, other)| *other != at) {
                    // The name that the event has is the one that is compared with the last capture.
                    let file = if at == real { path.to_string() } else { file };
                    found.push((file, at));
                }
            }
        }
        let mut files: Vec<String> = found.into_iter().map(|(file, _)| file).collect();
        // A compressed file counts when there is no other form of it. Where nobody unpacks it the thread is then refused and not
        // taken without a part.
        let plain = files.clone();
        files.retain(|file| {
            let name = file.strip_suffix(PACKED);
            let name = name.and_then(|name| name.rsplit_once('/'));
            name.is_none_or(|(_, name)| {
                let is_twin =
                    |other: &String| other.rsplit_once('/').is_some_and(|(_, one)| one == name);
                !plain.iter().any(is_twin)
            })
        });
        if !self.unpacks && files.iter().all(|file| file.ends_with(PACKED)) {
            return Ok(alone);
        }
        let end = format!("-{}.jsonl", session.native());
        let unpacks = self.unpacks;
        files.sort_by_key(|file| {
            let plain = file.strip_suffix(PACKED).filter(|_| unpacks);
            !plain.unwrap_or(file).ends_with(&end)
        });
        Ok(files)
    }

    /// The files at a candidate whose directories are listed once in a round, and how many entries were looked at for them.
    pub fn files_of_days(
        &mut self,
        host: &mut impl Host,
        candidate: Candidate,
    ) -> Result<(Vec<String>, usize), HostError> {
        let (mut found, mut looked) = (Vec::new(), 0);
        let Some((file, steps)) = candidate.names.split_last() else {
            return Ok((found, looked));
        };
        for directory in directories(host, candidate.directory, steps)? {
            if !self.days.contains_key(&directory) {
                let listing = list(host, &directory)?;
                let entries = listing.map_or(Vec::new(), |listing| listing.entries);
                let names = entries.into_iter().map(|entry| (entry.name, entry.kind));
                self.days.insert(directory.clone(), names.collect());
            }
            let names = self.days.get(&directory).map_or(&[][..], Vec::as_slice);
            looked += names.len().max(1);
            let names = names
                .iter()
                .filter(|(name, kind)| is_file(*kind) && file.matches(name));
            found.extend(names.map(|(name, _)| format!("{directory}/{name}")));
        }
        Ok((found, looked))
    }
}

/// The directories below `top` that the names lead to.
pub fn directories(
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

/// What the start of a file says about its session, or none when it is no transcript. At most `limit` bytes are read.
pub fn started(
    host: &mut impl Host,
    format: Format,
    path: &str,
    limit: u64,
) -> Result<Option<Started>, HostError> {
    first_lines(host, format, path, limit, |lines| {
        let entries = entries(format, lines, Limits::TRANSCRIPT).ok()?;
        let header = entries.header();
        Some(Started {
            session: header.session.clone(),
            parent: header.parent.clone(),
        })
    })
}

/// What `says` finds in the first lines of a file, which are read in larger steps until it finds something.
fn first_lines<T>(
    host: &mut impl Host,
    format: Format,
    path: &str,
    limit: u64,
    says: impl Fn(&[u8]) -> Option<T>,
) -> Result<Option<T>, HostError> {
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
        if let Some(found) = says(lines) {
            return Ok(Some(found));
        }
        // Codex says it in the first line and nowhere else.
        if is_whole || (format == Format::CodexJsonl && !lines.is_empty()) {
            break;
        }
    }
    Ok(None)
}

pub fn is_file(kind: EntryKind) -> bool {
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
