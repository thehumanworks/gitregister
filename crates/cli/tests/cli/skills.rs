//! The command and the promises of Skills.tla, with the files of a disposable user.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

use register_host::{HostError, RealHost};

use crate::machines::watched;
use crate::{TempDir, real, run_as, run_on};

const NAMES: [&str; 2] = ["gitregister", "gitregister-setup"];

fn bundle(name: &str) -> String {
    fs::read_to_string(format!("skills/{name}/SKILL.md")).unwrap()
}

// REQ-SKILL-001, REQ-SKILL-002, REQ-INST-005
// model: Skills.SelectionIsLocal
// model: Skills.OnlySafeInstallsWrite
#[test]
fn skills_use_only_the_bundle() {
    for program in ["gitregister", "git-register"] {
        // Even opening a machine would fail, as in an unreadable working directory.
        let run = |args: &[&str]| run_as::<RealHost>(program, args, Err(HostError::GitNotFound));
        let list = run(&["skills"]);
        assert_eq!(list.status, 0, "{list:?}");
        assert_eq!(list, run(&["skills", "list"]));
        for line in list.out.lines() {
            assert!(line.chars().count() < 80, "{line}");
        }
        for name in NAMES {
            assert!(
                list.out
                    .lines()
                    .any(|line| line.split_whitespace().next() == Some(name)
                        && line.split_whitespace().count() > 1)
            );
            let load = run(&["skills", "load", name]);
            assert_eq!(load.status, 0);
            assert_eq!(load.err, "");
            assert_eq!(load.out, bundle(name));
            if name == NAMES[0] {
                assert_eq!(load, run(&["skills", "load"]));
            }
        }
        for action in ["list", "load", "install", "else"] {
            for name in [None, Some(NAMES[1]), Some("../gitregister"), Some("")] {
                for agent in [None, Some("codex"), Some("else")] {
                    let known = name.is_none_or(|name| NAMES.contains(&name));
                    let allowed = match action {
                        "list" => agent.is_none() && name.is_none(),
                        "load" => agent.is_none() && known,
                        "install" => agent != Some("else") && known,
                        _ => false,
                    };
                    if allowed {
                        continue;
                    }
                    let mut args = vec!["skills", action];
                    args.extend(name);
                    if let Some(agent) = agent {
                        args.extend(["--agent", agent]);
                    }
                    let refused = run(&args);
                    assert_eq!(refused.status, 2, "{args:?}");
                    assert!(
                        refused.out.is_empty() && refused.err.contains("skills"),
                        "{args:?}: {refused:?}"
                    );
                }
            }
        }
    }
}

// REQ-SKILL-002, REQ-NFR-006
// model: Skills.OnlySafeInstallsWrite
// model: Skills.NoReplacement
// model: Skills.PublishedWhole
// model: Skills.HonestResult
// model: Skills.CommandsEnd
#[test]
fn skills_keep_the_winner() {
    for name in NAMES {
        let source = bundle(name);
        for (agent, root) in [("codex", ".agents"), ("claude-code", ".claude")] {
            // Interrupt before publication, leave a conflict, or let another writer
            // arrive after the comparison. Exercise both versions at both times.
            for (prior, race) in [
                (None, false),
                (Some(true), false),
                (Some(false), false),
                (Some(true), true),
                (Some(false), true),
            ] {
                let dir = TempDir::new();
                let folder = dir.path().join(format!("home/{root}/skills/{name}"));
                fs::create_dir_all(&folder).unwrap();
                let file = folder.join("SKILL.md");
                let stale = folder.join(".gitregister.tmp");
                fs::write(&stale, b"unrelated").unwrap();
                let part = folder.join(".gitregister.tmp.12.3");
                fs::write(&part, b"partial").unwrap();
                let mut host = watched(real(dir.path()));
                // The other version has exactly the same length.
                let other = source.replacen("---", "OLD", 1);
                let winner = if prior == Some(false) {
                    &other
                } else {
                    &source
                };
                if prior.is_some() {
                    let path = file.clone();
                    let content = winner.clone();
                    let put = move || {
                        assert!(!path.exists());
                        fs::write(&path, &content).unwrap();
                        fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
                    };
                    if race {
                        host.before_write = Some(Box::new(put));
                    } else {
                        put();
                    }
                }
                let args = ["skills", "install", name, "--agent", agent];
                let mut inode = None;
                for attempt in 0..2 {
                    let result = run_on(&args, &mut host);
                    let created = host
                        .calls
                        .iter()
                        .filter(|call| call.starts_with("create "))
                        .count();
                    assert_eq!(created, usize::from(prior.is_none() || race));
                    if prior == Some(false) {
                        assert_eq!(result.status, 2, "{result:?}");
                        assert!(result.out.is_empty() && result.err.contains("skills load"));
                        assert!(!result.err.contains("OLD"));
                    } else {
                        assert_eq!(result.status, 0, "{result:?}");
                        assert!(result.out.contains(file.to_str().unwrap()));
                        let already = prior.is_some() || attempt == 1;
                        assert_eq!(result.out.to_lowercase().contains("already"), already);
                    }
                    let metadata = fs::metadata(&file).unwrap();
                    assert_eq!(metadata.ino(), *inode.get_or_insert(metadata.ino()));
                    assert_eq!(fs::read_to_string(&file).unwrap(), *winner);
                    assert_eq!(fs::read(&stale).unwrap(), b"unrelated");
                    assert_eq!(fs::read(&part).unwrap(), b"partial");
                    assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
                    assert_eq!(run_on(&["skills", "load", name], &mut host).out, source);
                }
            }
        }
    }

    for component in [
        ".agents",
        ".agents/skills",
        ".agents/skills/gitregister",
        ".agents/skills/gitregister/SKILL.md",
    ] {
        let dir = TempDir::new();
        let path = dir.path().join("home").join(component);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let target = dir.path().join("elsewhere");
        fs::create_dir(&target).unwrap();
        symlink(&target, &path).unwrap();
        assert_eq!(run_on(&["skills", "install"], real(dir.path())).status, 2);
        assert_eq!(fs::read_link(path).unwrap(), target);
        assert_eq!(fs::read_dir(target).unwrap().count(), 0);
    }
}

// REQ-SKILL-002
#[test]
fn an_unusable_claude_override_never_installs_in_the_default_home() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let dir = TempDir::new();
    let home = dir.path().join("home");
    for bad in [
        OsString::from("relative"),
        dir.at("missing/../other").into(),
        OsString::from_vec(vec![b'/', 0xff]),
    ] {
        let mut env = crate::plain_env(&home);
        env.push(("CLAUDE_CONFIG_DIR".into(), bad));
        let host = RealHost::new(
            dir.path().into(),
            env,
            "/bin/sh".into(),
            register_host::Mode::Foreground,
        );
        let answer = run_on(&["skills", "install", "--agent", "claude-code"], host);
        assert_eq!(answer.status, 2);
        assert!(answer.err.contains("CLAUDE_CONFIG_DIR"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

// REQ-SKILL-002, REQ-STORE-004
// model: Skills.OnlySafeInstallsWrite
#[test]
fn a_broken_git_directory_override_can_hide_the_worktree() {
    let dir = TempDir::new();
    crate::git(dir.path(), &["init", "-q"]);
    let home = dir.path().join("home");
    for variable in ["GIT_DIR", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY"] {
        let mut env = crate::plain_env(&home);
        env.push((variable.into(), dir.at("missing").into()));
        let host = RealHost::new(
            dir.path().into(),
            env,
            "/bin/sh".into(),
            register_host::Mode::Foreground,
        );
        let answer = run_on(&["skills", "install"], host);
        assert_eq!(answer.status, 2, "{variable}: {answer:?}");
        assert!(!home.exists());
    }
}

// REQ-SKILL-002, REQ-STORE-004
// model: Skills.OnlySafeInstallsWrite
#[test]
fn a_main_checkout_with_a_separate_git_directory_can_surround_the_users_dotfiles() {
    let dir = TempDir::new();
    let code = dir.path().join("code");
    let linked = dir.path().join("linked");
    let metadata = dir.path().join("admin/.git");
    fs::create_dir(dir.path().join("admin")).unwrap();
    crate::git(
        dir.path(),
        &[
            "init",
            "-q",
            "--separate-git-dir",
            metadata.to_str().unwrap(),
            "code",
        ],
    );
    crate::git(&code, &["commit", "-q", "--allow-empty", "-m", "first"]);
    crate::git(&code, &["worktree", "add", "-q", "--detach", "../linked"]);

    let install = |home: &std::path::Path| {
        let host = RealHost::new(
            linked.clone(),
            crate::plain_env(home),
            "/bin/sh".into(),
            register_host::Mode::Foreground,
        );
        run_on(&["skills", "install"], host)
    };
    let nested = code.join("dotfiles");
    let alias = dir.path().join("alias");
    symlink(&nested, &alias).unwrap();
    crate::git(&code, &["init", "-q", "dotfiles"]);
    for marker in [
        fs::read(code.join(".git")).unwrap(),
        b"gitdir: ../admin/.git\n".to_vec(),
    ] {
        fs::write(code.join(".git"), marker).unwrap();
        for home in [&code, &alias] {
            let answer = install(home);
            assert_eq!(answer.status, 2, "{answer:?}");
            assert!(answer.err.contains("worktree"));
            assert!(!home.join(".agents").exists());
        }
    }

    let other = dir.path().join("home");
    crate::git(dir.path(), &["init", "-q", "home"]);
    let answer = install(&other);
    assert_eq!(answer.status, 0, "{answer:?}");
    assert!(other.join(".agents/skills/gitregister/SKILL.md").is_file());

    let broken = dir.path().join("broken");
    fs::create_dir(&broken).unwrap();
    for marker in [b"gitdir: ../absent\n".as_slice(), b"gitdir: ../alias\xff\n"] {
        fs::write(broken.join(".git"), marker).unwrap();
        assert_eq!(install(&broken).status, 2);
        assert!(!broken.join(".agents").exists());
    }
}
