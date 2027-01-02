//! `purge`: removes a session here and on every remote that may hold something of it (REQ-PRIV-002).
//!
//! The order is that of ARCHITECTURE section 5.6: the file of the session with the remotes that may hold something, the
//! tombstone, the refs and the state, the objects, the remotes. A run that was killed anywhere is completed by the next
//! command, which goes on from the file.

pub mod events;
mod here;
mod report;

use register_core::event::RemoteName;
use register_core::ids::SessionKey;
use register_core::ledger::Ledger;
use register_host::{HostError, Layout, Limits};

use crate::advice;
use crate::machine::Machine;
use crate::named;
use crate::output::Answer;
use crate::place::{StoreState, enter, still_there, store_state, take_lock};
use crate::sync::receive::By;
use crate::sync::removal::{self, May, Removed};
use crate::sync::synced::{Asking, Signatures, Wish};
use here::Here;

/// What the user typed, and what was there then.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    /// Whether there was a register when the command began, as far as that can be told. Then none is made.
    pub had_register: bool,
    pub session: &'a str,
    pub is_dry: bool,
    /// A remote that is not to be tried any more.
    pub give_up: Option<&'a str>,
}

/// What came of it, for the report.
struct Done {
    session: SessionKey,
    here: Here,
    remotes: Vec<Visited>,
    /// What went wrong in this clone, a sentence each.
    problems: Vec<String>,
}

/// A remote of the report.
enum Visited {
    Tried(Box<Removed>),
    /// A dry run asks it nothing.
    Would(RemoteName, removal::Place),
    /// Nobody goes there any more.
    GivenUp(RemoteName),
}

/// The answer of `gitregister purge`.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, limits: Limits, program: &str) -> Answer {
    match purge(machine, asked, limits, program) {
        Ok(done) => report::answer(&done, asked.is_dry, program),
        Err(problem) => Answer::failed(problem),
    }
}

fn purge(
    machine: &mut impl Machine,
    asked: &Asked<'_>,
    limits: Limits,
    program: &str,
) -> Result<Done, String> {
    let of_host = |error| advice::of_host(&error, program);
    let layout = enter(machine, program)?;
    let state = store_state(machine, &layout).map_err(of_host)?;
    if state == StoreState::Broken {
        return Err(advice::of_broken_store(&layout, program));
    }
    if state == StoreState::Absent && asked.had_register {
        return Err(of_host(HostError::NoStore));
    }
    let name = named::parse(asked.session, program)?;
    let given_up = asked.give_up.map(|remote| {
        // Somebody may have typed a URL with a password.
        RemoteName::new(remote).ok_or_else(|| {
            "what '--give-up' takes is the name of a remote, and not a URL. The last run, and every 'sync', says where the deletion waits."
                .to_string()
        })
    });
    let given_up = given_up.transpose()?;
    let given_up = given_up.as_ref();
    if state == StoreState::Absent {
        // Digits are those of a session that is recorded, and here is none.
        let session = name.among(&Ledger::new(), program)?;
        if given_up.is_some() {
            return Err(of_host(HostError::NoStore));
        }
        if asked.is_dry {
            return Ok(Done {
                session,
                here: Here::default(),
                remotes: Vec::new(),
                problems: Vec::new(),
            });
        }
        // The tombstone keeps the session out of here, so there has to be a place for it.
        machine.ensure_store().map_err(of_host)?;
    }
    let done = match asked.is_dry {
        true => would(machine, &layout, &name, given_up, program)?,
        false => {
            let lock = take_lock(machine, &layout, program)?;
            let cleared = here::clear(machine, &layout, &name, given_up, lock, program);
            // The system releases it when this program ends, if this fails.
            let _ = machine.unlock(&layout.lock());
            still_there(machine, program)?;
            let asking = Asking {
                by: By::OtherCommand,
                wish: Wish::Plain,
                is_dry: false,
                limits,
                program,
                before: None,
            };
            visit(machine, &layout, cleared?, &asking)?
        }
    };
    let mut done = done;
    done.remotes.extend(given_up.cloned().map(Visited::GivenUp));
    still_there(machine, program)?;
    Ok(done)
}

/// What a run would do, as far as this clone knows.
fn would(
    machine: &mut impl Machine,
    layout: &Layout,
    name: &named::Name,
    given_up: here::GivenUp<'_>,
    program: &str,
) -> Result<Done, String> {
    let found = here::look(machine, layout, name, program)?;
    let leaving = here::waiting(machine, layout, &found, given_up, program)?;
    let remotes = leaving.note.remotes().iter().map(|one| {
        let place = removal::place(machine, layout, &one.remote, program);
        Visited::Would(one.remote.clone(), place)
    });
    Ok(Done {
        remotes: remotes.collect(),
        session: found.session,
        here: found.here,
        problems: Vec::new(),
    })
}

/// Goes to each remote that is not done, and notes how it ended there.
fn visit(
    machine: &mut impl Machine,
    layout: &Layout,
    cleared: here::Cleared,
    asking: &Asking<'_>,
) -> Result<Done, String> {
    let here::Cleared {
        session,
        here,
        waiting,
        mut problems,
    } = cleared;
    let mut remotes = Vec::new();
    for one in waiting.remotes() {
        let may = May::DeleteAsOrdered;
        let (remote, signatures) = (&one.remote, &mut Signatures::default());
        let removed = removal::remove(machine, layout, remote, &session, may, signatures, asking);
        still_there(machine, asking.program)?;
        problems.extend(removed.not_noted.clone());
        remotes.push(Visited::Tried(Box::new(removed)));
    }
    Ok(Done {
        session,
        here,
        remotes,
        problems,
    })
}
