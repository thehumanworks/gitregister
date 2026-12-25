//! The scope that `import` gives a session: which places are work elsewhere.

use std::fs;

use register_core::json::Json;
use register_host::{Mode, RealHost};

use crate::import::word;
use crate::support::plain_env;
use crate::{Fixture, git, run_on};

/// The names and the values.
pub type Variables<'a> = &'a [(&'a str, &'a str)];

/// The machine of a user with these variables in `cwd`.
pub fn with(cwd: &str, variables: Variables) -> RealHost {
    let mut env = plain_env(&crate::home_of(cwd));
    env.retain(|(name, _)| !variables.iter().any(|(other, _)| name == other));
    let variables = variables.iter();
    env.extend(variables.map(|(name, value)| (name.into(), value.into())));
    RealHost::new(cwd.into(), env, "/bin/sh".into(), Mode::Foreground)
}

/// A session of Claude Code in the directory `cwd` that changed `files`.
pub fn claude_session(cwd: &str, files: &[&str]) -> String {
    let line = |kind: &str, content: &str| {
        format!(
            "{{\"type\":\"{kind}\",\"uuid\":\"u\",\"sessionId\":\"5b1e6f0a-1c2d-4e3f-8a9b-0c1d2e3f4a5b\",\"cwd\":\"{cwd}\",\"version\":\"2.1.356\",\"timestamp\":\"2026-09-29T17:38:10Z\",\"message\":{{\"role\":\"{kind}\",\"content\":{content}}}}}\n"
        )
    };
    let mut text = line("user", "\"x\"");
    for (id, file) in files.iter().enumerate() {
        text += &line(
            "assistant",
            &format!(
                "[{{\"type\":\"tool_use\",\"id\":\"{id}\",\"name\":\"Write\",\"input\":{{\"file_path\":\"{file}\"}}}}]"
            ),
        );
        text += &line(
            "user",
            &format!("[{{\"type\":\"tool_result\",\"tool_use_id\":\"{id}\"}}]"),
        );
    }
    text
}

// REQ-PRIV-004, REQ-CAPTURE-003, DECISIONS D37: the agent's own directory and the temporary ones say nothing about where a
// session worked. Every other place outside does.
#[test]
fn an_agents_own_files_and_temporary_files_are_not_work_elsewhere() {
    let fixture = Fixture::with_store("sha1");
    let main = &fixture.code;
    let at = |name: &str| fixture.dir.at(name);
    for directory in [
        "home/.claude/plans",
        "home/.claude/worktrees",
        "scratch",
        "elsewhere",
        "moved",
    ] {
        fs::create_dir_all(at(directory)).unwrap();
    }
    let link = |target: &str, name: &str| {
        std::os::unix::fs::symlink(at(target), at(name)).unwrap();
    };
    link("scratch", "other-name");
    link("elsewhere", "scratch/away");
    link("elsewhere", "home/.claude/away");
    link("scratch", "code/inside");
    link("home", "house");
    link("home/.claude/worktrees", "home/.claude/trees");
    let (home, scratch, all) = (at("home"), at("scratch"), at(""));
    let plan = at("home/.claude/plans/p.md");
    let usual: &[(&str, &str)] = &[("HOME", &home), ("TMPDIR", &scratch)];
    let named = at("other-name/");
    let moved = at("moved");
    let (above, house, deep) = (at(""), at("house"), at("home/deep"));
    let wide = |directory| [("HOME", home.as_str()), ("CLAUDE_CONFIG_DIR", directory)];
    let cases: &[(Variables, &str, &[&str], &str)] = &[
        (usual, main, &[&plan], "repo"),
        (usual, main, &[&at("scratch/x/y"), "a"], "repo"),
        (usual, main, &[&at("other-name/x")], "repo"),
        (usual, main, &[&at("code/inside/x")], "repo"),
        // The same directory by another name, in the variable.
        (&[("TMPDIR", &named)], main, &[&at("scratch/x")], "repo"),
        // Elsewhere, whatever else the session wrote.
        (usual, main, &[&at("elsewhere/x")], "mixed"),
        (usual, main, &[&plan, &at("elsewhere/x")], "mixed"),
        (usual, main, &[&at("home/notes.md")], "mixed"),
        (usual, main, &[&at("home/.claude.json")], "mixed"),
        (usual, main, &[&at("home/.codex/x")], "mixed"),
        (usual, main, &[&at("scratch2/x")], "mixed"),
        // Where agents keep checkouts of projects.
        (usual, main, &[&at("home/.claude/worktrees/x")], "mixed"),
        (usual, main, &[&at("home/.claude/trees/x")], "mixed"),
        (usual, main, &[&at("home/.claude/worktrees2/x")], "repo"),
        // Out of them again by a link, or perhaps by one that is gone.
        (usual, main, &[&at("scratch/away/x")], "mixed"),
        (usual, main, &[&at("home/.claude/away/x")], "mixed"),
        (usual, main, &[&at("scratch/gone/../x")], "mixed"),
        // Nothing shows that it worked in the repository.
        (usual, &scratch, &[], "mixed"),
        (usual, &scratch, &["a", &format!("{main}/a")], "mixed"),
        (usual, &at("home/.claude"), &[], "mixed"),
        // Where the variables lead.
        (&[("HOME", &home)], main, &[&at("scratch/x")], "mixed"),
        (
            &[("HOME", &home), ("CLAUDE_CONFIG_DIR", &moved)],
            main,
            &[&at("moved/x")],
            "repo",
        ),
        (
            &[("HOME", &home), ("CLAUDE_CONFIG_DIR", &moved)],
            main,
            &[&plan],
            "mixed",
        ),
        // Too wide to be only the agent's: the home directory, by another name too, and what lies above it.
        (&wide(&home), main, &[&at("home/notes.md")], "mixed"),
        (&wide(&house), main, &[&at("home/notes.md")], "mixed"),
        (
            &[("HOME", &house), ("CLAUDE_CONFIG_DIR", &home)],
            main,
            &[&at("home/notes.md")],
            "mixed",
        ),
        (&wide(&deep), main, &[&at("home/deep/x")], "repo"),
        (&wide(&above), main, &[&at("elsewhere/x")], "mixed"),
        (&[("TMPDIR", "")], main, &[&at("scratch/x")], "mixed"),
        (
            &[("TMPDIR", "../scratch")],
            main,
            &[&at("scratch/x")],
            "mixed",
        ),
        // The repository lies in the temporary directory itself, so what is beside it is another place.
        (&[("TMPDIR", &all)], main, &[&at("elsewhere/x")], "mixed"),
        (&[("TMPDIR", &all)], main, &["a"], "repo"),
    ];
    for (time, (env, cwd, files, expected)) in (1_790_000_000..).zip(cases) {
        // A session of its own for each, because one that is stored keeps the scope that it has.
        let content = claude_session(cwd, files).replace("0c1d2e3f4a5b", &format!("{time:012}"));
        fixture.put_at(content, time);
        let ran = run_on(
            &["import", "--json", &fixture.transcript()],
            with(main, env),
        );
        let json = ran.json();
        let scope = json.get("scope").and_then(Json::as_str);
        assert_eq!(scope, Some(*expected), "{env:?} {cwd} {files:?}");
    }
}

// REQ-PRIV-004, DECISIONS D37: a worktree of this repository in the agent's own directory is inside. Where agents keep
// checkouts it changes nothing else, and what is beside it there is another place; elsewhere in the agent's directory it
// makes that a place like any other.
#[test]
fn a_worktree_in_the_directory_of_an_agent_is_the_repository() {
    for (place, of_plan) in [("worktrees/one/code", "repo"), ("one", "mixed")] {
        let fixture = Fixture::with_store("sha1");
        let main = &fixture.code;
        let home = fixture.dir.at("home");
        let own = format!("{home}/.claude");
        let side = format!("{own}/{place}");
        git(main, &["worktree", "add", "-q", &side, "side"]);
        let plan = format!("{own}/plans/p.md");
        let beside = format!("{own}/worktrees/two/code/a");
        for (number, (cwd, files, expected)) in [
            (&side, &["a", &format!("{side}/b")][..], "repo"),
            (main, &[&format!("{side}/b")], "repo"),
            (&side, &[&beside], "mixed"),
            (&side, &[&plan], of_plan),
            (main, &[&plan], of_plan),
        ]
        .into_iter()
        .enumerate()
        {
            // A session of its own for each, because one that is stored keeps the scope that it has.
            let content = claude_session(cwd, files);
            fixture.put(content.replace("0c1d2e3f4a5b", &format!("{number:012}")));
            let machine = with(main, &[("HOME", &home)]);
            let ran = run_on(&["import", "--json", &fixture.transcript()], machine);
            let json = ran.json();
            let scope = json.get("scope").and_then(Json::as_str);
            assert_eq!(scope, Some(expected), "{place}: {cwd} {files:?}");
        }
    }
}

// REQ-PRIV-004: what is no sign of work elsewhere can still be excluded.
#[test]
fn a_temporary_file_can_be_excluded() {
    let fixture = Fixture::with_store("sha1");
    let scratch = fixture.dir.at("scratch");
    fixture.configure("register.exclude", &format!("{scratch}/*.pem"));
    let file = format!("{scratch}/key.pem");
    fixture.put(claude_session(&fixture.code, &[&file]));
    let machine = with(&fixture.code, &[("TMPDIR", &scratch)]);
    let ran = run_on(&["import", &fixture.transcript()], machine);
    assert_eq!(word(&ran.out), "excluded: not captured");
}
