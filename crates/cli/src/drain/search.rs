//! The search for the transcript of a session that only the marker of a commit names (ARCHITECTURE section 5.2, "A named
//! session that is not here yet"), in every folder where its agent keeps transcripts.

use register_adapters::{Candidate, Format, Moment, Name, claude_transcripts, codex_transcripts};
use register_core::ids::SessionKey;
use register_host::{EntryKind, Host, HostError};

use super::folders::Folder;
use super::places::{PACKED, Places, STARTS, directories, format_of, is_file, started};
use crate::place::{list, there};

/// How many entries of directories one search looks at. With more the session counts as not found.
pub const MAX_LOOKED: usize = 50_000;

/// The first file that says that it is of the session, the likely places first and then every folder. When there is none it
/// can be a file that has the right name and cannot be read, or else one that leads out of the folders: that one was not read. At most `most` entries of
/// directories are looked at, beside those of the likely places.
pub fn find(
    places: &mut Places,
    host: &mut impl Host,
    session: &SessionKey,
    worktree: &str,
    most: usize,
) -> Result<Option<String>, HostError> {
    let format = format_of(session);
    if matches!(format, Format::AntigravityJsonl | Format::PiJsonl) {
        // Antigravity files lack the worktree (D60). Pi IDs can recur across projects, so the hook gives the path.
        return Ok(None);
    }
    let folders = places.folders.of(host, format).to_vec();
    let mut search = Search {
        session,
        looked: 0,
        unread: None,
        outside: None,
    };
    let today = Moment::from_seconds(host.now() / 1_000_000_000);
    for candidate in likely(session, &folders, worktree, today) {
        if let Some(found) = search.at(places, host, candidate)? {
            return Ok(Some(found));
        }
    }
    search.looked = 0;
    for folder in folders {
        let entries = match list(host, &folder.path) {
            Err(HostError::TooManyEntries { .. }) => break,
            found => found?.map_or(Vec::new(), |listing| listing.entries),
        };
        search.looked += entries.len();
        let is_dir = |kind| matches!(kind, EntryKind::Dir | EntryKind::Link);
        let names = entries.into_iter().filter(|entry| is_dir(entry.kind));
        let names: Vec<String> = names.map(|entry| entry.name).collect();
        for candidate in everywhere(host, session, &folder, names) {
            if search.looked >= most {
                return Ok(search.other());
            }
            match search.at(places, host, candidate) {
                Ok(Some(found)) => return Ok(Some(found)),
                Ok(None) => {}
                // It is of another project or another day, and is no reason to give up.
                Err(_) => search.looked += 1,
            }
        }
    }
    Ok(search.other())
}

/// Where the first file of a session lies as a rule.
fn likely(
    session: &SessionKey,
    folders: &[Folder],
    worktree: &str,
    today: Option<Moment>,
) -> Vec<Candidate> {
    let mut homes: Vec<&str> = folders.iter().map(|folder| folder.home.as_str()).collect();
    homes.dedup();
    let of = |home: &str| match (format_of(session), today) {
        (Format::ClaudeCodeJsonl, _) => claude_transcripts(session.native(), worktree, home),
        (Format::CodexJsonl, Some(today)) => codex_transcripts(session.native(), home, today),
        _ => Vec::new(),
    };
    let mut candidates: Vec<Candidate> = homes.into_iter().flat_map(of).collect();
    // One that goes on with a thread is not its beginning.
    candidates.retain(|one| !matches!(one.names.last(), Some(Name::Around { .. }) | None));
    candidates
}

/// The places of a session's file in a folder that has the directories `names`: in that of any project, or in that of any
/// day, the latest first.
fn everywhere(
    host: &mut impl Host,
    session: &SessionKey,
    folder: &Folder,
    names: Vec<String>,
) -> Vec<Candidate> {
    let candidate = |directory: String, names: Vec<Name>| Candidate { directory, names };
    if format_of(session) == Format::ClaudeCodeJsonl {
        let below = claude_transcripts(session.native(), "", &folder.home);
        let of = |name: &String| {
            let directory = format!("{}/{name}", folder.path);
            let rest = below.iter().filter_map(|one| one.names.get(1..));
            let rest = rest.map(move |rest| candidate(directory.clone(), rest.to_vec()));
            rest.collect::<Vec<_>>()
        };
        return names.iter().flat_map(of).collect();
    }
    let any = || Name::Pattern {
        prefix: String::new(),
        suffix: String::new(),
    };
    let mut days = Vec::new();
    for year in names {
        let year = format!("{}/{year}", folder.path);
        // What cannot be listed is left out, as below.
        days.extend(directories(host, year, &[any(), any()]).unwrap_or_default());
    }
    days.reverse();
    // The directory for archived files has no days.
    days.push(folder.path.clone());
    let file = Name::Pattern {
        prefix: "rollout-".to_string(),
        suffix: format!("-{}.jsonl", session.native()),
    };
    let day = |directory| candidate(directory, vec![file.clone()]);
    days.into_iter().map(day).collect()
}

/// A search for the file of a session.
struct Search<'s> {
    session: &'s SessionKey,
    /// How many entries of directories it has looked at.
    looked: usize,
    /// A file with the right name that cannot be read.
    unread: Option<String>,
    /// One that leads out of the folders.
    outside: Option<String>,
}

impl Search<'_> {
    /// What there is when no file says that it is of the session.
    fn other(self) -> Option<String> {
        self.unread.or(self.outside)
    }

    /// The first file at a candidate that says that it is of the session.
    fn at(
        &mut self,
        places: &mut Places,
        host: &mut impl Host,
        candidate: Candidate,
    ) -> Result<Option<String>, HostError> {
        let format = format_of(self.session);
        for path in self.files(places, host, candidate)? {
            if !places.folders.have(host, format, &path) {
                self.outside.get_or_insert(path);
                continue;
            }
            match started(host, format, &path, STARTS[1]) {
                Ok(Some(started)) if started.session == *self.session => return Ok(Some(path)),
                Ok(_) => {}
                Err(error) if error.is_not_found() => {}
                Err(_) => {
                    self.unread.get_or_insert(path);
                }
            }
        }
        Ok(None)
    }

    fn files(
        &mut self,
        places: &mut Places,
        host: &mut impl Host,
        candidate: Candidate,
    ) -> Result<Vec<String>, HostError> {
        if let Some((Name::Exact(file), steps)) = candidate.names.split_last() {
            // It is asked for by its name, because the directory of a project can have thousands of others.
            let mut found = Vec::new();
            for directory in directories(host, candidate.directory, steps)? {
                self.looked += 1;
                let path = format!("{directory}/{file}");
                let kind = there(host.metadata(&path))?.map(|metadata| metadata.kind);
                found.extend(kind.filter(|kind| is_file(*kind)).map(|_| path));
            }
            return Ok(found);
        }
        let (mut found, looked) = places.files_of_days(host, candidate)?;
        self.looked += looked;
        // Nothing here can unpack a file.
        found.retain(|path| !path.ends_with(PACKED));
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use register_host::fake::FakeHost;

    use super::*;

    const CODEX: &str = "0197a5b2-0000-7000-8000-000000000001";

    fn key(text: &str) -> SessionKey {
        SessionKey::new(text).unwrap()
    }

    fn claude(id: &str) -> String {
        format!(
            "{{\"type\":\"user\",\"uuid\":\"u\",\"sessionId\":\"{id}\",\"message\":{{\"role\":\"user\",\"content\":\"x\"}}}}\n"
        )
    }

    fn codex() -> String {
        format!("{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{CODEX}\"}}}}\n")
    }

    fn host(files: &[(&str, String)]) -> FakeHost {
        let mut host = FakeHost::new();
        host.now = 1_800_000_000_000_000_000;
        host.env.insert("HOME".to_string(), "/me".to_string());
        for (path, text) in files {
            host.write_file_atomic(path, text.as_bytes()).unwrap();
        }
        host
    }

    fn found(host: &mut FakeHost, session: &str, most: usize) -> Option<String> {
        find(&mut Places::default(), host, &key(session), "/w", most).unwrap()
    }

    // REQ-LINK-008: Pi lets different projects use the same custom ID. Only a session event can identify the file.
    #[test]
    fn pi_never_guesses_a_file_from_the_session_id() {
        let path = "/me/.pi/agent/sessions/--other--/2026-05-01T00-00-00-000Z_daily.jsonl";
        let header = r#"{"type":"session","version":3,"id":"daily","timestamp":"2026-05-01T00:00:00.000Z","cwd":"/other"}"#;
        let mut host = host(&[(path, format!("{header}\n"))]);
        let before = host.calls;
        assert_eq!(found(&mut host, "pi:daily", 99), None);
        assert_eq!(host.calls, before);
    }

    // REQ-LINK-008 (DECISIONS D42): in the directory of any project, in either folder, and by what the file says.
    #[test]
    fn a_claude_session_is_found_in_the_directory_of_another_project() {
        let files = [
            ("/me/.claude/projects/-a/s.jsonl", claude("other")),
            ("/me/.claude/projects/-b/s.jsonl", claude("s")),
            ("/me/.claude/projects/-b/t.jsonl", claude("t")),
            ("/me/.claude/projects.old/-b/u.jsonl", claude("u")),
        ];
        let mut host = host(&files);
        let at = Some(files[1].0.to_string());
        assert_eq!(found(&mut host, "claude-code:s", 99), at);
        assert_eq!(found(&mut host, "claude-code:u", 99), None);
        assert_eq!(found(&mut host, "claude-code:none", 99), None);
        assert_eq!(found(&mut host, "other:s", 99), None);
        host.env
            .insert("CLAUDE_CONFIG_DIR".to_string(), "/moved".to_string());
        assert_eq!(found(&mut host, "claude-code:s", 99), at);
        // The likely place comes first.
        let own = "/moved/projects/-w/s.jsonl";
        host.write_file_atomic(own, claude("s").as_bytes()).unwrap();
        assert_eq!(found(&mut host, "claude-code:s", 99).as_deref(), Some(own));
    }

    // REQ-LINK-008, REQ-NFR-004: two entries of the folder, and one file asked for in each.
    #[test]
    fn a_search_ends_at_its_bound() {
        let mut host = host(&[
            ("/me/.claude/projects/-a/x.jsonl", claude("x")),
            ("/me/.claude/projects/-b/s.jsonl", claude("s")),
        ]);
        assert!(found(&mut host, "claude-code:s", 4).is_some());
        assert_eq!(found(&mut host, "claude-code:s", 3), None);
        assert_eq!(found(&mut host, "claude-code:s", 0), None);
    }

    // REQ-LINK-008: a day that the ID does not say, and the folder of archived threads.
    #[test]
    fn a_codex_thread_is_found_on_any_day_and_in_the_archive() {
        let session = format!("codex:{CODEX}");
        let name = format!("rollout-2026-05-01T00-00-00-{CODEX}.jsonl");
        for path in [
            format!("/me/.codex/sessions/2026/05/01/{name}"),
            format!("/me/.codex/archived_sessions/{name}"),
        ] {
            let mut host = host(&[
                (path.as_str(), codex()),
                ("/me/.codex/sessions/2027/01/02/rollout-x.jsonl", codex()),
            ]);
            assert_eq!(found(&mut host, &session, 99), Some(path));
            assert_eq!(found(&mut host, &session, 2), None);
        }
    }

    // REQ-LINK-008, REQ-NFR-004: the newest day comes first, so the bound leaves out the oldest.
    #[test]
    fn a_search_for_a_codex_thread_begins_with_the_newest_day() {
        let day = |day: &str| {
            let name = format!("rollout-{}T00-00-00-{CODEX}.jsonl", day.replace('/', "-"));
            format!("/me/.codex/sessions/{day}/{name}")
        };
        let days = ["2025/12/31", "2026/05/01", "2026/05/02"].map(day);
        let files = days.each_ref().map(|path| (path.as_str(), codex()));
        let session = format!("codex:{CODEX}");
        for count in 1..=days.len() {
            let mut host = host(&files[..count]);
            let newest = days[count - 1].clone();
            assert_eq!(found(&mut host, &session, 99), Some(newest));
        }
    }

    // REQ-NFR-008, ARCHITECTURE section 7.2: a link out of the folder is said, so that the caller can tell of it, and its file
    // is not opened. One that leads to nothing is none.
    #[test]
    fn a_file_outside_the_folders_is_not_read() {
        let mut host = host(&[
            ("/me/.claude/projects/-a/x.jsonl", claude("x")),
            ("/else/s.jsonl", claude("s")),
        ]);
        let link = "/me/.claude/projects/-a/s.jsonl";
        host.links
            .insert(link.to_string(), "/else/s.jsonl".to_string());
        assert_eq!(found(&mut host, "claude-code:s", 99).as_deref(), Some(link));
        let places = &mut Places::default();
        let format = Format::ClaudeCodeJsonl;
        assert!(!places.folders.have(&mut host, format, link));
    }

    // REQ-LINK-008 (ARCHITECTURE section 5.3, DECISIONS D102): a file with the right name that cannot be read is that of the session as
    // far as anybody knows, and does not end the search. One that says so itself comes first, and one outside the folders last.
    #[test]
    fn a_file_that_cannot_be_read_is_found_last() {
        let at = |project: &str| format!("/me/.claude/projects/{project}/s.jsonl");
        // The likely place of the session, a link out of the folders, and two of other projects.
        let [likely, link, unread, readable] = ["-w", "-a", "-b", "-c"].map(at);
        for (are_there, expected) in [
            (&[&likely, &link, &unread, &readable][..], Some(&readable)),
            (&[&likely, &link, &unread], Some(&likely)),
            (&[&link, &unread], Some(&unread)),
            (&[&link], Some(&link)),
            (&[], None),
        ] {
            let mut host = host(&[
                ("/me/.claude/projects/-a/x.jsonl", claude("x")),
                ("/else/s.jsonl", claude("s")),
            ]);
            for path in are_there {
                if **path == readable {
                    host.write_file_atomic(path, claude("s").as_bytes())
                        .unwrap();
                } else if **path == link {
                    host.links.insert(link.clone(), "/else/s.jsonl".to_string());
                } else {
                    // Its name is that of a file, and to read it fails.
                    let file = host.metadata("/else/s.jsonl").unwrap();
                    host.create_dir(path).unwrap();
                    host.metadata.insert(path.to_string(), file);
                }
            }
            assert_eq!(found(&mut host, "claude-code:s", 99).as_ref(), expected);
        }
    }
}
