//! Events and their files, made for the tests.

use std::collections::BTreeMap;

use register_core::drain::{Content, File};
use register_core::event::{self, AbsolutePath, Body, Event, EventName, Phase};
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::marker::Markers;

pub const HERE: &str = "/work/project";
pub const ONE: &str = "claude-code:one";
pub const TWO: &str = "claude-code:two";
pub const DAY: u64 = 86_400;

pub fn time(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

pub fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

pub fn path(text: &str) -> AbsolutePath {
    AbsolutePath::new(text).unwrap()
}

/// The commit whose ID is that digit and `number`.
pub fn commit_id(digit: char, number: usize) -> CommitId {
    CommitId::new(&format!("{digit}{number:039x}")).unwrap()
}

/// The name of the event that was written as number `n`.
pub fn name(n: u64) -> EventName {
    EventName::new(n, 7, 0).unwrap()
}

/// Where the transcript of a session lies.
pub fn transcript_of(session: &str) -> String {
    format!("/home/me/{}.jsonl", session.replace(':', "-"))
}

pub fn session(at: u64, session: &str, phase: Phase) -> event::Session {
    event::Session {
        at: time(at),
        session: key(session),
        phase,
        transcript: path(&transcript_of(session)),
        cwd: path(HERE),
        also: Vec::new(),
        is_outside: false,
    }
}

/// A commit in `HERE`. A marker is a provider, or a session key when it names the session.
pub fn commit(at: u64, id: &CommitId, markers: &[&str]) -> event::Commit {
    let markers = markers.iter().map(|marker| match marker.split_once(':') {
        Some((provider, native)) => (provider.to_string(), Some(native.to_string())),
        None => (marker.to_string(), None),
    });
    event::Commit {
        at: time(at),
        commit: id.clone(),
        worktree: path(HERE),
        markers: Markers::new(markers.collect::<BTreeMap<_, _>>()).unwrap(),
    }
}

pub fn bytes(body: Body) -> Vec<u8> {
    Event::new(body).unwrap().encode().to_vec()
}

pub fn file(name: impl ToString, bytes: Vec<u8>) -> File {
    File {
        name: name.to_string(),
        content: Content::Bytes(bytes),
    }
}
