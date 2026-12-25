//! The URLs of a remote are read from the configuration, so that a refusal comes before Git is started with it. They have
//! to be the ones that Git uses.

use crate::support::git;
use crate::{Field, each_git, origin};

/// What `git remote get-url` says.
fn shown(field: &Field, code: &str, push: bool) -> Vec<String> {
    let mut command = std::process::Command::new("git");
    command.envs([crate::support::ceiling()]);
    command
        .env("PATH", field.path())
        .env("HOME", field.dir.at("home"));
    command
        .current_dir(code)
        .args(["remote", "get-url", "--all"]);
    if push {
        command.arg("--push");
    }
    let output = command.arg("origin").output().unwrap();
    assert!(output.status.success());
    let urls = String::from_utf8(output.stdout).unwrap();
    urls.lines().map(str::to_string).collect()
}

// REQ-SYNC-009
#[test]
fn the_urls_are_those_that_git_shows() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let code = field.clone("a").code;
        // Settings of this repository and, with `~`, of the user, whose come first.
        let cases: [&[(&str, &str)]; 14] = [
            &[("remote.origin.url", "/x")],
            &[("remote.origin.url", "/x"), ("remote.origin.url", "/y")],
            &[
                ("remote.origin.url", "/x"),
                ("remote.origin.pushurl", "/y"),
                ("remote.origin.pushurl", "/z"),
            ],
            &[("remote.origin.url", "w:a/b"), ("url./r/.insteadOf", "w:")],
            &[
                ("remote.origin.url", "w:a/b"),
                ("url./r/.insteadOf", "w:"),
                ("url./s/.insteadOf", "w:a/"),
            ],
            &[
                ("remote.origin.url", "w:a/b"),
                ("url./r/.insteadOf", "w:"),
                ("url./s/.insteadOf", "w:"),
            ],
            &[
                ("remote.origin.url", "w:a/b"),
                ("url./s/.insteadOf", "q"),
                ("url./r/.insteadOf", "w:"),
                ("url./s/.insteadOf", "w:"),
            ],
            &[
                ("remote.origin.url", "w:a/b"),
                ("url./r/.pushInsteadOf", "w:"),
            ],
            &[
                ("remote.origin.url", "w:a/b"),
                ("remote.origin.url", "/y"),
                ("url./r/.pushInsteadOf", "w:"),
            ],
            &[("remote.origin.url", "/y"), ("url./r/.pushInsteadOf", "w:")],
            &[
                ("remote.origin.url", "w:a"),
                ("remote.origin.pushurl", "w:b"),
                ("url./r/.pushInsteadOf", "w:"),
            ],
            &[
                ("remote.origin.url", "w:a"),
                ("remote.origin.pushurl", "w:b"),
                ("url./r/.pushInsteadOf", "w:"),
                ("url./i/.insteadOf", "w:"),
            ],
            &[
                ("remote.origin.url", "w:a"),
                ("~url./user/.insteadOf", "w:"),
                ("url./r/.insteadOf", "w:"),
            ],
            &[
                ("~remote.origin.url", "/user"),
                ("remote.origin.url", "/x"),
                ("URL./r/.INSTEADOF", "/"),
            ],
        ];
        let config = format!("{code}/.git/config");
        let plain = std::fs::read(&config).unwrap();
        git(&code, &["config", "--unset-all", "remote.origin.url"]);
        let bare = std::fs::read(&config).unwrap();
        assert_ne!(plain, bare);
        for settings in cases {
            std::fs::write(&config, &bare).unwrap();
            let _ = std::fs::remove_file(field.dir.at("home/.gitconfig"));
            for (key, value) in settings {
                match key.strip_prefix('~') {
                    Some(key) => field.configure(key, value),
                    None => drop(git(&code, &["config", "--add", key, value])),
                }
            }
            let mut a = field.open(&code);
            let remote = a.transport().remote(&origin()).unwrap();
            assert_eq!(
                remote.fetch_urls(),
                shown(&field, &code, false),
                "{settings:?}"
            );
            assert_eq!(
                remote.push_urls(),
                shown(&field, &code, true),
                "{settings:?}"
            );
            assert_eq!(remote.check_push(), Ok(()));
        }
    });
}
