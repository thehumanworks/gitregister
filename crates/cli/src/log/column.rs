//! The column with the sessions of a commit, and the lines that explain its signs. `log` and `blame` have the same.

use std::collections::BTreeSet;

use register_render::terminal::{Safe, Sessions as Of, sessions_column};

use crate::show::Sessions;

/// What a line says of the sessions of its commit.
pub struct Column {
    pub shown: Safe,
    pub signs: Signs,
}

/// The signs of one column or of several that need an explanation.
#[derive(Debug, Clone, Copy, Default)]
pub struct Signs {
    /// The mark for sessions that are only named.
    has_named: bool,
    /// The mark for a commit that may have more.
    may_be_incomplete: bool,
}

impl Column {
    pub fn of(sessions: &Sessions) -> Column {
        let linked = sessions.answer.sessions.iter();
        let kinds: BTreeSet<&str> = linked.map(|one| one.facts.key.provider()).collect();
        let may_be_incomplete = sessions.may_be_incomplete();
        Column {
            shown: sessions_column(&Of {
                linked: sessions.answer.sessions.len(),
                kinds: &Vec::from_iter(kinds),
                named: sessions.named.len(),
                may_be_incomplete,
            }),
            signs: Signs {
                has_named: !sessions.named.is_empty(),
                may_be_incomplete,
            },
        }
    }
}

impl Signs {
    /// Takes in those of another column.
    pub fn add(&mut self, other: Signs) {
        self.has_named |= other.has_named;
        self.may_be_incomplete |= other.may_be_incomplete;
    }

    /// The lines that explain them, for the end of the output.
    pub fn explained(self, program: &str) -> Vec<String> {
        let named = self.has_named.then(|| format!(
            "~ and a number: so many sessions are named in the message, not recorded. '{program} show <commit>' lists them."
        ));
        let more = self.may_be_incomplete.then(|| {
            format!("?: the commit may have more sessions. '{program} show <commit>' says why.")
        });
        named.into_iter().chain(more).collect()
    }
}
