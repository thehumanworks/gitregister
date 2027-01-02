//! A Git that nobody watches asks nobody (ARCHITECTURE section 5.5, "Auto").

use std::fs;

use register_core::sync::transport::{Ask, RemoteRef};
use register_host::Mode;

use crate::support::git;
use crate::{Field, each_git, script};

/// What the program that stands for ssh was given, a line for each start, and then nothing.
fn taken(path: &str) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let _ = fs::remove_file(path);
    text.lines().map(str::to_string).collect()
}

// REQ-SYNC-008: ssh is told to ask nothing when the user has no command of their own for it, and theirs is used as it is.
#[test]
fn ssh_asks_nothing_unless_the_user_has_a_command_for_it() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let told = field.at("told");
        for name in ["ssh", "own"] {
            let body = format!("echo \"{name} $*\" >> '{told}'\nexit 255");
            script(&field.at(&format!("bin/{name}")), &body);
        }
        let own = field.at("bin/own");
        let path = format!("{}:{}", field.at("bin"), field.path());
        let code = field.clone("a").code;
        git(
            &code,
            &["remote", "set-url", "origin", "ssh://git@host.invalid/x"],
        );
        let look = |extra: &[(&str, &str)], mode: Mode, has_none: bool| {
            let mut a = field.open_with(&code, &[&[("PATH", path.as_str())], extra].concat());
            a.host.ask_nobody(mode == Mode::Background);
            a.host.keep_ssh_quiet(has_none);
            assert!(a.look(&[Ask::Ref(RemoteRef::ledger())]).is_err());
            let taken = taken(&told);
            assert_eq!(taken.len(), 1, "{taken:?}");
            taken[0].clone()
        };
        let is_quiet = |line: &str| line.contains("-o BatchMode=yes");
        let line = look(&[], Mode::Background, true);
        assert!(line.starts_with("ssh ") && is_quiet(&line), "{line}");
        // A person who types the command can be asked.
        let line = look(&[], Mode::Foreground, true);
        assert!(line.starts_with("ssh ") && !is_quiet(&line), "{line}");
        for name in ["GIT_SSH", "GIT_SSH_COMMAND"] {
            let line = look(&[(name, &own)], Mode::Background, true);
            assert!(line.starts_with("own ") && !is_quiet(&line), "{line}");
        }
        git(&code, &["config", "core.sshCommand", &format!("{own} -4")]);
        let line = look(&[], Mode::Background, false);
        assert!(line.starts_with("own -4 ") && !is_quiet(&line), "{line}");
    });
}
