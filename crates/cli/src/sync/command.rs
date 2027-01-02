//! `sync`: brings a remote and this clone to the same records (REQ-SYNC-003).

use std::collections::BTreeSet;

use register_core::event::RemoteName;
use register_core::json::Json;
use register_host::{HostError, Layout, Limits};
use register_render::terminal::Safe;

use super::auto;
use super::markers::Markers;
use super::publish::publish;
use super::purging::{self, Notes};
use super::receive::By;
use super::removal::{self, Waited};
use super::report;
use super::settings::{self, Key, Settings};
use super::synced::{Asking, Published, Signatures, Synced, Wish};
use super::{leaving, left};
use crate::advice;
use crate::fetch::{fail, fail_of, known};
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{StoreState, enter, still_there, store_state};

/// What the user typed, and what was there then.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    /// Whether there was a register when the command began, as far as that can be told. Then none is made.
    pub had_register: bool,
    pub remote: Option<&'a str>,
    pub is_dry: bool,
    pub accept: bool,
    pub restore: bool,
}

/// The answer of `gitregister sync`.
///
/// `markers` are those of the pushes that were read before the drain with which the command began.
pub fn run(
    machine: &mut impl Machine,
    asked: &Asked<'_>,
    markers: &Markers,
    limits: Limits,
    program: &str,
) -> Answer {
    match all(machine, asked, markers, limits, program) {
        Ok(answer) => answer,
        Err(problem) => Answer::failed(problem),
    }
}

fn all(
    machine: &mut impl Machine,
    asked: &Asked<'_>,
    markers: &Markers,
    limits: Limits,
    program: &str,
) -> Result<Answer, String> {
    let of_host = |error| advice::of_host(&error, program);
    let wish = wish(asked, program)?;
    let layout = enter(machine, program)?;
    let settings = Settings::read(machine).map_err(of_host)?;
    let named = asked.remote.map(|remote| known(&settings, remote));
    let named = named.transpose()?;
    let state = store_state(machine, &layout).map_err(of_host)?;
    // What a purge has not finished in this clone comes before anything else (ARCHITECTURE section 5.6).
    let leaving::Again {
        mut problems,
        unknown,
        notes,
        before,
    } = match state {
        StoreState::Present if !asked.is_dry => leaving::again(machine, &layout, program),
        _ => leaving::Again::default(),
    };
    if !problems.is_empty() {
        // It waited for the lock, and nothing is asked for a register that went meanwhile.
        still_there(machine, program)?;
    }
    // After it, because it can note a deletion that waits at a remote.
    let waiting = purging::all(machine, &layout).map_err(of_host)?;
    let remotes = match &named {
        Some(remote) => vec![remote.clone()],
        None => with_waiting(&settings, &waiting),
    };
    if remotes.is_empty() {
        problems.extend(unknown);
        let mut answer = nothing_enabled(asked.is_dry, program);
        answer.notes.extend(notes);
        answer.notes.extend(waiting.unreadable(program));
        left::tell(machine, &layout, problems, &mut answer, program)?;
        return Ok(answer);
    }
    match state {
        StoreState::Present => {}
        StoreState::Broken => return Err(advice::of_broken_store(&layout, program)),
        StoreState::Absent if asked.had_register => return Err(of_host(HostError::NoStore)),
        StoreState::Absent => {
            machine.ensure_store().map_err(of_host)?;
        }
    }

    let asking = Asking {
        by: By::Person,
        wish,
        is_dry: asked.is_dry,
        limits,
        program,
        before: Some(&before),
    };
    let mut done: Vec<Synced> = Vec::new();
    for remote in &remotes {
        let one = sync(machine, &layout, remote, &asking);
        if one.is_finished {
            // What follows is for a push, and not for the person who typed the command.
            machine.ask_nobody(true);
            auto::go_on(machine, &layout, remote, &asking, markers.clone());
            machine.keep_ssh_quiet(false);
            machine.ask_nobody(false);
        }
        done.push(one);
        // No other remote is asked for a register that went, and nothing is enabled for it. When this command made it,
        // `with_register` does not know that it went.
        still_there(machine, program)?;
    }
    let waiting = purging::all(machine, &layout).map_err(of_host)?;
    let mut answer = report::answer(&done, asked.is_dry, program);
    answer.notes.extend(notes);
    answer.notes.extend(waiting.unreadable(program));
    fail_of(&mut answer, done.iter().map(|one| &one.received));
    left::tell(machine, &layout, problems, &mut answer, program)?;
    // The next run without a name takes it too, as after `fetch`.
    if let (Some(remote), Some(one)) = (&named, done.first())
        && one.received.merge.is_some()
        && !asked.is_dry
        && !settings.of(remote).fetch
        && let Err(problem) = settings::enable(machine, remote, Key::Fetch, "true", program)
    {
        fail(&mut answer, vec![problem.clone()], problem);
    }
    still_there(machine, program)?;
    Ok(answer)
}

/// Synchronises with one remote. What a purge has left to do there is done first (ARCHITECTURE section 5.6), whether anything
/// is shared with the remote or not. Only what the user decides about a lost or replaced history comes before it, because
/// nothing can be published to such a remote.
pub fn sync(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    asking: &Asking<'_>,
) -> Synced {
    match removal::begin(machine, layout, remote, asking) {
        Ok(None) => {}
        Ok(Some(published)) => return ended(remote, published),
        Err(stop) => {
            let mut done = Synced::new(remote);
            done.stop(Published::NotTried, stop);
            return done;
        }
    }
    let is_plain = asking.wish == Wish::Plain;
    let mut tried = BTreeSet::new();
    let mut waited = Ok(Vec::new());
    let mut signatures = Signatures::default();
    if is_plain {
        waited = removal::finish(machine, layout, remote, &mut tried, &mut signatures, asking);
    }
    if let Some(published) = signatures.back {
        return ended(remote, published);
    }
    let mut done = publish(machine, layout, remote, signatures, asking);
    if done.signatures.back.is_some() {
        return done;
    }
    // It can bring a purge, or cross one of this clone. In a dry run nothing new is noted.
    let is_after = match is_plain {
        true => !asking.is_dry,
        false => done.is_done(),
    };
    if is_after && let Ok(before) = &mut waited {
        let signatures = &mut done.signatures;
        match removal::finish(machine, layout, remote, &mut tried, signatures, asking) {
            Ok(more) => before.extend(more),
            Err(problem) => waited = Err(problem),
        }
    }
    match waited {
        Ok(waited) => {
            for one in &waited {
                if let Waited::Tried(removed) = one {
                    removed.pass_on(&mut done);
                }
                if let Waited::Not(problem) = one {
                    done.received.problem.get_or_insert(problem.clone());
                }
            }
            done.waited = waited;
        }
        Err(problem) => {
            done.received.problem.get_or_insert(problem);
        }
    }
    done
}

/// What came of a run that is not to go on at this remote. There is nothing to say about it, because nobody typed it.
fn ended(remote: &RemoteName, published: Published) -> Synced {
    Synced {
        published,
        ..Synced::new(remote)
    }
}

/// The remotes that a run without a name goes to: those that are enabled, and those where a deletion waits, as long as Git
/// has a remote of that name.
fn with_waiting(settings: &Settings, waiting: &Notes) -> Vec<RemoteName> {
    let mut remotes = settings.synced();
    let more = waiting.remotes().into_iter().map(|(remote, _)| remote);
    let more = more.filter(|remote| settings.of(remote).is_remote);
    let more: Vec<RemoteName> = more.filter(|remote| !remotes.contains(remote)).collect();
    remotes.extend(more);
    remotes.sort_by(|one, other| one.as_str().cmp(other.as_str()));
    remotes
}

fn wish(asked: &Asked<'_>, program: &str) -> Result<Wish, String> {
    let wish = match (asked.accept, asked.restore) {
        (false, false) => return Ok(Wish::Plain),
        (true, true) => {
            return Err(format!(
                "'--accept' takes what the remote has now, and '--restore' puts back what it had, so only one of them can be given. Run '{program} help sync'."
            ));
        }
        (true, false) => Wish::Accept,
        (false, true) => Wish::Restore,
    };
    if asked.remote.is_none() {
        let option = if asked.accept {
            "--accept"
        } else {
            "--restore"
        };
        return Err(format!(
            "'{option}' is about one remote: '{program} sync {option} <remote>'."
        ));
    }
    Ok(wish)
}

fn nothing_enabled(is_dry: bool, program: &str) -> Answer {
    let line = format!(
        "No remote is enabled, so nothing was fetched or sent. '{program} fetch <remote>' takes what others shared there, and '{program} share <remote>' shows what sharing with it means."
    );
    Answer {
        json: vec![
            ("isDryRun".to_string(), Json::Bool(is_dry)),
            ("remotes".to_string(), Json::Array(Vec::new())),
        ],
        ..Answer::done(vec![Safe::escape(&line)])
    }
}
