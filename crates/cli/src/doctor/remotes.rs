//! The checks of what is shared, as far as this clone knows it: no remote is asked. Each is a line only when something is wrong.

use register_core::sync::Level;
use register_core::sync::consent::Changed;

use super::checks::{Outcome, fail, warn};
use crate::advice;
use crate::sync::gate::Agreed;
use crate::sync::known::{File, Known};

/// What is looked at.
#[derive(Default)]
pub struct Remotes {
    pub all: Vec<Known>,
    /// The paths of the deletions that wait and that this version cannot read.
    pub unreadable: Vec<String>,
    /// Whether commits are to be signed and Git can find no key for the one that is published.
    pub has_no_key: bool,
}

impl Remotes {
    /// The outcomes about the remotes. `has_hook` is whether a push calls gitregister.
    pub fn checks(&self, has_hook: bool, program: &str) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        for known in &self.all {
            // What was agreed to is not read through a link, and the line about the link says so.
            if known.link.is_none() {
                outcomes.extend(of_sharing(known, program));
            }
            outcomes.extend(of_files(known, program));
            if known.is_auto && !has_hook {
                outcomes.push(warn(
                    format!(
                        "register.{0}.auto is set, and no pre-push hook of gitregister is in effect, so no push to it is followed by a sync",
                        known.remote.as_str()
                    ),
                    format!("run '{program} init'"),
                ));
            }
        }
        outcomes.extend(self.unreadable.iter().map(|path| {
            fail(
                format!("{path:?} is damaged, or a newer gitregister wrote it, so the deletion in it waits"),
                format!("update gitregister if there is a newer one; otherwise purge the session again with '{program} purge <session>', which writes the file anew"),
            )
        }));
        outcomes
    }

    /// The outcome about the key, when something is shared and nothing can be signed.
    pub fn key(&self) -> Option<Outcome> {
        let is_shared = self.all.iter().any(|known| known.agreed != Agreed::Never);
        (self.has_no_key && is_shared).then(|| {
            fail(
                "commits are to be signed, and the settings name no key that Git could find, so sync sends nothing",
                "name your key with 'git config --global user.signingKey <key>', or publish without a signature with 'git config register.sign false'",
            )
        })
    }
}

fn of_sharing(known: &Known, program: &str) -> Option<Outcome> {
    let remote = known.remote.as_str();
    if known.agreed == Agreed::Never {
        return None;
    }
    if let Some(refusal) = &known.refusal {
        return Some(fail(
            format!(
                "something is to be shared with {remote}, and nothing can be sent there: {refusal}"
            ),
            format!(
                "do that, then run '{program} share {remote}' to see whether it is as you agreed"
            ),
        ));
    }
    let Agreed::Again(changed, what) = &known.agreed else {
        return None;
    };
    let nobody = Changed {
        level: true,
        ..Changed::default()
    };
    // Without a consent no level holds.
    if *changed == nobody && known.level == Level::None {
        return Some(warn(
            format!(
                "register.{remote}.share is set and does not count: {what}, so nothing goes there"
            ),
            format!(
                "run '{program} share {remote} <level>' to agree, or '{program} share {remote} none'"
            ),
        ));
    }
    Some(warn(
        format!("nothing goes to {remote} any more: {what}"),
        format!(
            "run '{program} share {remote}': it shows what would be shared and where, and agrees to it"
        ),
    ))
}

fn of_files(known: &Known, program: &str) -> Vec<Outcome> {
    let remote = known.remote.as_str();
    let mut outcomes = Vec::new();
    if let Some(link) = &known.link {
        outcomes.push(fail(
            format!(
                "the state files of {remote} are not used, because {link:?} is a symbolic link"
            ),
            advice::of_link(link),
        ));
    }
    let damaged = "is damaged, or a newer gitregister wrote it";
    if known.fetched == File::Unreadable {
        outcomes.push(fail(
            format!("the note of what was accepted from {remote} {damaged}, so nothing is merged from there or sent"),
            format!("update gitregister if there is a newer one; otherwise '{program} sync --accept {remote}' takes the ledger that is there now as the new start"),
        ));
    }
    if known.error == File::Unreadable {
        outcomes.push(warn(
            format!("the note of why the last sync with {remote} failed {damaged}, and it counts as a refusal, so no push is followed"),
            format!("run '{program} sync {remote}', which takes it away and tries again"),
        ));
    }
    outcomes
}
