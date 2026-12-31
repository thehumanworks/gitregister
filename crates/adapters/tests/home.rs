//! The own directory of each agent.

use register_adapters::{Format, own_directories, own_directory, transcript_folders};

/// The names and the values.
type Variables<'a> = &'a [(&'a str, &'a str)];

// REQ-PRIV-004, DECISIONS D37: the usual place below the home directory, or where the agent's own variable says.
#[test]
fn an_agent_has_a_directory_of_its_own() {
    let (claude, codex) = (Format::ClaudeCodeJsonl, Format::CodexJsonl);
    let (config, home) = ("CLAUDE_CONFIG_DIR", "CODEX_HOME");
    let cases: &[(Format, Variables, Option<&str>)] = &[
        (Format::PiJsonl, &[("HOME", "/me")], Some("/me/.pi/agent")),
        (
            Format::PiJsonl,
            &[("PI_CODING_AGENT_DIR", "/pi")],
            Some("/pi"),
        ),
        (
            Format::PiJsonl,
            &[("HOME", "/me"), ("PI_CODING_AGENT_DIR", "~/pi")],
            Some("/me/pi"),
        ),
        (
            Format::PiJsonl,
            &[("PI_CODING_AGENT_DIR", "relative")],
            None,
        ),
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

// REQ-NFR-008 (ARCHITECTURE section 7.2): a session that was started without the variable has its file in the usual place,
// so both count.
#[test]
fn an_agent_can_have_two_directories() {
    let (claude, codex) = (Format::ClaudeCodeJsonl, Format::CodexJsonl);
    let cases: &[(Format, Variables, &[&str])] = &[
        (claude, &[("HOME", "/me")], &["/me/.claude"]),
        (
            claude,
            &[("HOME", "/me"), ("CLAUDE_CONFIG_DIR", "/c")],
            &["/c", "/me/.claude"],
        ),
        (
            codex,
            &[("HOME", "/me"), ("CODEX_HOME", "/me/.codex")],
            &["/me/.codex"],
        ),
        (codex, &[("CODEX_HOME", "/c")], &["/c"]),
        // It leads nowhere that is known, and the usual place is still one.
        (
            claude,
            &[("HOME", "/me"), ("CLAUDE_CONFIG_DIR", "c")],
            &["/me/.claude"],
        ),
        (claude, &[("CLAUDE_CONFIG_DIR", "")], &[]),
        (Format::GenericJsonl, &[("HOME", "/me")], &[]),
    ];
    for (format, variables, expected) in cases {
        let found = own_directories(*format, |name| {
            let mut variables = variables.iter();
            let found = variables.find(|(other, _)| *other == name);
            found.map(|(_, value)| value.to_string())
        });
        assert_eq!(found, *expected, "{format:?} {variables:?}");
    }
    assert_eq!(transcript_folders(Format::PiJsonl), ["sessions"]);
    assert_eq!(transcript_folders(claude), ["projects"]);
    let codex = transcript_folders(codex);
    assert_eq!(codex, ["sessions", "archived_sessions"]);
    assert_eq!(transcript_folders(Format::GenericJsonl), [""; 0]);
}
