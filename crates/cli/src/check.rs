//! `check`: a verdict for a range and the published ledgers (REQ-FORGE-003).

mod content;
mod range;
mod show;

use register_core::check::{self, History, Policy, RemoteLedger};
use register_core::ids::CommitId;
use register_core::verify::NotInLedger;
use register_host::{Host, Store};

use crate::code::Code;
use crate::config::{self, SignedFrom};
use crate::machine::Machine;
use crate::output::{Answer, Status};
use crate::place::{enter_store, open};
use crate::{advice, up_to_date, verify};

/// What the user asked for.
pub struct Asked<'a> {
    pub range: &'a str,
    pub policies: Vec<&'a str>,
    pub fetch: bool,
    pub as_json: bool,
}

/// Runs the requested policies once each, in the order of FORMATS section 8.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    let names = Policy::ALL.map(Policy::as_str);
    if asked.policies.is_empty() || asked.policies.iter().any(|name| !names.contains(name)) {
        return Answer::failed(format!(
            "Give --policy at least once with one of {}. Run '{program} help check'.",
            names.join(", ")
        ));
    }
    let mut answer = up_to_date(machine, program, true, |machine, is_read| {
        check(machine, asked, !is_read, program).unwrap_or_else(Answer::failed)
    });
    // This belongs after the warnings about a fetch or an unread queue.
    if answer.status == Status::No {
        answer
            .notes
            .push("a policy was violated. Review the failures above.".to_string());
    }
    answer
}

fn check(
    machine: &mut impl Machine,
    asked: &Asked<'_>,
    queue_not_read: bool,
    program: &str,
) -> Result<Answer, String> {
    let wants = |policy: Policy| asked.policies.contains(&policy.as_str());
    let layout = enter_store(machine, program)?;
    let ledger = head(&mut open(machine, &layout), program)?;
    let agents = wants(Policy::Linked)
        .then(|| config::agents(machine))
        .transpose()
        .map_err(|error| advice::of_config(&error, program))?;
    let mut code = Code::new(machine, &layout, program)?;
    if let Some(more) = agents.as_deref() {
        code.keep_agents(more);
    }
    let mut range = range::read(&mut code, asked.range, agents.is_some(), queue_not_read)?;
    let mut notes = Vec::new();
    let sessions = if wants(Policy::Transcripts) {
        Some(content::collect(
            machine,
            &layout,
            &mut range,
            asked.fetch,
            &mut notes,
            program,
        )?)
    } else {
        if agents.is_some() {
            range::links(&mut open(machine, &layout), &ledger, &mut range)
                .map_err(|error| advice::of_store(&error, program))?;
        }
        None
    };
    let mut verdicts = Vec::new();
    if let Some(agents) = agents {
        verdicts.push(check::linked(&range, &agents));
    }
    if let Some(sessions) = sessions {
        verdicts.push(check::transcripts(&range, &sessions));
    }
    if wants(Policy::Signed) {
        let says = SignedFrom::read(machine).map_err(|error| advice::of_config(&error, program))?;
        // Never consult state/verified: the user's keys and trust can have changed.
        let histories = verify::histories(&mut open(machine, &layout), &says, None)
            .map_err(|error| advice::of_store(&error, program))?;
        let ledgers = match histories {
            Ok(checked) => checked.all.ledgers,
            Err(NotInLedger(remote)) => {
                notes.push(advice::of_config(&config::not_in_ledger(&remote), program));
                vec![RemoteLedger {
                    remote,
                    history: History::NotRead,
                }]
            }
        };
        verdicts.push(check::signed(&range, &ledgers));
    }
    let mut answer = show::answer(
        range.commits.len(),
        range.is_cut,
        &verdicts,
        program,
        asked.as_json,
    );
    answer.notes = notes;
    Ok(answer)
}

fn head(store: &mut Store<'_, impl Host>, program: &str) -> Result<CommitId, String> {
    store
        .ledger_head()
        .map_err(|error| advice::of_store(&error, program))?
        .ok_or_else(|| {
            format!("This register has no local ledger. Run '{program} fetch <remote>' first.")
        })
}
