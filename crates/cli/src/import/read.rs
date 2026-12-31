//! What a transcript says, by its adapter.

use std::collections::BTreeSet;
use std::sync::Arc;

use register_adapters::{
    AdapterError, Format, Known, Limits, detect, facts_known, pi_fork, pi_path, pi_resolve,
    session_known, tried_files,
};
use register_core::capture::{Exclude, Facts, Given, Unread};
use register_core::ids::SessionKey;
use register_host::Host;
use register_kernel::redact::Redacted;

use crate::real_paths::RealPaths;
use crate::words::repeated;

/// The format that was asked for, or else that of the file by its first lines.
pub fn format(bytes: &[u8], asked: Option<&str>) -> Result<Format, String> {
    match asked {
        Some(name) => Format::parse(name).map_err(|error| format!("{error}.")),
        // A file of no known format is measured by the one that anybody can write.
        None => Ok(detect(bytes, Limits::TRANSCRIPT).unwrap_or(Format::GenericJsonl)),
    }
}

/// The format and the session of any file, by its first lines and by what is known of it.
pub fn header_known(
    bytes: &[u8],
    asked: Option<&str>,
    known: Known<'_>,
) -> Result<(Format, SessionKey), String> {
    let format = format(bytes, asked)?;
    let session = session(bytes, format, known);
    let session = session.map_err(|error| format!("the file cannot be imported: {error}."))?;
    Ok((format, session))
}

/// The session of a file of this format, before redaction.
pub fn session(bytes: &[u8], format: Format, known: Known<'_>) -> Result<SessionKey, AdapterError> {
    session_known(format, bytes, Limits::TRANSCRIPT, known)
}

/// What is known of a transcript from outside, as the adapters take it.
pub fn known(given: Given<'_>) -> Known<'_> {
    Known {
        session: Some(given.session.native()),
        path: given.path,
        directory: given.directory,
    }
}

/// The facts of a redacted transcript, as a capture asks for them.
pub fn facts(format: &str, given: Given<'_>, transcript: &Redacted) -> Result<Facts, Unread> {
    let format = Format::parse(format).map_err(|_| Unread::NoTranscript)?;
    let is_session_given = !format.states_session();
    let facts = facts_known(
        format,
        transcript.as_bytes(),
        Limits::TRANSCRIPT,
        known(given),
    );
    let facts = facts.map_err(|error| match error {
        // A format can count more than its lines (FORMATS section 5.5).
        AdapterError::TooManyEntries { limit } => Unread::TooManyLines { limit },
        _ => Unread::NoTranscript,
    })?;
    let directories = facts.directories.items.iter();
    Ok(Facts {
        session: facts.session,
        is_session_given,
        parent: facts.parent,
        provider: facts.provider,
        times: facts.times.map(|times| (times.started, times.ended)),
        prompts: facts.prompts,
        responses: facts.responses,
        tools: facts.tools,
        tokens: facts.tokens,
        directories: directories.map(|one| one.to_string()).collect(),
        // Pi copies earlier messages into a fork without their original working directory.
        has_more_directories: facts.directories.left_out > 0
            || (format == Format::PiJsonl && pi_fork(transcript.as_bytes(), Limits::TRANSCRIPT)),
        // A Pi path still relative after resolution (such as ~/notes) has no known original home.
        has_more_files: facts.edits.left_out > 0
            || facts.unpaired > 0
            || facts.incomplete_tools
            || (format == Format::PiJsonl
                && facts
                    .edits
                    .items
                    .iter()
                    .any(|edit| !edit.path.starts_with('/'))),
        files: facts
            .edits
            .items
            .into_iter()
            .map(|edit| edit.path)
            .collect(),
        title: facts.title,
        prompt: facts.prompt,
    })
}

/// Whether the session changed a file that is excluded, or can have, by its name in the transcript or by where that leads
/// now. A name that is not absolute is tried from each of `directories` too: nothing says in which directory of the session
/// the agent meant it. The names are those of the source, because redaction can change a name, and all that leaves here is yes or no.
pub fn is_excluded_known(
    host: &mut impl Host,
    (bytes, format, known): (&[u8], Format, Known<'_>),
    directories: &[&str],
    exclude: &Exclude,
    worktrees: &[String],
    paths: &mut RealPaths,
) -> bool {
    if exclude.is_empty() {
        return false;
    }
    match tried_files(format, bytes, Limits::TRANSCRIPT, known) {
        Ok(files) => are_excluded(host, format, files, directories, exclude, worktrees, paths),
        Err(_) => false,
    }
}

/// The same for the names of files, each with the directory that it is told from when that is known.
pub fn are_excluded(
    host: &mut impl Host,
    format: Format,
    files: impl Iterator<Item = (String, Option<Arc<str>>)>,
    directories: &[&str],
    exclude: &Exclude,
    worktrees: &[String],
    paths: &mut RealPaths,
) -> bool {
    if exclude.is_empty() {
        return false;
    }
    let roots: Option<Vec<String>> = exclude
        .roots()
        .iter()
        .map(|root| paths.on_time(host, root))
        .collect();
    let Some(roots) = roots else {
        return true;
    };
    let exclude = exclude.with_real_roots(&roots);
    let mut places = BTreeSet::new();
    for (file, directory) in files {
        let file = if format == Format::PiJsonl {
            // If even the present home is unknown, a home-relative edit may be excluded.
            let Some(file) = pi_path(file, |name| {
                host.env(name).filter(|home| home.starts_with('/'))
            }) else {
                return true;
            };
            // Pi removes .. before the file system follows any symbolic link.
            pi_resolve(file, directory.as_deref())
        } else {
            file
        };
        // An absolute name is the same from everywhere.
        let others = match file.starts_with('/') {
            true => &[][..],
            false => directories,
        };
        let others = others.iter().copied().map(Some);
        for directory in [directory.as_deref()].into_iter().chain(others) {
            if exclude.matches(&file, directory, worktrees) {
                return true;
            }
            places.extend(Exclude::places(&file, directory, worktrees));
        }
    }
    let mut places = places.iter();
    places.any(|place| {
        paths
            .on_time(host, place)
            .is_none_or(|real| exclude.matches(&real, None, worktrees))
    })
}

/// Refuses a provider that is not the one of the file. `stated` has gone through redaction.
pub fn check_provider(asked: Option<&str>, stated: &str) -> Result<(), String> {
    match asked {
        Some(asked) if asked != stated => Err(format!(
            "--provider says '{}', and the file says '{stated}'. Leave the option out, or name the file of the session that you mean.",
            repeated(asked)
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use register_core::detect::Custom;
    use register_core::redaction::{Options, redact_transcript};
    use register_host::fake::FakeHost;

    use super::*;

    // REQ-PRIV-004: Pi expands ~ before trying a write, even a write that fails.
    #[test]
    fn a_pi_home_path_is_not_a_file_in_the_checkout() {
        let mut host = FakeHost::new();
        host.env.insert("HOME".into(), "/me".into());
        for file in ["/work/x", "/me/.ssh/config", "/else/sub/x"] {
            host.write_file_atomic(file, b"").unwrap();
        }
        host.links.insert("/work/link".into(), "/else/sub".into());
        host.links.insert("/work/alias".into(), "/me/.ssh".into());
        let exclude = Exclude::new(&["/me/.ssh".into()]).unwrap();
        let session = SessionKey::new("pi:s").unwrap();
        let given = Given {
            session: &session,
            path: None,
            directory: None,
        };
        let custom = Custom::new(&[], &[]).unwrap();
        let options = Options {
            custom: &custom,
            max_bytes: 4096,
            line: Limits::TRANSCRIPT.line,
        };
        let input = r#"{"type":"session","id":"s","version":3,"timestamp":"2026-01-01T00:00:00Z","cwd":"/work"}
{"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","id":"w","name":"write","arguments":{"path":"~/.ssh/config"}}]}}
{"type":"message","message":{"role":"toolResult","toolCallId":"w","isError":false}}"#;
        for (file, excluded, uncertain) in [
            (input.to_string(), true, true),
            (input.replace("false", "true"), true, false),
            (input.replace("~/.ssh", ".ssh"), false, false),
            (input.replace("~/.ssh", "link/../alias"), true, false),
        ] {
            let bytes = file.as_bytes();
            let found = is_excluded_known(
                &mut host,
                (bytes, Format::PiJsonl, Known::default()),
                &[],
                &exclude,
                &["/work".into()],
                &mut RealPaths::default(),
            );
            assert_eq!(found, excluded);
            let clean = redact_transcript(bytes, &options).unwrap();
            let facts = facts("pi-jsonl", given, &clean.transcript).unwrap();
            assert_eq!(facts.has_more_files, uncertain);
        }
    }

    // REQ-CAPTURE-004: what is given with a transcript reaches the reader of a format that does not state it.
    #[test]
    fn what_is_given_is_in_the_facts() {
        let line =
            r#"{"step_index":0,"source":"s","type":"t","created_at":"2026-12-01T10:00:00Z"}"#;
        let custom = Custom::new(&[], &[]).unwrap();
        let options = Options {
            custom: &custom,
            max_bytes: line.len(),
            line: Limits::TRANSCRIPT.line,
        };
        let redacted = redact_transcript(line.as_bytes(), &options).unwrap();
        let session = SessionKey::new("antigravity:c").unwrap();
        let read = |path, directory| {
            let given = Given {
                session: &session,
                path,
                directory,
            };
            facts("antigravity-jsonl", given, &redacted.transcript).unwrap()
        };
        let facts = read(Some("/antigravity-ide/copy"), Some("/work"));
        assert_eq!(facts.session, session);
        assert!(facts.is_session_given);
        assert_eq!(facts.provider.client(), Some("ide"));
        assert_eq!(facts.directories, ["/work"]);
        let facts = read(None, None);
        assert_eq!(facts.session, session);
        assert_eq!(facts.provider.client(), None);
        assert!(facts.directories.is_empty());
    }

    // REQ-STORE-005, REQ-CAPTURE-004: a call counts as a line, and that there are too many is the reason that `prepare` gets.
    // What is no transcript is another one.
    #[test]
    fn too_many_entries_are_too_many_lines() {
        let calls = vec![r#"{"name":""}"#; 500_001].join(",");
        let line = |index: usize| {
            format!(
                r#"{{"step_index":{index},"source":"s","type":"PLANNER_RESPONSE","created_at":"t","tool_calls":[{calls}]}}"#
            ) + "\n"
        };
        let custom = Custom::new(&[], &[]).unwrap();
        let session = SessionKey::new("antigravity:c").unwrap();
        let given = Given {
            session: &session,
            path: None,
            directory: None,
        };
        let limit = Limits::TRANSCRIPT.lines;
        let too_many = Unread::TooManyLines { limit };
        for (text, expected) in [
            (line(0) + &line(1), too_many),
            ("no transcript\n".to_string(), Unread::NoTranscript),
        ] {
            let options = Options {
                custom: &custom,
                max_bytes: usize::MAX,
                line: Limits::TRANSCRIPT.line,
            };
            let redacted = redact_transcript(text.as_bytes(), &options).unwrap();
            let read = facts("antigravity-jsonl", given, &redacted.transcript);
            assert_eq!(read.err(), Some(expected));
        }
    }

    // REQ-PRIV-004: FORMATS section 5.5, an edit is looked at whatever became of it, and however many calls came before.
    #[test]
    fn an_edit_is_excluded_whatever_became_of_it() {
        let edit = r#"{"name":"edit_file","args":{"Path":"private/x"}}"#;
        let run = r#"{"name":"run_command","args":{"CommandLine":"ls"}}"#;
        let line = |index: usize, kind: &str, members: &str| {
            format!(
                r#"{{"step_index":{index},"source":"s","type":"{kind}","created_at":"t"{members}}}"#
            ) + "\n"
        };
        let calls = |index, calls: &[&str]| {
            let calls = format!(r#","tool_calls":[{}]"#, calls.join(","));
            line(index, "PLANNER_RESPONSE", &calls)
        };
        let next = line(2, "PLANNER_RESPONSE", r#","content":"a""#);
        let many = Limits::TRANSCRIPT.calls;
        let exclude = Exclude::new(&["private".to_string()]).unwrap();
        for (is_excluded, bytes) in [
            (true, calls(1, &[edit]) + &next),
            (true, calls(1, &[run, edit]) + &line(2, "GENERIC", "")),
            (
                true,
                calls(1, &[edit]) + &line(2, "GENERIC", r#","error":"e""#),
            ),
            (true, calls(1, &vec![run; many]) + &calls(2, &[edit])),
            (
                true,
                calls(1, &[&edit.replace("private/x", r#"\"private/x"#)]),
            ),
            // Its number goes back. Nothing else of such a line is read, and one of another type never has a call.
            (
                true,
                line(5, "USER_INPUT", r#","content":"a""#) + &calls(3, &[edit]),
            ),
            (
                false,
                line(5, "USER_INPUT", "") + &calls(3, &[&edit.replace("edit_file", "read_file")]),
            ),
            (
                false,
                calls(1, &[edit]).replace("PLANNER_RESPONSE", "ERROR_MESSAGE"),
            ),
            (false, calls(1, &[&edit.replace("private", "src")]) + &next),
        ] {
            let known = Known {
                session: Some("c"),
                ..Known::default()
            };
            let file = (bytes.as_bytes(), Format::AntigravityJsonl, known);
            let (mut host, mut paths) = (FakeHost::new(), RealPaths::default());
            let found =
                is_excluded_known(&mut host, file, &[], &exclude, &["/w".into()], &mut paths);
            assert_eq!(found, is_excluded);
        }
        // The cut file has the name in escapes.
        let exclude = Exclude::new(&["privé".to_string()]).unwrap();
        let cut = calls(1, &[&edit.replace("private/x", r#"\"priv\\u00e9/x"#)]);
        let known = Known {
            session: Some("c"),
            ..Known::default()
        };
        let file = (cut.as_bytes(), Format::AntigravityJsonl, known);
        let (mut host, mut paths) = (FakeHost::new(), RealPaths::default());
        assert!(is_excluded_known(
            &mut host,
            file,
            &[],
            &exclude,
            &["/w".into()],
            &mut paths
        ));
    }

    // REQ-PRIV-004: a relative path starts where the session worked, which only the hook of Antigravity says.
    #[test]
    fn a_relative_path_is_excluded_where_it_leads() {
        let lines = [
            r#"{"step_index":0,"source":"s","type":"PLANNER_RESPONSE","created_at":"t","tool_calls":[{"name":"edit_file","args":{"Path":"x"}}]}"#,
            r#"{"step_index":1,"source":"s","type":"GENERIC","created_at":"t"}"#,
        ];
        let bytes = lines.join("\n");
        let exclude = Exclude::new(&["private".to_string()]).unwrap();
        let is_excluded = |directory| {
            let known = Known {
                session: Some("c"),
                path: None,
                directory,
            };
            let file = (bytes.as_bytes(), Format::AntigravityJsonl, known);
            let (mut host, mut paths) = (FakeHost::new(), RealPaths::default());
            is_excluded_known(
                &mut host,
                file,
                &[],
                &exclude,
                &["/w".to_string()],
                &mut paths,
            )
        };
        assert!(is_excluded(Some("/w/private")));
        assert!(!is_excluded(Some("/w")));
        assert!(!is_excluded(Some("/other/private")));
        assert!(!is_excluded(None));
    }

    // REQ-PRIV-004. A file that timed out can be a link to anything, including a private directory.
    #[test]
    fn an_unresolved_place_cannot_bypass_an_exclusion() {
        let mut host = FakeHost::new();
        host.write_file_atomic("/w/hung/f", b"").unwrap();
        let exclude = Exclude::new(&["private".to_string()]).unwrap();
        for (late, excluded) in [(Some("/w/hung".to_string()), true), (None, false)] {
            host.late_resolution = late;
            let files = [("/w/hung/f".to_string(), None)];
            let answer = are_excluded(
                &mut host,
                Format::GenericJsonl,
                files.into_iter(),
                &["/w"],
                &exclude,
                &["/w".to_string()],
                &mut RealPaths::default(),
            );
            assert_eq!(answer, excluded);
        }
    }
}
