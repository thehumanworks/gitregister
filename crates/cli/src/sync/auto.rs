//! A push starts one detached process. It waits for the Git that pushes, then does a sync
//! for each remote that follows those commits (D83, D103, AutoSync.tla).

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::num::NonZeroU32;
use std::time::Duration;

use register_core::event::{RemoteName, Updates};
use register_core::sync::RemoteError;
use register_host::log::{self, Entry, Kind};
use register_host::transport::Transport;
use register_host::{Host, Layout, Limits, pushing};

use super::markers::{BLIND, Ended, Markers};
use super::settings::Settings;
use super::state::{Files, Name};
use super::synced::{Asking, Origin, Published, Synced, Wish};
use super::{command, leaving, report};
use crate::drain;
use crate::machine::Machine;
use crate::place::{enter, still_there};

const PROGRAM: &str = "gitregister";

/// The private call from the hook. No option of a person's sync can travel with it.
pub(crate) struct Call {
    pushed: RemoteName,
    pusher: Option<NonZeroU32>,
    updates: BTreeSet<String>,
}

pub(crate) fn call(arguments: &[OsString]) -> Option<Call> {
    let [sync, after, name, rest @ ..] = arguments else {
        return None;
    };
    if sync != "sync" || after != "--after-push" {
        return None;
    }
    let (rest, updates) = match rest {
        [args @ .., flag, digests] if flag == "--updates" => {
            let ids = digests.to_str()?.split(',').map(str::to_string).collect();
            let updates = Updates::new(ids)?;
            (args, updates.as_slice().iter().cloned().collect())
        }
        _ => (rest, BTreeSet::new()),
    };
    let pusher = match rest {
        [] => None,
        [flag, id] if flag == "--pid" => Some(id.to_str()?.parse().ok()?),
        _ => return None,
    };
    Some(Call {
        pushed: RemoteName::new(name.to_str()?)?,
        pusher,
        updates,
    })
}

fn wait(machine: &mut impl Machine, pusher: Option<NonZeroU32>) -> bool {
    let Some(pid) = pusher else {
        machine.pause(Duration::from_secs(BLIND));
        return true;
    };
    for _ in 0..3000 {
        if pushing::gone(pid) {
            return true;
        }
        machine.pause(Duration::from_millis(200));
    }
    pushing::gone(pid)
}

/// No question to the user, even when called from a terminal. An unobservable or very long
/// push keeps its marker: there is no safe place to start the drain yet.
pub(crate) fn after_push(machine: &mut impl Machine, call: Call) {
    let Ok(layout) = enter(machine, PROGRAM) else {
        return;
    };
    let Ok(set) = Settings::for_push(machine) else {
        log_end(machine, &layout, None);
        return;
    };
    let remotes: Vec<_> = set
        .followers(&call.pushed)
        .into_iter()
        .filter(|remote| set.of(remote).auto)
        .collect();
    if remotes.is_empty() {
        return;
    }
    if !wait(machine, call.pusher) {
        for _ in remotes {
            log_end(machine, &layout, None);
        }
        return;
    }
    if still_there(machine, PROGRAM).is_err() {
        return;
    }
    machine.automatic(true);
    let mut markers = Markers::read(machine, &layout);
    let mut prepared = None;
    for remote in remotes {
        if still_there(machine, PROGRAM).is_err() {
            break;
        }
        if witnessed(machine, &layout, &remote, &call.updates).as_ref() != Some(&call.pushed) {
            log_end(machine, &layout, None);
            continue;
        }
        let (drained, again) = prepared.get_or_insert_with(|| {
            (
                drain::before_reading(machine),
                leaving::again(machine, &layout, PROGRAM),
            )
        });
        let known = markers.take(&remote);
        let next = round(
            machine,
            &layout,
            &remote,
            &call.pushed,
            known,
            *drained,
            again,
        );
        more(machine, &layout, &remote, next);
    }
}

/// A round made for a push that ended while another run was at work. Even after a sync by
/// hand, each further round is automatic. The original result of a person's command stands.
pub(super) fn more(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    mut next: Option<Ended>,
) {
    while let Some(known) = next {
        if still_there(machine, PROGRAM).is_err() {
            break;
        }
        let Some(code) = witnessed(machine, layout, remote, &known.fresh) else {
            log_end(machine, layout, None);
            break;
        };
        let drained = drain::before_reading(machine);
        let again = leaving::again(machine, layout, PROGRAM);
        next = round(machine, layout, remote, &code, known, drained, &again);
    }
}

/// D110: neither signing, deletion nor publication may start without an observed code update.
/// A remembered refusal suppresses even the look. After it, check again in case settings moved.
fn witnessed(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    updates: &BTreeSet<String>,
) -> Option<RemoteName> {
    if updates.is_empty() {
        return None;
    }
    let code = allowed(machine, layout, remote)?;
    let seen = Transport::new(machine, layout).witnessed(&code, updates);
    matches!(seen, Ok(true)).then_some(code)
}

fn allowed(machine: &mut impl Machine, layout: &Layout, remote: &RemoteName) -> Option<RemoteName> {
    let files = Files::find(machine, layout, remote).ok()?;
    if files.of_other().is_some() || files.link(machine).ok()?.is_some() {
        return None;
    }
    follows(machine, remote, &files)
}

fn round(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    code: &RemoteName,
    known: Ended,
    drained: bool,
    again: &leaving::Again,
) -> Option<Ended> {
    if allowed(machine, layout, remote).as_ref() != Some(code) {
        log_end(machine, layout, None);
        return None;
    }
    let asking = Asking {
        wish: Wish::Plain,
        is_dry: false,
        limits: Limits::default(),
        program: PROGRAM,
        before: Some(&again.before),
    };
    let done = command::sync(
        machine,
        layout,
        remote,
        &asking,
        Origin::Automatic(code.clone()),
    );
    let next = if done.is_done() {
        known.finish(machine, layout, remote, drained)
    } else {
        None
    };
    log_end(machine, layout, Some(&done));
    next
}

/// Asked at the beginning and again under the lock, just before making the directory for a key.
pub(super) fn enabled(
    host: &mut impl Host,
    remote: &RemoteName,
    files: &Files,
    code: &RemoteName,
) -> bool {
    follows(host, remote, files).as_ref() == Some(code)
}

/// Which code remote a permitted sync follows right now.
fn follows(host: &mut impl Host, remote: &RemoteName, files: &Files) -> Option<RemoteName> {
    let set = Settings::for_push(host).ok()?.of(remote);
    if !set.is_remote
        || !set.auto
        || !RemoteError::is_tried_again(files.read(host, Name::Error).ok()?.as_deref())
    {
        return None;
    }
    Some(set.commits.ok()?.unwrap_or_else(|| remote.clone()))
}

fn log_end(machine: &mut impl Machine, layout: &Layout, done: Option<&Synced>) {
    let sent = done.map(report::all_sent).unwrap_or_default();
    let published = done.map_or(Published::NotTried, |done| done.published);
    let kind = match published {
        Published::Done => Kind::Done,
        Published::NothingToSend if !sent.is_empty() => Kind::Done,
        Published::NothingToSend => Kind::NothingToSend,
        Published::NotShared => Kind::NotShared,
        Published::ShareAgain(_) => Kind::ShareAgain,
        Published::NotSigned => Kind::NotSigned,
        Published::Refused => Kind::Refused,
        Published::KeptMoving => Kind::KeptMoving,
        Published::Unreachable => Kind::Unreachable,
        Published::Unfit => Kind::Unfit,
        Published::LeftToAnother => Kind::LeftToAnother,
        Published::NotTried | Published::NotSent => Kind::NotTried,
    };
    let line = Entry::new("auto-sync", kind)
        .with_number("records", sent.paths.len() as u64)
        .with_number("transcripts", sent.transcripts.len() as u64)
        .with_number("refs", sent.refs.len() as u64);
    let _ = log::write(machine, layout, &line);
}
