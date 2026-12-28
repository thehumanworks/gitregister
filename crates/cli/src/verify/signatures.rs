//! The signatures of the published ledgers: whether anybody asks for them, and the words for what was found.

use std::collections::BTreeSet;

use register_core::ids::CommitId;
use register_core::json::Json;
use register_core::sync::sign::{Required, SETTINGS, Settings};
use register_core::verify::{Failing, Outcome, Reason, Signatures, Unproven};
use register_host::{Host, Layout, Store, StoreError};

use crate::advice;
use crate::config::{self, ConfigError};
use crate::output::{integer, object};
use crate::words::{digits, things};

/// The most commits that the text names. The JSON has all that were kept.
const SHOWN: usize = 10;

/// Whether the signatures are looked at.
pub enum Asked {
    Yes,
    /// They are not, and for this reason.
    No(Reason),
    /// It cannot be told, which is never "no". The text says what to do.
    Unknown(Reason, String),
}

/// Whether `register.sign` or `commit.gpgsign` asks for signatures (ARCHITECTURE section 5.5, "Signing").
pub fn asked(host: &mut impl Host, program: &str) -> Asked {
    let printed = match config::entries(host, SETTINGS) {
        Ok(printed) => printed,
        Err(error) => {
            return Asked::Unknown(Reason::NoConfiguration, advice::of_config(&error, program));
        }
    };
    match Settings::read(&printed).required() {
        Required::Yes => Asked::Yes,
        Required::No => Asked::No(Reason::NotRequired),
        Required::Unknown(key) => {
            let problem =
                format!("{key} is neither true nor false, so the signatures were not checked");
            let error = ConfigError::unusable(key, problem);
            Asked::Unknown(Reason::NoBoolean(key), advice::of_config(&error, program))
        }
    }
}

/// What a check of the signatures gives.
pub struct Looked {
    pub found: Signatures,
    /// The newest commit of each published ledger, from which the check began.
    pub published: BTreeSet<CommitId>,
    /// What to do when it cannot be told whether signatures are asked for.
    unknown: Option<String>,
}

/// Looks at the signatures when somebody asks for them. The commits in `earlier`, which an earlier check accepted, are not
/// looked at again.
pub fn look<H: Host>(
    store: &mut Store<'_, H>,
    asked: Asked,
    earlier: &BTreeSet<CommitId>,
) -> Result<Looked, StoreError> {
    let (reason, unknown) = match asked {
        Asked::Yes => {
            let heads = store.published_ledgers()?;
            let all = store.signatures(&heads, earlier)?;
            return Ok(Looked {
                found: Signatures::of(&all.ledgers, &all.accepted_earlier),
                published: heads.into_values().flatten().collect(),
                unknown: None,
            });
        }
        Asked::No(reason) => (reason, None),
        Asked::Unknown(reason, problem) => (reason, Some(problem)),
    };
    Ok(Looked {
        found: Signatures::without(reason),
        published: BTreeSet::new(),
        unknown,
    })
}

impl Looked {
    /// What could not be found out, and what to do about it.
    pub fn problem(&self, layout: &Layout, program: &str) -> Option<String> {
        match self.found.outcome() {
            Outcome::NotChecked(Reason::NoSignatureProgram) => {
                problem(&self.found, layout, program)
            }
            _ => self.unknown.clone(),
        }
    }
}

/// The counts of what was looked at, after the reason why it is no verdict.
pub fn detail(found: &Signatures) -> String {
    let counts = [
        (found.accepted(), "accepted"),
        (found.unsigned(), "unsigned"),
        (found.refused(), "refused"),
        (found.unverified(), "not verified"),
    ];
    // Nearly always the program is there.
    let has_all = found.unverified() > 0;
    let counts = counts.iter().take(if has_all { 4 } else { 3 });
    let counts: Vec<String> = counts
        .map(|(count, word)| format!("{} {word}", digits(*count)))
        .collect();
    let counts = format!(
        "{} checked now: {}; {} accepted by an earlier check",
        things(found.checked(), "published commit"),
        counts.join(", "),
        digits(found.accepted_earlier())
    );
    match (found.not_looked(), found.outcome()) {
        (Some(reason), _) => reason.to_string(),
        (None, Outcome::NotChecked(reason)) => format!("{reason}; {counts}"),
        (None, _) => counts,
    }
}

/// The lines below the results.
pub fn below(found: &Signatures, layout: &Layout) -> Vec<String> {
    let count = found.failures().saturating_add(found.unverified());
    if count == 0 {
        return Vec::new();
    }
    let mut lines = vec![format!("signatures: {}", things(count, "problem"))];
    for remote in found.not_read() {
        lines.push(format!(
            "  the ledger of {remote}: not all of its history can be read, so it is not known what was published there"
        ));
    }
    let shown = found.failing().iter().take(SHOWN);
    lines.extend(shown.map(|one| {
        let (commit, remotes) = (one.commit.as_str(), one.remotes.join(", "));
        format!("  {commit} ({remotes}): {}", words(one.why))
    }));
    let of_commits = count.saturating_sub(found.not_read().len() as u64);
    let more = of_commits.saturating_sub(SHOWN as u64);
    if more > 0 {
        lines.push(format!("  and {} more", digits(more)));
    }
    if found.unsigned() > 0 {
        lines.push(
            "  A published commit cannot be signed afterwards, so this check goes on naming it. The next one that 'sync' signs covers all records before it."
                .to_string(),
        );
    }
    if let Some(command) = command(found, layout, Unproven::NotAccepted) {
        lines.push(format!(
            "  To see why Git does not accept one, run here: {command}"
        ));
    }
    lines
}

fn words(why: Unproven) -> &'static str {
    match why {
        Unproven::NotSigned => "it has no signature",
        Unproven::NotAccepted => "Git does not accept its signature",
        Unproven::CannotVerify => "Git could not run the program that checks its signature",
    }
}

/// What to do when Git could not run the program for some signature.
fn problem(found: &Signatures, layout: &Layout, program: &str) -> Option<String> {
    let command = command(found, layout, Unproven::CannotVerify)?;
    Some(format!(
        "Git could not run the program that checks signatures ({}). To see what it says, run here: {command}. Correct gpg.format, gpg.program, gpg.ssh.program or gpg.x509.program, or install the program, and run '{program} verify' again.",
        things(found.unverified(), "commit")
    ))
}

/// The command with which a person sees Git's own words for the first commit that has this fault. They name the owner of the
/// key, so they are not repeated here.
fn command(found: &Signatures, layout: &Layout, why: Unproven) -> Option<String> {
    let one = found.failing().iter().find(|one| one.why == why)?;
    // In single quotes everything but a single quote stands for itself.
    let objects = format!("{}/objects", layout.store()).replace('\'', "'\\''");
    let commit = one.commit.as_str();
    Some(format!(
        "GIT_OBJECT_DIRECTORY='{objects}' git verify-commit {commit}"
    ))
}

/// What the JSON has beside the result, when somebody looked.
pub fn facts(found: &Signatures) -> Vec<(&'static str, Json)> {
    if found.not_looked().is_some() {
        return Vec::new();
    }
    let remotes = |names: &[String]| Json::Array(names.iter().cloned().map(Json::String).collect());
    vec![
        ("checked", integer(found.checked())),
        ("accepted", integer(found.accepted())),
        ("unsigned", integer(found.unsigned())),
        ("refused", integer(found.refused())),
        ("notVerified", integer(found.unverified())),
        ("acceptedEarlier", integer(found.accepted_earlier())),
        ("remotesNotRead", remotes(found.not_read())),
        (
            "commits",
            Json::Array(found.failing().iter().map(failing).collect()),
        ),
    ]
}

fn failing(one: &Failing) -> Json {
    let remotes = one.remotes.iter().cloned().map(Json::String).collect();
    object([
        ("commit", Json::String(one.commit.as_str().to_string())),
        ("remotes", Json::Array(remotes)),
        ("reason", Json::String(one.why.to_string())),
    ])
}
