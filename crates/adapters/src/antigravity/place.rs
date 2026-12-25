//! What the place of a transcript says: whose it is, which program wrote it, and where the whole one lies.

/// The folders between that of the conversation and the file.
const BETWEEN: [&str; 2] = [".system_generated", "logs"];
/// The programs of the family, by the folder below `~/.gemini` that each keeps its conversations in.
const CLIENTS: [(&str, &str); 3] = [
    ("antigravity-cli", "cli"),
    ("antigravity-ide", "ide"),
    ("antigravity", "app"),
];

/// The native session ID of the transcript at `path`: the name of the folder `<id>` in
/// `<id>/.system_generated/logs/<file>`, when it is a UUID. In lower case, so that one conversation has one key.
pub fn session_of_path(path: &str) -> Option<String> {
    let mut names = path.rsplit('/');
    names.next()?;
    let [between, logs] = BETWEEN;
    let is_there = names.next() == Some(logs) && names.next() == Some(between);
    let name = names.next().filter(|name| is_there && is_uuid(name))?;
    Some(name.to_ascii_lowercase())
}

/// The program that wrote the transcript at `path`: `cli`, `ide` or `app`. Of several folders with such a name the one
/// nearest to the file counts, because a home directory can have any name.
pub fn client_of_path(path: &str) -> Option<&'static str> {
    path.rsplit('/').skip(1).find_map(|folder| {
        let known = CLIENTS.iter().find(|(name, _)| *name == folder);
        known.map(|(_, client)| *client)
    })
}

/// The name of the file that has whole what the file `name` cuts short (`truncated_fields`), in the same folder. None for
/// a file that is whole itself, or that has another name.
pub fn full_beside(name: &str) -> Option<&'static str> {
    (name == "transcript.jsonl").then_some("transcript_full.jsonl")
}

/// True for the 36 characters of a UUID, of any version.
fn is_uuid(text: &str) -> bool {
    let groups = text.split('-').map(|group| {
        let is_hex = group.bytes().all(|byte| byte.is_ascii_hexdigit());
        is_hex.then_some(group.len())
    });
    groups.eq([8, 4, 4, 4, 12].map(Some))
}
