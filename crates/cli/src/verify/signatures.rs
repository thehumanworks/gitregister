//! The signatures of the published ledgers: whether anybody asks for them, and the words for what was found.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::CommitId;
use register_core::json::Json;
use register_core::sync::sign::{Required, SETTINGS, Settings};
use register_core::verify::{
    Failing, NotInLedger, Outcome, Reason, Signatures, Unproven, Unsigned, Verified,
};
use register_host::{Host, Layout, Published, Store, StoreError};

use crate::advice;
use crate::config::{self, ConfigError, SignedFrom};
use crate::output::{integer, object};
use crate::words::{digits, things};

/// The most commits that the text names. The JSON has all that were kept.
const SHOWN: usize = 10;

/// Whether the signatures are looked at.
pub enum Asked {
    /// They are, but for those that this leaves out.
    Yes(SignedFrom),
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
        Required::Yes => asked_for(host, program),
        Required::No => Asked::No(Reason::NotRequired),
        Required::Unknown(key) => {
            let problem =
                format!("{key} is neither true nor false, so the signatures were not checked");
            let error = ConfigError::unusable(key, problem);
            Asked::Unknown(Reason::NoBoolean(key), advice::of_config(&error, program))
        }
    }
}

/// Signatures are asked for: from where on, for each remote.
pub fn asked_for(host: &mut impl Host, program: &str) -> Asked {
    match SignedFrom::read(host) {
        Ok(from) => Asked::Yes(from),
        Err(error) => Asked::Unknown(Reason::NoSignedFrom, advice::of_config(&error, program)),
    }
}

/// What a check of the signatures gives.
pub struct Looked {
    pub found: Signatures,
    /// The newest commit of each published ledger, from which the check began.
    pub published: BTreeSet<CommitId>,
    /// The commits that `signedFrom` names, for the remotes that have a ledger here.
    pub from: BTreeSet<CommitId>,
    unsigned: Vec<(String, Unsigned)>,
    /// What to do when it cannot be told whether signatures are asked for.
    unknown: Option<String>,
}

/// Looks at the signatures when somebody asks for them. The commits that `earlier` has as accepted are not looked at again,
/// when the same was left out then.
pub fn look<H: Host>(
    store: &mut Store<'_, H>,
    asked: Asked,
    earlier: Option<&Verified>,
    program: &str,
) -> Result<Looked, StoreError> {
    let says = match asked {
        Asked::Yes(says) => says,
        Asked::No(reason) => return Ok(Looked::nothing(reason, None)),
        Asked::Unknown(reason, problem) => return Ok(Looked::nothing(reason, Some(problem))),
    };
    let checked = match histories(store, &says, earlier)? {
        Ok(checked) => checked,
        Err(NotInLedger(remote)) => {
            let error = advice::of_config(&config::not_in_ledger(&remote), program);
            let problem = format!(
                "{error} Without the key '{program} verify --require-signed' names the commits that have no signature."
            );
            return Ok(Looked::nothing(Reason::NotInLedger, Some(problem)));
        }
    };
    let all = checked.all;
    Ok(Looked {
        found: Signatures::of(&all.ledgers, &all.accepted_earlier),
        published: checked.published,
        from: checked.from,
        unsigned: all.unsigned,
        unknown: None,
    })
}

/// The signatures before they are counted for `verify` or judged for `check`.
pub(crate) struct Histories {
    pub all: Published,
    published: BTreeSet<CommitId>,
    from: BTreeSet<CommitId>,
}

/// Reads the full history of each remote. Only an incremental `verify` brings an earlier result.
pub(crate) fn histories(
    store: &mut Store<'_, impl Host>,
    says: &SignedFrom,
    earlier: Option<&Verified>,
) -> Result<Result<Histories, NotInLedger>, StoreError> {
    let heads = store.published_ledgers()?;
    let mut from = BTreeMap::new();
    for remote in heads.keys() {
        match says.of(remote) {
            Ok(named) => from.extend(named.map(|commit| (remote.clone(), commit))),
            Err(_) => return Ok(Err(NotInLedger(remote.clone()))),
        }
    }
    let named: BTreeSet<CommitId> = from.values().cloned().collect();
    let earlier = earlier.filter(|earlier| earlier.signed_from == named);
    let accepted = earlier.map(|earlier| earlier.signed.clone());
    let checked = store.signatures(&heads, &from, &accepted.unwrap_or_default())?;
    Ok(checked.map(|all| Histories {
        all,
        published: heads.into_values().flatten().collect(),
        from: named,
    }))
}

impl Looked {
    /// Nobody looked, for this reason.
    fn nothing(reason: Reason, unknown: Option<String>) -> Looked {
        Looked {
            found: Signatures::without(reason),
            published: BTreeSet::new(),
            from: BTreeSet::new(),
            unsigned: Vec::new(),
            unknown,
        }
    }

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
pub fn detail(looked: &Looked) -> String {
    let found = &looked.found;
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
    let left_out = match looked.from.is_empty() {
        true => String::new(),
        false => format!("; {} left out by signedFrom", digits(found.left_out())),
    };
    let counts = format!(
        "{} checked now: {}; {} accepted by an earlier check{left_out}",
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
pub fn below(looked: &Looked, layout: &Layout) -> Vec<String> {
    let found = &looked.found;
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
        lines.extend(looked.unsigned.iter().filter_map(of_unsigned));
    }
    if let Some(command) = command(found, layout, Unproven::NotAccepted) {
        lines.push(format!(
            "  To see why Git does not accept one, run here: {command}"
        ));
    }
    lines
}

/// A command to leave out unsigned history is offered only for a common beginning before every signature,
/// when the user has named no commit yet.
fn of_unsigned((remote, how): &(String, Unsigned)) -> Option<String> {
    match how {
        Unsigned::BesideSigned(commit) => Some(format!(
            "  In the ledger of {remote}, {} has no signature and was joined with a separate line of signed history. Ask who published it.",
            commit.as_str()
        )),
        Unsigned::AfterSigned(commit) => Some(format!(
            "  In the ledger of {remote}, {} has no signature and came after commits that have one. Ask who published it.",
            commit.as_str()
        )),
        // It can be on a side branch that forks before the named commit, so it is not said to come after that one.
        Unsigned::NotLeftOut(commit) => Some(format!(
            "  In the ledger of {remote}, {} has no signature and is neither the commit that signedFrom names nor one before it. Ask who published it.",
            commit.as_str()
        )),
        // The command has to stand on one line.
        Unsigned::Beginning(_) if remote.chars().any(char::is_control) => None,
        Unsigned::Beginning(last) => Some(format!(
            "  If the ones of {remote} are from before your team signed, this leaves them out of the check: git config --local '{}' {}",
            in_quotes(&config::signed_from_of(remote)),
            last.as_str()
        )),
    }
}

/// In single quotes everything but a single quote stands for itself for a shell.
fn in_quotes(text: &str) -> String {
    text.replace('\'', "'\\''")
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
    let objects = in_quotes(&format!("{}/objects", layout.store()));
    let commit = one.commit.as_str();
    Some(format!(
        "GIT_OBJECT_DIRECTORY='{objects}' git verify-commit {commit}"
    ))
}

/// What the JSON has beside the result, when somebody looked.
pub fn facts(looked: &Looked) -> Vec<(&'static str, Json)> {
    let found = &looked.found;
    if found.not_looked().is_some() {
        return Vec::new();
    }
    let remotes = |names: &[String]| Json::Array(names.iter().cloned().map(Json::String).collect());
    let mut facts = vec![
        ("checked", integer(found.checked())),
        ("accepted", integer(found.accepted())),
        ("unsigned", integer(found.unsigned())),
        ("refused", integer(found.refused())),
        ("notVerified", integer(found.unverified())),
        ("acceptedEarlier", integer(found.accepted_earlier())),
    ];
    if !looked.from.is_empty() {
        facts.push(("leftOut", integer(found.left_out())));
    }
    facts.extend([
        ("remotesNotRead", remotes(found.not_read())),
        (
            "commits",
            Json::Array(found.failing().iter().map(failing).collect()),
        ),
    ]);
    facts
}

fn failing(one: &Failing) -> Json {
    let remotes = one.remotes.iter().cloned().map(Json::String).collect();
    object([
        ("commit", Json::String(one.commit.as_str().to_string())),
        ("remotes", Json::Array(remotes)),
        ("reason", Json::String(one.why.to_string())),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-LEDGER-006: the command can be run as it is printed, whatever the name of the remote is.
    #[test]
    fn the_command_is_quoted_for_a_shell() {
        let commit = CommitId::new(&"1".repeat(40)).unwrap();
        let of =
            |remote: &str| of_unsigned(&(remote.to_string(), Unsigned::Beginning(commit.clone())));
        let line = of("a'; b").unwrap();
        let end = format!(
            "git config --local 'register.a'\\''; b.signedFrom' {}",
            commit.as_str()
        );
        assert!(line.ends_with(&end), "{line}");
        assert_eq!(of("a\nb"), None);
    }

    // REQ-LEDGER-006. A signed join can introduce a new unsigned line.
    #[test]
    fn a_parallel_line_is_no_reason_to_skip_a_signature() {
        let commit = CommitId::new(&"1".repeat(40)).unwrap();
        let line =
            of_unsigned(&("origin".to_string(), Unsigned::BesideSigned(commit.clone()))).unwrap();
        assert!(line.contains(commit.as_str()) && line.contains("Ask who published it."));
        assert!(
            !line.contains("git config") && !line.contains("signedFrom"),
            "{line}"
        );
    }
}
