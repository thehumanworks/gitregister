//! Which files `scan` finds in the folders of the agents.

use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::time::{Duration, SystemTime};

use register_adapters::Format;
use register_cli::scan::files::{Found, find};
use register_core::ids::Time;
use register_core::scan::Bound;

use crate::disturbed::Disturbed;
use crate::support::{TempDir, plain_env};
use crate::{real, write};

/// 2026-12-03T12:00:00Z, with a part of a second.
const NOW: u64 = 1_796_299_200_999_999_999;
/// 2026-12-02T00:00:00Z.
const BOUND: u64 = 1_796_169_600;
/// When the files were changed last.
const CHANGED: u64 = 1_796_250_000;

/// The home directory of a user, and a worktree that need not be there.
struct Home {
    dir: TempDir,
    tree: String,
    /// How the name of the directory begins that Claude Code has for the worktree.
    project: String,
}

impl Home {
    fn new() -> Home {
        let dir = TempDir::new();
        let tree = dir.at("code");
        let to_dash = |one: char| {
            if one.is_ascii_alphanumeric() {
                one
            } else {
                '-'
            }
        };
        let project = tree.chars().map(to_dash).collect();
        for folder in ["home/.claude/projects", "home/.codex/sessions"] {
            fs::create_dir_all(dir.at(folder)).unwrap();
        }
        Home { dir, tree, project }
    }

    /// A file below the home directory, in which `@` stands for the name of the project.
    fn at(&self, name: &str) -> String {
        self.dir
            .at(&format!("home/{}", name.replace('@', &self.project)))
    }

    fn put(&self, name: &str) -> String {
        let path = self.at(name);
        write(&path, b"content");
        let file = File::options().write(true).open(&path).unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(CHANGED);
        file.set_modified(time).unwrap();
        path
    }

    fn machine(&self) -> Disturbed {
        let mut machine = Disturbed::new(self.dir.path());
        machine.now = NOW;
        machine
    }

    fn found_by(&self, machine: &mut Disturbed, bound: Bound) -> Found {
        let found = find(&mut &mut *machine, std::slice::from_ref(&self.tree), bound);
        assert!(machine.opened.is_empty(), "{:?}", machine.opened);
        found
    }

    fn found(&self, bound: Bound) -> Found {
        self.found_by(&mut self.machine(), bound)
    }
}

fn from(at: u64) -> Bound {
    Bound::From(Time::new(at).unwrap())
}

fn paths(found: &Found) -> Vec<&str> {
    found.files.iter().map(|file| file.path.as_str()).collect()
}

// REQ-CAPTURE-007 (ARCHITECTURE section 5.10, "Where it looks"): the files of the worktree and of the days, by agent and path, and no
// other.
#[test]
fn the_files_of_the_worktree_and_of_the_days_are_found() {
    let home = Home::new();
    let claude = [
        ".claude/projects/@-crates-core/a.jsonl",
        ".claude/projects/@-other/a.jsonl",
        ".claude/projects/@/b.jsonl",
        ".claude/projects/@/x.jsonl",
    ];
    let codex = [
        ".codex/archived_sessions/rollout-6.jsonl",
        ".codex/sessions/2026/12/01/rollout-1.jsonl",
        ".codex/sessions/2026/12/03/rollout-2.jsonl",
        ".codex/sessions/2026/12/03/rollout-2.jsonl.zst",
        ".codex/sessions/2026/12/04/rollout-3.jsonl.zst",
    ];
    let earlier = ".codex/sessions/2026/11/30/rollout-0.jsonl";
    for other in [
        ".claude/projects/@/notes.txt",
        ".claude/projects/@/b/subagents/agent-1.jsonl",
        ".claude/projects/@s/a.jsonl",
        ".claude/projects/a.jsonl",
        ".codex/sessions/2026/12/03/other.jsonl",
        ".codex/sessions/2026/12/rollout-4.jsonl",
        ".codex/sessions/old/12/03/rollout-5.jsonl",
        ".codex/archived_sessions/6.jsonl",
        ".gemini/antigravity/x.jsonl",
        "a.jsonl",
    ] {
        home.put(other);
    }
    let claude = claude.map(|name| home.put(name));
    let codex = codex.map(|name| home.put(name));
    let earlier = home.put(earlier);
    // A directory with the name of a file.
    fs::create_dir(home.at(".claude/projects/@/d.jsonl")).unwrap();

    let found = home.found(from(BOUND));
    assert_eq!((found.outside, found.unreadable), (0, 0));
    assert_eq!(paths(&found), [&claude[..], &codex].concat());
    for (index, file) in found.files.iter().enumerate() {
        let format = match index < claude.len() {
            true => Format::ClaudeCodeJsonl,
            false => Format::CodexJsonl,
        };
        assert_eq!((file.format, file.size), (format, 7));
        assert_eq!(file.modified, CHANGED * 1_000_000_000);
    }
    let all = home.found(Bound::All);
    assert_eq!((all.outside, all.unreadable), (0, 0));
    let (archived, codex) = codex.split_at(1);
    let with_earlier = [&claude[..], archived, &[earlier], codex].concat();
    assert_eq!(paths(&all), with_earlier);
}

// REQ-CAPTURE-007: the whole second of the last change counts.
#[test]
fn a_file_that_was_changed_before_the_bound_is_told_apart() {
    let home = Home::new();
    home.put(".claude/projects/@/a.jsonl");
    let found = home.found(Bound::All);
    // Most users have no archived threads, and a folder that is not there leads nowhere.
    assert_eq!((found.outside, found.unreadable), (0, 0));
    let mut file = found.files[0].clone();
    for (modified, expected) in [
        (0, false),
        (BOUND * 1_000_000_000 - 1, false),
        (BOUND * 1_000_000_000, true),
        (BOUND * 1_000_000_000 + 1, true),
        (u64::MAX, true),
    ] {
        file.modified = modified;
        assert_eq!(file.can_be_within(from(BOUND)), expected, "{modified}");
        assert!(file.can_be_within(Bound::All));
    }
}

// REQ-NFR-008 (ARCHITECTURE section 7.2): nothing is followed out of the folders of the agent. A directory that leads out is not even
// listed. Within them a file with several names is one.
#[test]
fn what_leads_out_of_the_folders_is_not_looked_at() {
    let home = Home::new();
    let own = home.put(".claude/projects/@/b.jsonl");
    let elsewhere = home.put("else/2026/12/03/rollout-1.jsonl");
    home.put("else/s.jsonl");
    let claude = ".claude/projects";
    fs::create_dir_all(home.at(".codex/sessions/2026/12")).unwrap();
    for (target, link) in [
        (own.clone(), format!("{claude}/@/a.jsonl")),
        (elsewhere, format!("{claude}/@/out.jsonl")),
        (home.at("nowhere"), format!("{claude}/@/broken-out.jsonl")),
        (
            home.at(".claude/projects/gone"),
            format!("{claude}/@/gone.jsonl"),
        ),
        (home.at("else"), ".codex/sessions/2026/12/03".to_string()),
        (home.at(".claude/projects/@"), format!("{claude}/@-link")),
    ] {
        symlink(target, home.at(&link)).unwrap();
    }
    let mut machine = home.machine();
    let found = home.found_by(&mut machine, from(BOUND));
    assert_eq!(paths(&found), [own.as_str()]);
    assert_eq!((found.outside, found.unreadable), (3, 0));
    let outside = home.at("else");
    let listed = machine.listed.iter();
    assert!(
        !listed
            .clone()
            .any(|one| one.starts_with(&outside) || one.ends_with("/12/03"))
    );

    // The folder itself can be a link: the user has it there.
    let home = Home::new();
    let moved = home.at("moved");
    fs::rename(home.at(".claude"), &moved).unwrap();
    symlink(&moved, home.at(".claude")).unwrap();
    let file = home.put(".claude/projects/@/a.jsonl");
    let found = home.found(Bound::All);
    assert_eq!((paths(&found), found.outside), (vec![file.as_str()], 0));
}

// REQ-CAPTURE-007, REQ-CAPTURE-008: what cannot be read loses only itself, and is counted once.
#[test]
fn a_directory_that_cannot_be_listed_loses_only_itself() {
    let home = Home::new();
    let own = home.put(".claude/projects/@/a.jsonl");
    home.put(".claude/projects/@-below/a.jsonl");
    let other = home.put(".codex/sessions/2026/12/03/rollout-1.jsonl");
    home.put(".codex/sessions/2026/12/02/rollout-2.jsonl.zst");
    home.put(".codex/sessions/2026/12/02/rollout-3.jsonl");
    for (part, has_too_many, expected) in [
        ("-below", false, 1),
        ("-below", true, 1),
        ("/12/02", false, 1),
        (".claude/projects", false, 1),
    ] {
        let mut machine = home.machine();
        machine.unlisted = Some((part, has_too_many));
        let found = home.found_by(&mut machine, from(BOUND));
        assert_eq!(found.unreadable, expected, "{part}");
        let names = paths(&found);
        assert!(
            names.contains(&own.as_str()) && names.contains(&other.as_str()),
            "{part}"
        );
    }
    // A file where a directory has to be.
    let home = Home::new();
    write(&home.at(".codex/sessions/2026/12/03"), b"");
    assert_eq!(home.found(from(BOUND)).unreadable, 1);
}

// REQ-CAPTURE-007: the directories that the environment names, and a user without any.
#[test]
fn the_directories_of_the_agents_are_those_of_the_environment() {
    let home = Home::new();
    let usual = home.put(".claude/projects/@/a.jsonl");
    let moved = home.put("moved/projects/@/a.jsonl");
    let codex = home.put("codex/sessions/2026/12/03/rollout-1.jsonl");
    let mut env = plain_env(&home.dir.path().join("home"));
    env.push(("CLAUDE_CONFIG_DIR".into(), home.at("moved").into()));
    env.push(("CODEX_HOME".into(), home.at("codex").into()));
    let mode = register_host::Mode::Foreground;
    let mut host = register_host::RealHost::new("/".into(), env, "/bin/sh".into(), mode);
    let found = find(&mut host, std::slice::from_ref(&home.tree), Bound::All);
    let found = paths(&found);
    assert!(found.contains(&moved.as_str()) && found.contains(&codex.as_str()));
    // As for a session that only a marker names, the usual directory counts beside the one of the environment, or not.
    let homes = register_adapters::own_directories(Format::ClaudeCodeJsonl, |name| match name {
        "HOME" => Some(home.at("").trim_end_matches('/').to_string()),
        "CLAUDE_CONFIG_DIR" => Some(home.at("moved")),
        _ => None,
    });
    assert_eq!(found.contains(&usual.as_str()), homes.len() == 2);

    let nobody = TempDir::new();
    let mut host = real(nobody.path());
    assert_eq!(find(&mut host, &[home.tree], Bound::All), Found::default());
}
