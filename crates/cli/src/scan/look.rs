//! What the transcripts say, read one after another and without the lock (ARCHITECTURE section 5.10): which sessions worked in this
//! repository, and since when. Of a file nothing else is kept, and of a session of elsewhere only that there is one.

use std::collections::{BTreeMap, BTreeSet};

use register_adapters::{AdapterError, Format, Known, Limits, facts_known, is_compressed};
use register_core::drain::Parsed;
use register_core::event::AbsolutePath;
use register_core::ids::{SessionKey, Time};
use register_core::scan::{Bound, is_inside};
use register_host::unpack::{Unpacked, unpack};
use register_host::{Host, HostError};

use super::files::{Found, Transcript};
use crate::drain::folders::resolved;
use crate::drain::places::{PACKED, Places};
use crate::drain::scan_captures::{Wanted, recorded};
use crate::drain::{Around, is_only_begun};
use crate::import::captured;
use crate::machine::Machine;
use crate::worktrees;

/// How many files were refused, by reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Refused {
    pub too_large: u64,
    /// Codex has compressed it, and there is no `zstd` to unpack it with.
    pub compressed: u64,
    pub unreadable: u64,
    pub newer: u64,
}

/// What the look found.
#[derive(Debug, Default)]
pub struct Looked {
    pub opened: u64,
    /// Those that were changed last before the bound.
    pub not_opened: u64,
    pub refused: Refused,
    /// The sessions that worked only elsewhere.
    pub elsewhere: u64,
    /// When each session of this repository began that is left out because that was before the bound.
    pub before: Vec<Time>,
    /// The others.
    pub wanted: Vec<Wanted>,
}

/// Why a file says nothing.
#[derive(Clone, Copy)]
enum Silent {
    /// The agent has only begun to write it, or it went since it was listed.
    Nothing,
    TooLarge,
    Compressed,
    Unreadable,
    Newer,
}

/// What a file says.
struct Said {
    session: SessionKey,
    /// The first time in it.
    first: Option<Time>,
    /// Whether the session worked in this repository, as far as this file says.
    is_here: bool,
}

/// What the files of a session say together.
struct Session {
    first: Option<Time>,
    is_here: bool,
    /// Those that say it, each with the time of its last change.
    files: Vec<(u64, String)>,
}

impl Session {
    fn add(&mut self, said: &Said) {
        self.first = [self.first, said.first].into_iter().flatten().min();
        self.is_here |= said.is_here;
    }
}

/// Reads the files that can say something from the bound on.
pub fn look<H: Machine>(
    host: &mut H,
    around: &mut Around<'_>,
    found: Found,
    bound: Bound,
    program: &str,
) -> Result<Looked, String> {
    let mut looked = Looked::default();
    // What leads out of the folders of an agent is not looked at, and nobody is told where it is.
    looked.refused.unreadable = (found.outside + found.unreadable) as u64;
    let mut places = Places::default();
    places.unpacks = true;
    let mut sessions: BTreeMap<SessionKey, Session> = BTreeMap::new();
    // Where the files are that were read, or that somebody was told of.
    let mut done = BTreeSet::new();
    for file in without_twins(found.files) {
        if !file.can_be_within(bound) {
            looked.not_opened += 1;
            continue;
        }
        looked.opened += 1;
        done.insert(resolved(host, &file.path));
        match read(host, around, &mut places, file.format, &file.path) {
            Ok(said) => {
                let session = sessions.entry(said.session.clone()).or_insert(Session {
                    first: said.first,
                    is_here: false,
                    files: Vec::new(),
                });
                session.add(&said);
                session.files.push((file.modified, file.path));
            }
            Err(silent) => looked.refused.count(silent),
        }
    }
    let mut here = Vec::new();
    for (key, mut session) in sessions {
        if session.is_here && key.provider() == "codex" {
            add_parts(host, around, &mut places, &done, &key, &mut session);
        }
        match session.is_here {
            true => here.push((key, session)),
            false => looked.elsewhere += 1,
        }
    }
    let is_before = |session: &Session| session.first.is_some_and(|first| !bound.takes(first));
    let before = here.iter().filter(|(_, session)| is_before(session));
    let before: BTreeSet<&SessionKey> = before.map(|(key, _)| key).collect();
    // The bound is about what nobody recorded. A session that the register has goes on being recorded.
    let recorded = recorded(host, around.layout, &before, program)?;
    for (key, session) in here {
        match session.first {
            Some(first) if !bound.takes(first) && !recorded.contains(&key) => {
                looked.before.push(first);
            }
            _ => looked.wanted.extend(wanted(host, around, key, session)),
        }
    }
    Ok(looked)
}

impl Refused {
    fn count(&mut self, silent: Silent) {
        let number = match silent {
            Silent::Nothing => return,
            Silent::TooLarge => &mut self.too_large,
            Silent::Compressed => &mut self.compressed,
            Silent::Unreadable => &mut self.unreadable,
            Silent::Newer => &mut self.newer,
        };
        *number += 1;
    }
}

/// The files without the compressed ones of which the plain one is still there.
fn without_twins(files: Vec<Transcript>) -> Vec<Transcript> {
    let name = |path: &str| path.rsplit('/').next().unwrap_or_default().to_string();
    let plain: BTreeSet<String> = files.iter().map(|file| name(&file.path)).collect();
    let mut files = files;
    files.retain(|file| {
        let name = name(&file.path);
        let twin = name.strip_suffix(PACKED);
        twin.is_none_or(|twin| !plain.contains(twin))
    });
    files
}

/// Reads one file.
fn read<H: Host>(
    host: &mut H,
    around: &mut Around<'_>,
    places: &mut Places,
    format: Format,
    path: &str,
) -> Result<Said, Silent> {
    // It can lead somewhere else than when it was listed.
    if !places.folders.have(host, format, path) {
        return Err(Silent::Unreadable);
    }
    let limit = u64::try_from(around.config.max_bytes).unwrap_or(u64::MAX);
    let bytes = host.read_file(path, limit).map_err(|error| match error {
        HostError::FileTooLarge { .. } => Silent::TooLarge,
        error if error.is_not_found() => Silent::Nothing,
        _ => Silent::Unreadable,
    })?;
    let bytes = match is_compressed(&bytes) {
        true => match unpack(host, &bytes, limit) {
            Unpacked::Bytes(bytes) => bytes,
            Unpacked::NoProgram => return Err(Silent::Compressed),
            Unpacked::TooLarge => return Err(Silent::TooLarge),
            Unpacked::Failed => return Err(Silent::Unreadable),
        },
        false => bytes,
    };
    let known = Known {
        path: Some(path),
        ..Known::default()
    };
    let facts = facts_known(format, &bytes, Limits::TRANSCRIPT, known);
    let facts = facts.map_err(|error| match error {
        AdapterError::TooManyEntries { .. } => Silent::TooLarge,
        AdapterError::Newer => Silent::Newer,
        error
            if by_its_name(format, path).is_some_and(|key| is_only_begun(&bytes, &key, &error)) =>
        {
            Silent::Nothing
        }
        _ => Silent::Unreadable,
    })?;
    let directories = facts.directories.items.iter().map(|one| one.to_string());
    let edited = facts.edits.items.iter().map(|edit| edit.path.to_string());
    // Mostly the directories say it.
    let is_here = works_here(host, around, directories.collect())
        || works_here(host, around, edited.collect());
    Ok(Said {
        session: facts.session,
        first: facts.times.map(|times| times.started),
        is_here,
    })
}

/// Whether one of these places is in a worktree, by where it leads now.
fn works_here(host: &mut impl Host, around: &mut Around<'_>, places: BTreeSet<String>) -> bool {
    let places: Vec<String> = places
        .into_iter()
        .filter(|path| path.starts_with('/'))
        .collect();
    let real = worktrees::resolve(host, &places, &mut around.paths);
    real.iter().any(|path| is_inside(path, &around.worktrees))
}

/// The session that a file is of by its name alone.
fn by_its_name(format: Format, path: &str) -> Option<SessionKey> {
    let name = path.rsplit('/').next()?;
    let name = name
        .strip_suffix(PACKED)
        .unwrap_or(name)
        .strip_suffix(".jsonl")?;
    match format {
        Format::ClaudeCodeJsonl => SessionKey::new(&format!("claude-code:{name}")),
        // After the time stands the ID, which has 36 signs.
        Format::CodexJsonl => {
            let id = name.get(name.len().checked_sub(36)?..)?;
            SessionKey::new(&format!("codex:{id}"))
        }
        Format::GenericJsonl | Format::AntigravityJsonl | Format::PiJsonl => None,
    }
}

/// Adds what the other files of a Codex thread say, which can lie in the directories of days before the bound (FORMATS section 5.4).
fn add_parts<H: Host>(
    host: &mut H,
    around: &mut Around<'_>,
    places: &mut Places,
    done: &BTreeSet<String>,
    key: &SessionKey,
    session: &mut Session,
) {
    let Some((_, path)) = session.files.first().cloned() else {
        return;
    };
    // Whoever captures the thread finds out what is wrong with its files.
    let parts = places.parts(host, key, &path).unwrap_or_default();
    for part in parts {
        if !done.contains(&resolved(host, &part))
            && let Ok(said) = read(host, around, places, Format::CodexJsonl, &part)
        {
            session.add(&said);
        }
    }
}

/// How to capture a session: from the file of the last capture if that is one of them, or else from the one that was changed last.
fn wanted(
    host: &mut impl Machine,
    around: &Around<'_>,
    key: SessionKey,
    session: Session,
) -> Option<Wanted> {
    let state = format!(
        "{}/state/captured/{}",
        around.layout.register(),
        key.id().as_str()
    );
    let before = match captured(host, &state) {
        Some(Parsed::Known(captured)) => Some(captured.path),
        Some(Parsed::Newer) | None => None,
    };
    let last = session.files.iter().max();
    let files = &session.files;
    let known = files.iter().find(|(_, path)| Some(path) == before.as_ref());
    let (modified, path) = known.or(last)?;
    // A time that no record can have is far in the future.
    let modified = Time::new(modified / 1_000_000_000).or(Time::new(host.now() / 1_000_000_000))?;
    Some(Wanted {
        session: key,
        transcript: AbsolutePath::new(path)?,
        modified,
    })
}
