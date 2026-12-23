//! The own directory of each agent.

use register_adapters::{Format, own_directory};

/// The names and the values.
type Variables<'a> = &'a [(&'a str, &'a str)];

// REQ-PRIV-004, DECISIONS D37: the usual place below the home directory, or where the agent's own variable says.
#[test]
fn an_agent_has_a_directory_of_its_own() {
    let (claude, codex) = (Format::ClaudeCodeJsonl, Format::CodexJsonl);
    let (config, home) = ("CLAUDE_CONFIG_DIR", "CODEX_HOME");
    let cases: &[(Format, Variables, Option<&str>)] = &[
        (claude, &[("HOME", "/me")], Some("/me/.claude")),
        (codex, &[("HOME", "/me")], Some("/me/.codex")),
        (claude, &[("HOME", "/me/")], Some("/me/.claude")),
        (claude, &[("HOME", "/")], Some("/.claude")),
        (claude, &[("HOME", "/me"), (config, "/c")], Some("/c")),
        (codex, &[("HOME", "/me"), (home, "/c")], Some("/c")),
        (codex, &[(home, "/c")], Some("/c")),
        // The variable of the other one.
        (
            claude,
            &[("HOME", "/me"), (home, "/c")],
            Some("/me/.claude"),
        ),
        (
            codex,
            &[("HOME", "/me"), (config, "/c")],
            Some("/me/.codex"),
        ),
        (
            claude,
            &[("HOME", "/me"), (config, "")],
            Some("/me/.claude"),
        ),
        // Where the agent ran is not known, so neither is where this leads.
        (claude, &[("HOME", "/me"), (config, "c")], None),
        (claude, &[("HOME", "me")], None),
        (claude, &[("HOME", "")], None),
        (claude, &[], None),
        (
            Format::GenericJsonl,
            &[("HOME", "/me"), (config, "/c"), (home, "/c")],
            None,
        ),
    ];
    for (format, variables, expected) in cases {
        let found = own_directory(*format, |name| {
            let mut variables = variables.iter();
            let found = variables.find(|(other, _)| *other == name);
            found.map(|(_, value)| value.to_string())
        });
        assert_eq!(found.as_deref(), *expected, "{format:?} {variables:?}");
    }
}
