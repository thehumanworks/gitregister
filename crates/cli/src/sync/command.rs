//! `sync`: brings a remote and this clone to the same records (REQ-SYNC-003).

use register_core::json::Json;
use register_host::{HostError, Limits};
use register_render::terminal::Safe;

use super::publish::sync;
use super::report;
use super::settings::{self, Key, Settings};
use super::synced::{Asking, Synced, Wish};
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
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, limits: Limits, program: &str) -> Answer {
    match all(machine, asked, limits, program) {
        Ok(answer) => answer,
        Err(problem) => Answer::failed(problem),
    }
}

fn all(
    machine: &mut impl Machine,
    asked: &Asked<'_>,
    limits: Limits,
    program: &str,
) -> Result<Answer, String> {
    let of_host = |error| advice::of_host(&error, program);
    let wish = wish(asked, program)?;
    let layout = enter(machine, program)?;
    let settings = Settings::read(machine).map_err(of_host)?;
    let named = asked.remote.map(|remote| known(&settings, remote));
    let named = named.transpose()?;
    let remotes = match &named {
        Some(remote) => vec![remote.clone()],
        None => settings.synced(),
    };
    if remotes.is_empty() {
        return Ok(nothing_enabled(asked.is_dry, program));
    }
    match store_state(machine, &layout).map_err(of_host)? {
        StoreState::Present => {}
        StoreState::Broken => return Err(advice::of_broken_store(&layout, program)),
        StoreState::Absent if asked.had_register => return Err(of_host(HostError::NoStore)),
        StoreState::Absent => {
            machine.ensure_store().map_err(of_host)?;
        }
    }

    let asking = Asking {
        wish,
        is_dry: asked.is_dry,
        limits,
        program,
    };
    let mut done: Vec<Synced> = Vec::new();
    for remote in &remotes {
        done.push(sync(machine, &layout, remote, &asking));
        // No other remote is asked for a register that went, and nothing is enabled for it. When this command made it,
        // `with_register` does not know that it went.
        still_there(machine, program)?;
    }
    let mut answer = report::answer(&done, asked.is_dry, program);
    fail_of(&mut answer, done.iter().map(|one| &one.received));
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
