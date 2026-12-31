//! Bundled agent skills. Only an explicit install needs a machine (ARCHITECTURE §5.9).

use std::path::Path;

use register_host::{EntryKind, Host, HostError, Layout};
use register_render::terminal::Safe;

use crate::drain::git_directory;
use crate::install::agents::why_not;
use crate::output::Answer;
use crate::parse::Request;
use crate::place::there;
use crate::words::without_login;
use crate::{Machine, advice, table, text, with};

struct Skill {
    name: &'static str,
    purpose: &'static str,
    body: &'static str,
}

const HISTORY: Skill = Skill {
    name: "gitregister",
    purpose: "Recover intent behind a line or commit from local sessions",
    body: include_str!("../skills/gitregister/SKILL.md"),
};

const SKILLS: &[Skill] = &[
    HISTORY,
    Skill {
        name: "gitregister-setup",
        purpose: "Diagnose capture and preview setup",
        body: include_str!("../skills/gitregister-setup/SKILL.md"),
    },
];

/// Select a skill from the binary alone, even if the user has installed a different version.
pub fn run<M: Machine>(
    request: &Request<'_>,
    program: &str,
    open: impl FnOnce() -> Result<M, HostError>,
) -> Answer {
    let action = text(request.positionals.first()).unwrap_or("list");
    let name = text(request.positionals.get(1));
    let agent = text(request.values(&table::SKILL_AGENT).next());
    let usage = |why: &str| Answer::failed(format!("{why} Run '{program} help skills'."));
    if action != "install" && agent.is_some() {
        return usage("Only 'skills install' takes --agent.");
    }
    if action == "list" {
        if name.is_some() {
            return usage("'skills list' takes no skill name.");
        }
        let line = |skill: &Skill| Safe::escape(&format!("{:<19}{}", skill.name, skill.purpose));
        return Answer::done(SKILLS.iter().map(line).collect());
    }
    let name = name.unwrap_or(HISTORY.name);
    let Some(skill) = SKILLS.iter().find(|skill| skill.name == name) else {
        return Answer::failed(format!("No such skill. Run '{program} skills list'."));
    };
    match action {
        "load" => Answer::done(skill.body.lines().map(Safe::escape).collect()),
        "install" => {
            let claude = match agent {
                None | Some("codex") => false,
                Some("claude-code") => true,
                _ => return usage("Choose --agent codex or --agent claude-code."),
            };
            with(open(), program, |machine| {
                match install(machine, skill, claude, program) {
                    Ok(line) => Answer::done(vec![Safe::escape(&line)]),
                    Err(problem) => Answer::failed(problem),
                }
            })
        }
        _ => usage("Choose 'skills list', 'skills load' or 'skills install'."),
    }
}

/// Reject unsafe components before creating even the first directory.
fn destination(
    host: &mut impl Host,
    skill: &Skill,
    claude: bool,
    program: &str,
) -> Result<String, String> {
    let config = if claude {
        host.env_os("CLAUDE_CONFIG_DIR")
            .filter(|dir| !dir.is_empty())
    } else {
        None
    };
    let (variable, base, folder) = match config {
        Some(dir) => ("CLAUDE_CONFIG_DIR", dir.into_string().ok(), None),
        None => (
            "HOME",
            host.env("HOME"),
            Some(if claude { ".claude" } else { ".agents" }),
        ),
    };
    let valid = |dir: &String| dir.starts_with('/') && !dir.split('/').any(|part| part == "..");
    let Some(base) = base.filter(valid) else {
        return Err(format!(
            "Set {variable} to an absolute UTF-8 path without '..' and try again."
        ));
    };
    let mut path = base.trim_end_matches('/').to_string();
    for part in folder.into_iter().chain(["skills", skill.name]) {
        path.push('/');
        path.push_str(part);
        let found =
            there(host.metadata(&path)).map_err(|error| advice::of_host(&error, program))?;
        if found.is_some_and(|entry| entry.kind != EntryKind::Dir) {
            return Err(format!(
                "Cannot install under {:?}. Use a directory without a symbolic link there.",
                without_login(&path)
            ));
        }
    }
    Ok(format!("{path}/SKILL.md"))
}

/// A linked worktree need not know where the main checkout keeps its separate
/// Git directory pointer. Check every ancestor, even above a dotfiles repository.
fn inside_checkout(host: &mut impl Host, layout: &Layout, path: &str) -> Result<bool, HostError> {
    let common = host.resolve(&layout.common_dir)?;
    let linked = Path::new(&common).join("worktrees");
    // Missing directories have no .git. Start at the nearest existing parent,
    // resolving it first in case the user's home is reached through a link.
    for parent in Path::new(path).ancestors().skip(1).filter_map(Path::to_str) {
        let Some(real) = there(host.resolve(parent))? else {
            continue;
        };
        for ancestor in Path::new(&real).ancestors().filter_map(Path::to_str) {
            // The reader also returns None for an unrecognised pointer. Only
            // an absent marker is safe to skip, even for a non-UTF-8 path.
            let marker = format!("{}/.git", ancestor.trim_end_matches('/'));
            if there(host.metadata(&marker))?.is_none() {
                continue;
            }
            let git = git_directory(host, layout, ancestor)?
                .ok_or(HostError::UnsupportedPath { directory: marker })?;
            let git = host.resolve(&git)?;
            if git == common || Path::new(&git).parent() == Some(linked.as_path()) {
                return Ok(true);
            }
        }
        break;
    }
    Ok(false)
}

fn install<M: Machine>(
    machine: &mut M,
    skill: &Skill,
    claude: bool,
    program: &str,
) -> Result<String, String> {
    let path = destination(machine, skill, claude, program)?;
    let shown = without_login(&path);
    let failed = |error: HostError| advice::of_host(&error, program);
    match machine.discover() {
        Ok(layout) => {
            let why = why_not(machine, &layout, &path).or_else(|| {
                match inside_checkout(machine, &layout, &path) {
                    Ok(false) => None,
                    Ok(true) => Some("it is inside a worktree of this repository".to_string()),
                    Err(_) => Some("a Git directory above it could not be checked".to_string()),
                }
            });
            if let Some(why) = why {
                return Err(format!(
                    "Cannot install at {shown:?} because {why}. Choose a location outside this repository's worktrees."
                ));
            }
        }
        Err(HostError::NotARepository { .. }) => {
            // Git also reports no repository when a broken override hides a worktree.
            let overrides = ["GIT_DIR", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY"];
            if let Some(name) = overrides
                .into_iter()
                .find(|name| machine.env_os(name).is_some())
            {
                return Err(format!(
                    "Cannot check the worktrees for {shown:?}. Correct or unset {name} and try again."
                ));
            }
        }
        Err(error) => return Err(failed(error)),
    }

    let bytes = skill.body.as_bytes();
    let present = |host: &mut M| {
        let Some(entry) = there(host.metadata(&path)).map_err(failed)? else {
            return Ok(false);
        };
        let size = bytes.len() as u64;
        if entry.kind == EntryKind::File
            && entry.size == size
            && host
                .read_file(&path, size)
                .is_ok_and(|found| found == bytes)
        {
            return Ok(true);
        }
        Err(format!(
            "Cannot confirm that {shown:?} matches the bundled skill. Compare it with '{program} skills load {}'. To install this version, move the existing entry aside and try again.",
            skill.name
        ))
    };
    if !present(machine)? {
        if machine.create_user_file(&path, bytes).map_err(failed)? {
            return Ok(format!("Installed {shown}"));
        }
        // Another writer published first. Its version may differ from ours.
        if !present(machine)? {
            return Err(format!(
                "The file at {shown:?} disappeared. Run the command again."
            ));
        }
    }
    Ok(format!("Already installed {shown}"))
}
