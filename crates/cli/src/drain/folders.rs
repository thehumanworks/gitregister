//! The folders where the agents keep transcripts. A drain reads none that lies elsewhere (ARCHITECTURE section 7.2): the
//! path of a transcript comes from an event, and a file can be a link.

use std::collections::BTreeMap;

use register_adapters::{Format, own_directories, transcript_folders};
use register_host::{Host, HostError, Look};

use crate::antigravity;
use crate::real_paths::RealPaths;

/// A folder of an agent.
#[derive(Debug, Clone)]
pub struct Folder {
    /// The own directory of the agent that has it.
    pub home: String,
    pub path: String,
    /// Where that leads.
    real: String,
}

/// The folders of a format.
#[derive(Default)]
struct Known {
    folders: Vec<Folder>,
    /// The path of another one whose file system does not answer.
    silent: Option<String>,
}

/// The folders that a round has asked for, by the name of the format.
#[derive(Default)]
pub struct Folders {
    known: BTreeMap<&'static str, Known>,
}

impl Folders {
    /// The folders for transcripts of a format, whether they are there or not, and each once. None for a format that no
    /// single agent writes, and not one that does not answer.
    pub fn of(&mut self, host: &mut impl Host, format: Format) -> &[Folder] {
        &self.look(host, format).folders
    }

    /// The path of a folder for transcripts of a format that does not answer, if there is one.
    pub fn silent(&mut self, host: &mut impl Host, format: Format) -> Option<String> {
        self.look(host, format).silent.clone()
    }

    fn look(&mut self, host: &mut impl Host, format: Format) -> &Known {
        self.known.entry(format.as_str()).or_insert_with(|| {
            let (homes, names) = match format {
                // Its transcripts lie among other files of its own. The adapters name no folder, because none is searched
                // for them (DECISIONS D60).
                Format::AntigravityJsonl => {
                    let home = antigravity::home(host).into_iter().collect();
                    (home, &antigravity::PROGRAMS[..])
                }
                _ => {
                    let homes = own_directories(format, |name| host.env(name));
                    (homes, transcript_folders(format))
                }
            };
            let mut known = Known::default();
            for home in homes {
                for name in names {
                    let path = format!("{}/{name}", home.trim_end_matches('/'));
                    let Some(real) = resolved(host, &path) else {
                        known.silent = Some(path);
                        continue;
                    };
                    // For a user without a home directory it is often `/dev/null`, below which there is nothing to list.
                    if is_below_a_file(host, &path) {
                        continue;
                    }
                    if known.folders.iter().all(|folder| folder.real != real) {
                        known.folders.push(Folder {
                            home: home.clone(),
                            path,
                            real,
                        });
                    }
                }
            }
            known
        })
    }

    /// Whether a file lies below one of them when every link is followed, or would if it was there. None when a file system does
    /// not answer, so that nobody knows. Such a file is not opened: that could wait without an end.
    pub fn have(&mut self, host: &mut impl Host, format: Format, path: &str) -> Option<bool> {
        let real = resolved(host, path)?;
        let is_below = |folder: &Folder| {
            let rest = real.strip_prefix(folder.real.trim_end_matches('/'));
            rest.is_some_and(|rest| rest.starts_with('/'))
        };
        let known = self.look(host, format);
        let is_inside = known.folders.iter().any(is_below);
        (is_inside || known.silent.is_none()).then_some(is_inside)
    }
}

fn is_below_a_file(host: &mut impl Host, path: &str) -> bool {
    let kind = std::io::ErrorKind::NotADirectory;
    matches!(host.metadata(path), Err(HostError::Io { kind: found, .. }) if found == kind)
}

/// Where a path leads now. What an earlier look found may have been exchanged since. None when a file system does not answer.
pub fn resolved(host: &mut impl Host, path: &str) -> Option<String> {
    match host.look_each(&[path]).pop()? {
        Look::At(real) => Some(real),
        Look::Silent => None,
        Look::Link(_) | Look::Missing => RealPaths::default().place(host, path).answered(),
    }
}

/// An error when a file system does not answer at `path`, where the next call could wait without an end. A path with a link
/// that an agent or a person made goes through here before it is listed or read.
pub fn answers(host: &mut impl Host, path: &str) -> Result<(), HostError> {
    match host.look_each(&[path]).pop() {
        Some(Look::Silent) | None => Err(silent(path)),
        Some(_) => Ok(()),
    }
}

/// The error of a place that does not answer.
pub fn silent(path: &str) -> HostError {
    HostError::Io {
        operation: "look at",
        path: path.to_string(),
        kind: std::io::ErrorKind::TimedOut,
        code: None,
    }
}

#[cfg(test)]
mod tests {
    use register_host::fake::FakeHost;

    use super::*;

    // REQ-CAPTURE-008: whether a file is in a folder is not known when the file does not answer, or when it is in none that
    // answers and there is another folder.
    #[test]
    fn a_place_that_never_answers_is_in_no_folder_for_certain() {
        let mut host = FakeHost::new();
        host.env.insert("HOME".to_string(), "/me".to_string());
        host.env
            .insert("CLAUDE_CONFIG_DIR".to_string(), "/moved".to_string());
        for file in ["/me/.claude/projects/p/a", "/net/projects/p/a", "/else/a"] {
            host.write_file_atomic(file, b"x").unwrap();
        }
        let away = (
            "/me/.claude/projects/p/away".to_string(),
            "/net".to_string(),
        );
        host.links
            .extend([("/moved".to_string(), "/net".to_string()), away]);
        for (is_gone, expected) in [
            (false, [Some(true), Some(true), Some(true), Some(false)]),
            (true, [Some(true), None, None, None]),
        ] {
            if is_gone {
                host.silent.insert("/net".to_string());
            }
            let mut folders = Folders::default();
            let files = [
                "/me/.claude/projects/p/a",
                "/me/.claude/projects/p/away/projects/p/a",
                "/net/projects/p/a",
                "/else/a",
            ];
            let found = files.map(|file| folders.have(&mut host, Format::ClaudeCodeJsonl, file));
            assert_eq!(found, expected);
            let silent = folders.silent(&mut host, Format::ClaudeCodeJsonl);
            assert_eq!(silent.is_some(), is_gone);
            // Another agent has its own folders.
            let codex = folders.have(&mut host, Format::CodexJsonl, "/else/a");
            assert_eq!(codex, Some(false));
        }
        assert_eq!(host.waiting, [""; 0]);
    }

    // REQ-NFR-008, ARCHITECTURE section 7.2: by where a file is, whatever the path to it looks like.
    #[test]
    fn a_file_is_in_a_folder_by_its_real_place() {
        let mut host = FakeHost::new();
        host.env.insert("HOME".to_string(), "/me".to_string());
        host.env
            .insert("CLAUDE_CONFIG_DIR".to_string(), "/moved".to_string());
        for file in [
            "/me/.claude/projects/p/a.jsonl",
            "/me/.claude/projects.old/a.jsonl",
            "/me/.codex/sessions/2026/01/01/a.jsonl",
            "/real/projects/p/a.jsonl",
            "/else/a.jsonl",
        ] {
            host.write_file_atomic(file, b"x").unwrap();
        }
        for (link, target) in [
            ("/moved", "/real"),
            ("/me/.claude/projects/out.jsonl", "/else/a.jsonl"),
            ("/me/.claude/projects/away", "/else"),
            ("/else/in.jsonl", "/me/.claude/projects/p/a.jsonl"),
            ("/me/.claude/projects/other", "/real/projects/p"),
        ] {
            host.links.insert(link.to_string(), target.to_string());
        }
        let mut folders = Folders::default();
        let claude = Format::ClaudeCodeJsonl;
        for (path, is_inside) in [
            ("/me/.claude/projects/p/a.jsonl", true),
            ("/moved/projects/p/a.jsonl", true),
            ("/real/projects/p/a.jsonl", true),
            ("/me/.claude/projects/other/a.jsonl", true),
            ("/else/in.jsonl", true),
            // One that is gone is judged by its place.
            ("/me/.claude/projects/p/gone.jsonl", true),
            ("/else/gone.jsonl", false),
            ("/me/.claude/projects/away/gone.jsonl", false),
            ("/me/.claude/projects/out.jsonl", false),
            ("/me/.claude/projects/away/a.jsonl", false),
            ("/me/.claude/projects/../projects.old/a.jsonl", false),
            ("/me/.claude/projects.old/a.jsonl", false),
            ("/me/.claude/projects", false),
            ("/me/.codex/sessions/2026/01/01/a.jsonl", false),
        ] {
            let found = folders.have(&mut host, claude, path);
            assert_eq!(found, Some(is_inside), "{path}");
        }
        let codex = "/me/.codex/sessions/2026/01/01/a.jsonl";
        let mut has = |format| folders.have(&mut host, format, codex);
        assert_eq!(has(Format::CodexJsonl), Some(true));
        assert_eq!(has(Format::GenericJsonl), Some(false));
        assert_eq!(folders.of(&mut host, claude).len(), 2);
        // Two names of one folder are one.
        host.env
            .insert("CLAUDE_CONFIG_DIR".to_string(), "/me/.claude/".to_string());
        assert_eq!(Folders::default().of(&mut host, claude).len(), 1);
    }
}
