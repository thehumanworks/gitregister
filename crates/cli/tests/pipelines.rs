//! A command-line change must not leave a stale command in either copyable pipeline.

use std::ffi::OsString;

use register_cli::parse::{Value, parse};
use register_cli::table::{COMMANDS, DRY_FORGE, FETCH, HELP, POLICY, VERSION};

/// The examples use one command per line. A quoted variable is one argument, and the shell keeps any exit status.
fn arguments(line: &str) -> Option<Vec<OsString>> {
    let line = line.trim();
    let line = line.strip_prefix("- ").unwrap_or(line);
    let line = line.strip_prefix("run: ").unwrap_or(line);
    let line = line.trim_matches(['\'', '"']);
    let rest = line
        .strip_prefix("git register ")
        .or_else(|| line.strip_prefix("gitregister "))?;
    let words = rest
        .split_whitespace()
        .take_while(|word| !matches!(*word, "||" | "&&" | "#" | "|"))
        .map(|word| OsString::from(word.trim_matches(['\'', '"'])));
    Some(words.collect())
}

// REQ-FORGE-004. Each job gets the ledger before using it and checks all three policies.
#[test]
fn both_pipelines_use_the_commands_the_cli_accepts() {
    for name in ["github-actions.yml", "gitlab-ci.yml"] {
        let path = format!("{}/../../docs/ci/{name}", env!("CARGO_MANIFEST_DIR"));
        let yaml = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
        let mut steps = Vec::new();
        for (index, line) in yaml.lines().enumerate() {
            let Some(arguments) = arguments(line) else {
                continue;
            };
            let place = format!("{name} line {}: {line}", index + 1);
            let request =
                parse(COMMANDS, &arguments).unwrap_or_else(|error| panic!("{place}: {error:?}"));
            let command = request.command.unwrap_or_else(|| panic!("{place}"));
            assert!(!request.has(&HELP) && !request.has(&VERSION), "{place}");
            match command.name {
                "check" => {
                    let mut policies: Vec<_> = request
                        .values(&POLICY)
                        .map(|value| match value {
                            Value::Text(text) => text.as_str(),
                            Value::Path(_) => panic!("{place}"),
                        })
                        .collect();
                    policies.sort_unstable();
                    assert_eq!(policies, ["linked", "signed", "transcripts"], "{place}");
                    assert!(request.has(&FETCH), "{place}");
                    assert!(
                        matches!(&request.positionals[..], [Value::Text(range)] if range.contains("..")),
                        "{place}"
                    );
                }
                "forge" => {
                    assert!(
                        matches!(request.positionals.first(), Some(Value::Text(what)) if what == "comment"),
                        "{place}"
                    );
                    assert!(!request.has(&DRY_FORGE), "{place}");
                }
                _ => {}
            }
            steps.push(command.name);
        }
        assert_eq!(steps, ["fetch", "verify", "check", "forge"], "{name}");
    }
}
