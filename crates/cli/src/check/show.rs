//! The results and the fixed limits of each policy (FORMATS section 8).

use register_core::check::{Gap, Item, Outcome, Policy, Verdict, Violation, outcome};
use register_core::json::Json;
use register_render::terminal::Safe;

use crate::output::{Answer, Status, integer, object};
use crate::words::things;

pub(super) fn answer(
    commits: usize,
    is_cut: bool,
    verdicts: &[Verdict],
    program: &str,
    as_json: bool,
) -> Answer {
    let result = outcome(verdicts);
    let mut answer = Answer::done(Vec::new());
    if as_json {
        let range = object([
            ("commits", integer(commits as u64)),
            ("isCut", Json::Bool(is_cut)),
        ]);
        let policies = Json::Array(verdicts.iter().map(policy).collect());
        answer.json = vec![
            ("result".to_string(), word(result.as_str())),
            ("range".to_string(), range),
            ("policies".to_string(), policies),
        ];
    } else {
        if commits == 0 {
            answer.lines.push(Safe::escape("The range has no commits."));
        }
        for verdict in verdicts {
            lines(&mut answer.lines, verdict, program);
        }
    }
    match result {
        Outcome::Holds => {}
        Outcome::Violated => answer.status = Status::No,
        Outcome::NotChecked => {
            answer.status = Status::Failed;
            answer.problem = Some(format!(
                "a policy could not be checked. Review the reasons above and run '{program} check' again."
            ));
        }
    }
    answer
}

fn lines(out: &mut Vec<Safe>, verdict: &Verdict, program: &str) {
    let unit = match verdict.policy {
        Policy::Linked => "marked commit",
        Policy::Transcripts => "session",
        Policy::Signed => "published commit",
    };
    let name = verdict.policy.as_str();
    let result = verdict.result().as_str();
    let count = things(verdict.checked as u64, unit);
    out.push(Safe::escape(&format!("{name}: {result} ({count} checked)")));
    for item in &verdict.failures {
        let mut line = about(item, item.reason.as_str());
        if item.reason == Violation::NoLinkToTheNamedSession
            && let Some(commit) = &item.commit
        {
            line.push_str(&format!(
                ". Run '{program} resolve --write {}'.",
                commit.as_str()
            ));
        }
        out.push(Safe::escape(&line));
    }
    for item in &verdict.not_checked {
        let mut line = about(item, item.reason.as_str());
        line.push_str(match item.reason {
            Gap::NotHere => ". Run again with --fetch.",
            Gap::RangeIsCut => ". Check for a shallow clone or missing commits.",
            Gap::NoRemoteLedger => ". Fetch the remote ledger first.",
            Gap::CannotVerify => ". Check the signature program and signing settings.",
            _ => "",
        });
        out.push(Safe::escape(&line));
    }
    for sentence in verdict.policy.does_not_establish() {
        out.push(Safe::escape(sentence));
    }
}

fn about<R>(item: &Item<R>, reason: &str) -> String {
    let parts = [
        item.commit.as_ref().map(|id| id.as_str()),
        item.mark.map(|mark| mark.as_str()),
        item.session.as_ref().map(|session| session.as_str()),
        item.snapshot.as_ref().map(|id| id.as_str()),
        item.remote.as_deref(),
        item.ledger_commit.as_ref().map(|id| id.as_str()),
    ];
    let mut parts: Vec<_> = parts.into_iter().flatten().collect();
    parts.push(reason);
    format!("  {}", parts.join(": "))
}

fn word(text: &str) -> Json {
    Json::String(text.to_string())
}

fn policy(verdict: &Verdict) -> Json {
    let failures = verdict
        .failures
        .iter()
        .map(|one| item(one, one.reason.as_str()));
    let gaps = verdict
        .not_checked
        .iter()
        .map(|one| item(one, one.reason.as_str()));
    let limits = verdict
        .policy
        .does_not_establish()
        .iter()
        .copied()
        .map(word);
    object([
        ("policy", word(verdict.policy.as_str())),
        ("result", word(verdict.result().as_str())),
        ("checked", integer(verdict.checked as u64)),
        ("failures", Json::Array(failures.collect())),
        ("notChecked", Json::Array(gaps.collect())),
        ("doesNotEstablish", Json::Array(limits.collect())),
    ])
}

fn item<R>(one: &Item<R>, reason: &str) -> Json {
    let pairs = [
        ("commit", one.commit.as_ref().map(|id| word(id.as_str()))),
        (
            "session",
            one.session
                .as_ref()
                .map(|key| object([("key", word(key.as_str())), ("id", word(key.id().as_str()))])),
        ),
        (
            "snapshot",
            one.snapshot.as_ref().map(|id| word(id.as_str())),
        ),
        ("remote", one.remote.as_deref().map(word)),
        (
            "ledgerCommit",
            one.ledger_commit.as_ref().map(|id| word(id.as_str())),
        ),
        ("mark", one.mark.map(|mark| word(mark.as_str()))),
        ("reason", Some(word(reason))),
    ];
    Json::Object(
        pairs
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_string(), value?)))
            .collect(),
    )
}
