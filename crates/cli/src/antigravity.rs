//! What this program knows of Antigravity beside its transcripts (`docs/research/more-agents.md`): where it is, how it names
//! a conversation, and which of the two files of one is whole.

use register_adapters::full_beside;
use register_host::{EntryKind, Host};

/// The folders of the three programs in [`home`]. One that is there means that Antigravity is found, and below them the
/// transcripts lie.
pub const PROGRAMS: [&str; 3] = ["antigravity-cli", "antigravity", "antigravity-ide"];

/// The directory in the user's home that the three programs share. No variable is known that moves it.
pub fn home(host: &impl Host) -> Option<String> {
    let home = host.env("HOME").filter(|home| home.starts_with('/'))?;
    Some(format!("{}/.gemini", home.trim_end_matches('/')))
}

/// Whether one of the three programs has its folder.
pub fn is_there(host: &mut impl Host) -> bool {
    let home = home(host);
    PROGRAMS.iter().any(|program| {
        let folder = home.as_ref().map(|home| format!("{home}/{program}"));
        let found = folder.and_then(|folder| host.target_metadata(&folder).ok());
        found.is_some_and(|found| found.kind == EntryKind::Dir)
    })
}

/// The ID of a conversation as a session key has it, which is in lower case (FORMATS section 5.5), or none for a text that
/// is no UUID.
pub fn conversation(id: &str) -> Option<String> {
    let groups = id.split('-').map(|group| {
        let is_hex = group.bytes().all(|byte| byte.is_ascii_hexdigit());
        is_hex.then_some(group.len())
    });
    let is_uuid = groups.eq([8, 4, 4, 4, 12].map(Some));
    is_uuid.then(|| id.to_ascii_lowercase())
}

/// The file that has whole what the one at `path` cuts short, when it is a regular file beside it. Nobody named that file,
/// so no link is followed to it (ARCHITECTURE section 7.2).
pub fn whole_beside(host: &mut impl Host, path: &str) -> Option<String> {
    let (folder, name) = path.rsplit_once('/')?;
    let beside = format!("{folder}/{}", full_beside(name)?);
    let found = host.metadata(&beside);
    found
        .is_ok_and(|found| found.kind == EntryKind::File)
        .then_some(beside)
}
