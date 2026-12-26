//! `fetch`: brings the ledgers of others into this clone, and sends nothing (REQ-SYNC-007).

use register_core::event::RemoteName;
use register_core::json::Json;
use register_core::sync::transport::shown_url;
use register_host::Limits;
use register_render::terminal::Safe;

use crate::advice;
use crate::machine::Machine;
use crate::output::{Answer, Status};
use crate::place::{StoreState, enter, still_there, store_state};
use crate::sync::receive::{Asked, Received, receive};
use crate::sync::settings::{self, Key, Settings};
use crate::sync::view;
use crate::view::text;
use crate::words::repeated;

/// The answer of `gitregister fetch`.
pub fn run(
    machine: &mut impl Machine,
    remote: Option<&str>,
    limits: Limits,
    program: &str,
) -> Answer {
    match fetch(machine, remote, limits, program) {
        Ok(answer) => answer,
        Err(problem) => Answer::failed(problem),
    }
}

fn fetch(
    machine: &mut impl Machine,
    remote: Option<&str>,
    limits: Limits,
    program: &str,
) -> Result<Answer, String> {
    let of_host = |error| advice::of_host(&error, program);
    let layout = enter(machine, program)?;
    let settings = Settings::read(machine).map_err(of_host)?;
    let named = remote.map(|remote| known(&settings, remote)).transpose()?;
    let remotes = match &named {
        Some(remote) => vec![remote.clone()],
        None => settings.fetched(),
    };
    if remotes.is_empty() {
        return Ok(nothing_enabled(program));
    }
    match store_state(machine, &layout).map_err(of_host)? {
        StoreState::Present => {}
        StoreState::Broken => return Err(advice::of_broken_store(&layout, program)),
        StoreState::Absent => {
            machine.ensure_store().map_err(of_host)?;
        }
    }

    let asked = Asked {
        accept: false,
        with_heads: false,
        with_sessions: false,
        is_dry: false,
        limits,
        program,
    };
    let mut received: Vec<Received> = Vec::new();
    for remote in &remotes {
        received.push(receive(machine, &layout, remote, &asked));
        // No other remote is asked for a register that went, and nothing is enabled for it. When this command made it,
        // `with_register` does not know that it went.
        still_there(machine, program)?;
    }
    let mut answer = answer(&received, program);
    // The next `fetch` without a name takes it too.
    if let (Some(remote), Some(one)) = (&named, received.first())
        && one.merge.is_some()
        && !settings.of(remote).fetch
        && let Err(problem) = settings::enable(machine, remote, Key::Fetch, "true", program)
    {
        fail(&mut answer, vec![problem.clone()], problem);
    }
    still_there(machine, program)?;
    Ok(answer)
}

/// The remote of this name, which Git or gitregister has a setting for.
pub fn known(settings: &Settings, name: &str) -> Result<RemoteName, String> {
    let remote = RemoteName::new(name);
    let remote = remote.filter(|remote| {
        let found = settings.of(remote);
        found.is_remote || found.is_ours
    });
    // Somebody may have typed a URL with a password.
    remote.ok_or_else(|| {
        format!(
            "there is no remote '{}' here. 'git remote' lists the remotes; give the name of one, and not a URL.",
            repeated(&shown_url(name))
        )
    })
}

fn nothing_enabled(program: &str) -> Answer {
    let line = format!(
        "No remote is enabled, so nothing was fetched. '{program} fetch <remote>' takes what others shared there, and '{program} share <remote>' shows what sharing with it means."
    );
    Answer {
        json: vec![("remotes".to_string(), Json::Array(Vec::new()))],
        ..Answer::done(vec![Safe::escape(&line)])
    }
}

fn answer(received: &[Received], program: &str) -> Answer {
    let lines = received.iter().flat_map(|one| view::lines(one, program));
    let lines = lines.map(|line| Safe::escape(&line)).collect();
    let remotes = received.iter().map(view::members).map(Json::Object);
    let mut answer = Answer {
        json: vec![("remotes".to_string(), Json::Array(remotes.collect()))],
        ..Answer::done(lines)
    };
    fail_of(&mut answer, received.iter());
    answer
}

/// Adds what is not done with each remote, and one sentence about all of them.
pub fn fail_of<'a>(answer: &mut Answer, received: impl Iterator<Item = &'a Received>) {
    let failed = received.filter_map(|one| {
        let problem = one.problem.as_ref()?;
        Some((one.remote.as_str(), problem))
    });
    let failed: Vec<(&str, &String)> = failed.collect();
    let sentences: Vec<String> = failed
        .iter()
        .map(|(remote, problem)| format!("{remote}: {problem}"))
        .collect();
    let all = match sentences.as_slice() {
        [] => return,
        [one] => one.clone(),
        _ => {
            let names: Vec<&str> = failed.iter().map(|(remote, _)| *remote).collect();
            format!(
                "not done: {}. The error of each says what to do.",
                names.join(", ")
            )
        }
    };
    fail(answer, sentences, all);
}

/// Adds what went wrong: a sentence for each thing on standard error, and one for all of them in the document. It is not
/// [`Answer::problem`], which would be a line on standard error too.
pub fn fail(answer: &mut Answer, sentences: Vec<String>, all: String) {
    answer.notes.extend(sentences);
    answer.json.push(("error".to_string(), text(&all)));
    answer.status = Status::Failed;
}
