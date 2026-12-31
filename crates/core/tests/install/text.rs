//! The shell text, byte for byte. `uninstall` finds what an earlier version wrote by these bytes: a change here needs
//! code that still knows the old form.

use register_core::install::agent::{Agent, is_ours};
use register_core::install::git::Hook;
use register_core::install::{BadPath, Program};

use crate::{PATH, program};

const FIND: &str = r#"if [ -f '/opt/it'\''s/gitregister' ] && [ -x '/opt/it'\''s/gitregister' ]; then gitregister_bin='/opt/it'\''s/gitregister'; else gitregister_bin=gitregister; fi"#;

// REQ-INST-001
#[test]
fn the_configuration_has_a_function_for_the_arguments_that_git_appends() {
    let call = |rest: &str| {
        format!(
            "gitregister_hook() {{ {FIND}; if command -v \"$gitregister_bin\" >/dev/null 2>&1; then command \"$gitregister_bin\" hook {rest}>/dev/null 2>&1 || :; fi; }}; gitregister_hook"
        )
    };
    let previous = call("pre-push \"$@\" </dev/null ");
    assert_eq!(Hook::PrePush.configured(&previous), Some(program()));
    assert_eq!(Hook::PrePush.configured(&(previous + " ")), None);
    let expected = [
        ("prepare-commit-msg", "\"$@\" </dev/null "),
        ("post-commit", "\"$@\" </dev/null "),
        ("post-rewrite", "\"$@\" "),
        ("pre-push", "\"$@\" "),
    ];
    for (hook, (name, rest)) in Hook::ALL.into_iter().zip(expected) {
        assert_eq!(hook.name(), name);
        assert_eq!(hook.section(), format!("hook.gitregister-{name}"));
        let keys = hook.configuration(&program());
        let command = call(&format!("{name} {rest}"));
        assert_eq!(
            keys[0],
            (format!("hook.gitregister-{name}.command"), command)
        );
        let event = (format!("hook.gitregister-{name}.event"), name.to_string());
        assert_eq!(keys[1], event);
    }
}

// REQ-INST-003: `doctor` has to know what is installed and which program it calls.
#[test]
fn a_command_of_the_configuration_tells_its_program() {
    for program in [program(), Program::on_path(), Program::at("/'").unwrap()] {
        for hook in Hook::ALL {
            let [(_, command), _] = hook.configuration(&program);
            assert_eq!(hook.configured(&command), Some(program.clone()));
            for other in [
                format!("{command} "),
                command.replace("hook p", "hook  p"),
                command.replacen("gitregister_hook() { ", "", 1),
                String::new(),
            ] {
                assert_eq!(hook.configured(&other), None, "{other}");
            }
        }
        let [(_, command), _] = Hook::PrePush.configuration(&program);
        assert_eq!(Hook::PostCommit.configured(&command), None);
    }
    assert_eq!(program().path(), Some(PATH));
    assert_eq!(Program::on_path().path(), None);
}

// REQ-INST-001
#[test]
fn the_line_to_add_by_hand_is_one_line_of_the_same_text() {
    let line = Hook::PostCommit.by_hand(&Program::on_path());
    assert_eq!(
        line,
        "gitregister_bin=gitregister; if command -v \"$gitregister_bin\" >/dev/null 2>&1; then command \"$gitregister_bin\" hook post-commit \"$@\" </dev/null >/dev/null 2>&1 || :; fi"
    );
    let line = Hook::PostRewrite.by_hand(&program());
    assert_eq!(
        Hook::PrePush.by_hand(&program()),
        line.replace("post-rewrite", "pre-push")
    );
    assert_eq!(
        line,
        format!(
            "{FIND}; gitregister_input=$(command -v \"$gitregister_bin\" >/dev/null 2>&1 && command -v tee >/dev/null 2>&1 && command mktemp \"${{TMPDIR:-/tmp}}/gitregister.XXXXXX\" 2>/dev/null) || gitregister_input=; if [ -n \"$gitregister_input\" ]; then if {{ gitregister_copy=$(if command tee \"$gitregister_input\"; then echo x; else echo x; exit 1; fi); }} 2>/dev/null; then command \"$gitregister_bin\" hook post-rewrite \"$@\" <\"$gitregister_input\" >/dev/null 2>&1 || :; exec <\"$gitregister_input\" || :; elif {{ command rm -f \"$gitregister_input\" && command mkfifo -m 600 \"$gitregister_input\"; }} 2>/dev/null; then exec 9<>\"$gitregister_input\" || :; exec 8>|\"$gitregister_input\" || :; exec <\"$gitregister_input\" || :; exec 9>&- || :; (printf '%s' \"${{gitregister_copy%x}}\" >&8 </dev/null &) >/dev/null 2>&1; exec 8>&- || :; fi; command rm -f \"$gitregister_input\" >/dev/null 2>&1 || :; gitregister_copy=; fi"
        )
    );
}

// REQ-INST-002
#[test]
fn a_command_of_ours_is_known_by_its_whole_text() {
    let paths = [
        PATH,
        "/a b/\"$x\"/gitregister",
        "/'",
        "/''",
        "/x\\'\\",
        "/é\r/g",
        "/",
    ];
    let mut programs: Vec<Program> = paths.map(|path| Program::at(path).unwrap()).into();
    programs.push(Program::on_path());
    let names = ["claude-code", "codex", "antigravity", "pi"];
    assert_eq!(Agent::ALL.map(Agent::name), names);
    for (agent, name) in Agent::ALL.into_iter().zip(names) {
        let command = agent.command(&program());
        // Antigravity expects an object, whatever became of the program.
        let end = match agent {
            Agent::Antigravity => "; echo '{}' 2>/dev/null || :",
            Agent::ClaudeCode | Agent::Codex | Agent::Pi => "",
        };
        let run = format!(
            "{FIND}; if command -v \"$gitregister_bin\" >/dev/null 2>&1; then command \"$gitregister_bin\" hook agent {name} >/dev/null 2>&1 || :; fi{end}"
        );
        assert_eq!(command, run);
        for program in &programs {
            let command = agent.command(program);
            // Pi installs a JavaScript extension and never puts a shell command in a settings file.
            assert_eq!(is_ours(&command), agent != Agent::Pi, "{command}");
            for other in [
                format!("{command} "),
                format!(" {command}"),
                command.replace("hook agent", "hook  agent"),
                command.replace(name, "gemini-cli"),
                command.replacen("[ -x '", "[ -x '/other", 1),
                command.replacen("-f '/", "-f '", 1),
                command.replacen("-f '", "-f ", 1),
                command.replacen("-f '/", "-f '/\n", 1),
            ] {
                assert!(other == command || !is_ours(&other), "{other}");
            }
        }
    }
    for other in [
        "",
        "gitregister hook agent codex",
        "if [ -f ",
        "if [ -f '/a",
    ] {
        assert!(!is_ours(other));
    }
}

#[test]
fn a_path_that_no_line_can_hold_is_refused() {
    for path in ["", "gitregister", "./gitregister", "~/gitregister"] {
        assert_eq!(Program::at(path), Err(BadPath::NotAbsolute));
    }
    for path in ["/a\nb", "/a\0b", "/\n"] {
        assert_eq!(Program::at(path), Err(BadPath::ForbiddenByte));
    }
    assert!(BadPath::NotAbsolute.to_string().contains("not absolute"));
    assert!(BadPath::ForbiddenByte.to_string().contains("line break"));
}
