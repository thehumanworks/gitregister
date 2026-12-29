//! The sessions whose state file could not be written, as the log of the drains says.

use std::collections::BTreeMap;

use register_core::drain::{Operation, Parsed, SessionState};
use register_core::event::Body;
use register_core::ids::{SessionId, SessionKey};
use register_host::log::Kind;
use register_host::{Host, HostError};

use super::last_failure::MAX_READ;
use crate::drain::MAX_SESSION_STATE;

/// How many of these events wait because the state file of a session cannot be written: a drain has said so since the event came, and
/// the file still lacks what the event needs. The events of a session stay until it has what they say, and a commit whose marker names
/// a session stays until there is such a file.
pub fn count(host: &mut impl Host, register: &str, events: &[Body]) -> Result<u64, HostError> {
    let mut told = None;
    let mut number: u64 = 0;
    for event in events {
        let (at, sessions) = match event {
            Body::Session(event) => (event.at, vec![event.session.clone()]),
            Body::Commit(event) => (event.at, event.markers.sessions()),
            Body::Rewrite(_) | Body::Pushed(_) => continue,
        };
        for session in sessions {
            let told = match &told {
                Some(told) => told,
                None => told.insert(read_told(host, register)?),
            };
            let is_told = told
                .get(session.id())
                .is_some_and(|last| *last >= at.seconds());
            if is_told && lacks(host, register, &session, event) {
                number = number.saturating_add(1);
                break;
            }
        }
    }
    Ok(number)
}

/// Whether the state file of the session does not have what the event says, or is not there for a commit. That of a newer version is not
/// written over, and what is about it waits for that version.
fn lacks(host: &mut impl Host, register: &str, session: &SessionKey, event: &Body) -> bool {
    let path = format!("{register}/state/sessions/{}", session.id().as_str());
    let state = host.read_file(&path, MAX_SESSION_STATE).ok();
    match (state.map(|bytes| SessionState::parse(&bytes)), event) {
        (Some(Ok(Parsed::Known(state))), Body::Session(event)) => {
            SessionState::fold(Some(state.clone()), [event]).as_ref() != Some(&state)
        }
        (Some(Ok(Parsed::Known(_) | Parsed::Newer)), _) => false,
        (Some(Err(_)) | None, _) => true,
    }
}

/// When a drain said of a session for the last time that its state file could not be written.
fn read_told(host: &mut impl Host, register: &str) -> Result<BTreeMap<SessionId, u64>, HostError> {
    let mut told = BTreeMap::new();
    for name in ["log.1", "log"] {
        match host.read_file(&format!("{register}/{name}"), MAX_READ) {
            Ok(log) => {
                for (session, at) in log.split(|byte| *byte == b'\n').filter_map(line) {
                    let last = told.entry(session).or_insert(at);
                    *last = at.max(*last);
                }
            }
            Err(error) if error.is_not_found() => {}
            Err(error) => return Err(error),
        }
    }
    Ok(told)
}

/// Reads `<seconds since 1970> drain-write state ... session=<ID>`. No other failure has this operation with this kind and a session.
fn line(line: &[u8]) -> Option<(SessionId, u64)> {
    let mut words = std::str::from_utf8(line).ok()?.split(' ');
    let at = words.next()?.parse().ok()?;
    let is_it = words.next() == Some(Operation::Write.as_str())
        && words.next() == Some(Kind::State.as_str());
    let id = words.find_map(|word| word.strip_prefix("session="));
    Some((SessionId::new(id.filter(|_| is_it)?)?, at))
}

#[cfg(test)]
mod tests {
    use register_core::event::{AbsolutePath, Commit, Phase, Session};
    use register_core::ids::{CommitId, Time};
    use register_core::marker::Markers;
    use register_host::fake::FakeHost;

    use super::*;

    fn event(at: u64) -> Session {
        Session {
            at: Time::new(at).unwrap(),
            session: SessionKey::new("codex:s").unwrap(),
            phase: Phase::Stop,
            transcript: AbsolutePath::new("/s").unwrap(),
            cwd: AbsolutePath::new("/w").unwrap(),
            also: Vec::new(),
            is_outside: false,
        }
    }

    /// A commit whose marker names the same session, or none.
    fn commit(at: u64, session: Option<&str>) -> Commit {
        let markers = BTreeMap::from([("codex".to_string(), session.map(str::to_string))]);
        Commit {
            at: Time::new(at).unwrap(),
            commit: CommitId::new(&"a".repeat(40)).unwrap(),
            worktree: AbsolutePath::new("/w").unwrap(),
            markers: Markers::new(markers).unwrap(),
        }
    }

    // REQ-QUERY-009 (DECISIONS D102): only a line about this session and this failure counts, wherever it is in the two
    // files, when it is not older than the event and the state file still lacks what the event says. A commit waits for the file
    // of the session that its marker names.
    #[test]
    fn an_event_waits_for_its_state_file_when_the_log_says_so() {
        let id = SessionKey::new("codex:s")
            .unwrap()
            .id()
            .as_str()
            .to_string();
        let other = SessionKey::new("codex:t")
            .unwrap()
            .id()
            .as_str()
            .to_string();
        let line = |at: u64, rest: &str, id: &str| format!("{at} {rest} session={id}\n");
        let here = line(100, "drain-write state", &id);
        for (log, older, expected) in [
            (here.clone(), String::new(), 1),
            (String::new(), here.clone(), 1),
            // An older version counted its tries.
            (
                line(101, "drain-write state events=1 tries=2", &id),
                String::new(),
                1,
            ),
            (line(99, "drain-write state", &id), String::new(), 0),
            (line(100, "drain-write state", &other), String::new(), 0),
            (line(100, "drain-capture state", &id), String::new(), 0),
            (line(100, "drain-write git", &id), String::new(), 0),
            (
                format!("{here}{}", line(90, "drain-write state", &id)),
                String::new(),
                1,
            ),
            (
                "x drain-write state session=\n100 drain-write state\n".to_string(),
                String::new(),
                0,
            ),
        ] {
            let mut host = FakeHost::new();
            host.write_file_atomic("/r/log", log.as_bytes()).unwrap();
            host.write_file_atomic("/r/log.1", older.as_bytes())
                .unwrap();
            let events = [Body::Session(event(100))];
            let named = [Body::Commit(commit(100, Some("s")))];
            let nameless = [Body::Commit(commit(100, None))];
            for (events, expected) in [
                (&events[..], expected),
                (&named, expected),
                (&nameless, 0),
                (&[], 0),
                (&[events[0].clone(), named[0].clone()], 2 * expected),
            ] {
                let number = count(&mut host, "/r", events);
                assert_eq!(number, Ok(expected), "{log}{older}");
            }
            let path = format!("/r/state/sessions/{id}");
            let of = |at| SessionState::fold(None, [&event(at)]).unwrap().encode();
            let newer = String::from_utf8(of(90).unwrap()).unwrap();
            let newer = newer.replace("\"v\":1", "\"v\":2").into_bytes();
            // A commit needs the file and nothing that is in it. What a newer version wrote is left as it is.
            for (bytes, of_event, of_commit) in [
                (of(90).unwrap(), expected, 0),
                (of(100).unwrap(), 0, 0),
                (newer, 0, 0),
                (b"{}".to_vec(), expected, expected),
            ] {
                host.write_file_atomic(&path, &bytes).unwrap();
                assert_eq!(count(&mut host, "/r", &events), Ok(of_event));
                assert_eq!(count(&mut host, "/r", &named), Ok(of_commit));
            }
        }
    }
}
