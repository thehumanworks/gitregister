//! The folders where the agents keep transcripts. A drain reads none that lies elsewhere (ARCHITECTURE section 7.2): the
//! path of a transcript comes from an event, and a file can be a link.

use std::collections::BTreeMap;

use register_adapters::{Format, own_directories, pi_session_directory, transcript_folders};
use register_host::{Host, HostError};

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

/// The folders that a round has asked for, by the name of the format.
#[derive(Default)]
pub struct Folders {
    known: BTreeMap<&'static str, Vec<Folder>>,
}

impl Folders {
    /// The folders for transcripts of a format, whether they are there or not, and each once. None for a format that no
    /// single agent writes.
    pub fn of(&mut self, host: &mut impl Host, format: Format) -> &[Folder] {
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
            let mut folders: Vec<Folder> = Vec::new();
            for home in homes {
                for name in names {
                    let path = format!("{}/{name}", home.trim_end_matches('/'));
                    // For a user without a home directory it is often `/dev/null`, below which there is nothing to list.
                    if is_below_a_file(host, &path) {
                        continue;
                    }
                    let real = RealPaths::default().of(host, &path);
                    if folders.iter().all(|folder| folder.real != real) {
                        folders.push(Folder {
                            home: home.clone(),
                            path,
                            real,
                        });
                    }
                }
            }
            folders
        })
    }

    /// Whether a file lies below one of them when every link is followed, or would if it was there.
    pub fn have(&mut self, host: &mut impl Host, format: Format, path: &str) -> bool {
        let real = resolved(host, path);
        let is_below = |folder: &Folder| {
            let rest = real.strip_prefix(folder.real.trim_end_matches('/'));
            rest.is_some_and(|rest| rest.starts_with('/'))
        };
        if self.of(host, format).iter().any(is_below) {
            return true;
        }
        // Pi also accepts a flat session directory. Only the environment can name one.
        // A hook cannot expand what we trust, even through a symlink.
        if format == Format::PiJsonl
            && let Some(directory) = pi_session_directory(|name| host.env(name))
            && let Some((parent, _)) = real.rsplit_once('/')
        {
            return !parent.is_empty() && parent == resolved(host, &directory);
        }
        false
    }
}

fn is_below_a_file(host: &mut impl Host, path: &str) -> bool {
    let kind = std::io::ErrorKind::NotADirectory;
    matches!(host.metadata(path), Err(HostError::Io { kind: found, .. }) if found == kind)
}

/// Where a path leads now. What an earlier look found may have been exchanged since.
pub fn resolved(host: &mut impl Host, path: &str) -> String {
    match host.resolve(path) {
        Ok(real) => real,
        Err(_) => RealPaths::default().of(host, path),
    }
}

#[cfg(test)]
mod tests {
    use register_host::fake::FakeHost;

    use super::*;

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
            assert_eq!(folders.have(&mut host, claude, path), is_inside, "{path}");
        }
        let codex = "/me/.codex/sessions/2026/01/01/a.jsonl";
        assert!(folders.have(&mut host, Format::CodexJsonl, codex));
        assert!(!folders.have(&mut host, Format::GenericJsonl, codex));
        assert_eq!(folders.of(&mut host, claude).len(), 2);
        // Two names of one folder are one.
        host.env
            .insert("CLAUDE_CONFIG_DIR".to_string(), "/me/.claude/".to_string());
        assert_eq!(Folders::default().of(&mut host, claude).len(), 1);
    }

    // REQ-NFR-008, REQ-CAPTURE-004: only Pi's session roots, and none added by a hook or a symlink.
    #[test]
    fn pi_uses_the_default_and_explicit_session_roots() {
        let mut host = FakeHost::new();
        for (name, value) in [
            ("HOME", "/me"),
            ("PI_CODING_AGENT_DIR", "/agent"),
            ("PI_CODING_AGENT_SESSION_DIR", "/archive/"),
        ] {
            host.env.insert(name.into(), value.into());
        }
        for file in ["/archive/t_id.jsonl", "/else/t_id.jsonl"] {
            host.write_file_atomic(file, b"").unwrap();
        }
        host.links
            .insert("/archive/out".into(), "/else/t_id.jsonl".into());
        let mut folders = Folders::default();
        let pi = Format::PiJsonl;
        for (path, ok) in [
            ("/me/.pi/agent/sessions/--code--/t_id.jsonl", true),
            ("/agent/sessions/--code--/t_id.jsonl", true),
            ("/archive/t_id.jsonl", true),
            ("/archive/out", false),
            ("/archive/other/private.jsonl", false),
            ("/agent/extensions/gitregister.js", false),
            ("/me/.pi/agent/sessions.old/t_id.jsonl", false),
            ("/else/t_id.jsonl", false),
        ] {
            assert_eq!(folders.have(&mut host, pi, path), ok, "{path}");
        }
        assert!(!folders.have(&mut host, Format::CodexJsonl, "/archive/t_id.jsonl"));
        for root in ["", "relative", "/", "/archive/.."] {
            host.env
                .insert("PI_CODING_AGENT_SESSION_DIR".into(), root.into());
            assert!(!Folders::default().have(&mut host, pi, "/else/t_id.jsonl"));
        }
    }
}
