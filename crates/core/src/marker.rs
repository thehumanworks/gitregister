//! The variables by which an agent program marks the commands that it runs, and names the session that runs them
//! (ARCHITECTURE section 5.2). Nothing else reads the environment for this.

use std::collections::BTreeMap;

use register_kernel::names;

use crate::ids::SessionKey;

/// How one program marks a process.
struct Row {
    provider: &'static str,
    /// The variable that marks, when it is set and not empty.
    marks: &'static str,
    /// The variable that holds the native ID of the session.
    names: &'static str,
}

const TABLE: [Row; 2] = [
    Row {
        provider: "claude-code",
        marks: "CLAUDECODE",
        names: "CLAUDE_CODE_SESSION_ID",
    },
    // This name was found in the Codex binary and rests on nothing else: it is not documented, and nobody has looked at
    // the environment of a command that Codex ran (docs/research/agent-hooks.md). Packet M3-8 confirms it.
    Row {
        provider: "codex",
        marks: "CODEX_THREAD_ID",
        names: "CODEX_THREAD_ID",
    },
];

/// The markers of a process: by provider, each with the native ID of the session that it names, if it names one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Markers(BTreeMap<String, Option<String>>);

impl Markers {
    /// The markers, if each provider and each session ID is valid. The provider need not be one of the table: an event
    /// can come from a version that knows more programs.
    pub fn new(markers: BTreeMap<String, Option<String>>) -> Option<Markers> {
        let is_valid = markers.iter().all(|(provider, session)| {
            names::is_provider(provider) && session.as_deref().is_none_or(names::is_native_id)
        });
        is_valid.then_some(Markers(markers))
    }

    /// The markers by provider, in the form that the link decision takes.
    pub fn as_map(&self) -> &BTreeMap<String, Option<String>> {
        &self.0
    }

    /// The sessions that the markers name, in the order of the providers.
    pub fn sessions(&self) -> Vec<SessionKey> {
        let named = self.0.iter().filter_map(|(provider, session)| {
            SessionKey::new(&[provider, ":", session.as_deref()?].concat())
        });
        named.collect()
    }
}

/// The markers in an environment, where `variable` gives the value of a variable that is set. A name that is not a valid
/// native session ID is left out, and its marker stands without one.
pub fn read(variable: impl Fn(&str) -> Option<String>) -> Markers {
    let is_marked = |row: &&Row| variable(row.marks).is_some_and(|value| !value.is_empty());
    let marked = TABLE.iter().filter(is_marked).map(|row| {
        let session = variable(row.names).filter(|name| names::is_native_id(name));
        (row.provider.to_string(), session)
    });
    Markers(marked.collect())
}
