//! What `gitregister` prints and how it exits, for each kind of command line.

use std::process::{Command, Output};

fn run(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gitregister"))
        .args(arguments)
        .output()
        .unwrap()
}

#[test]
fn help_and_no_arguments_print_the_usage() {
    let help = run(&["--help"]);
    let bare = run(&[]);
    for output in [&help, &bare] {
        assert_eq!(output.status.code(), Some(0));
        assert!(output.stderr.is_empty());
    }
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(text.contains("Usage: gitregister"));
    assert!(text.contains("There are no commands yet."));
    assert_eq!(bare.stdout, text.as_bytes());
}

#[test]
fn an_unknown_argument_is_a_one_line_error() {
    for argument in ["--nope", "show", "two\nlines"] {
        let output = run(&[argument]);
        assert_eq!(output.status.code(), Some(2), "{argument:?}");
        assert!(output.stdout.is_empty());
        let text = String::from_utf8(output.stderr).unwrap();
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(text.contains(&format!("{argument:?}")), "{text}");
    }
}
