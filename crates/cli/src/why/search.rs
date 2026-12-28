//! The search for the call that wrote a block, in the transcripts that are here.

use std::collections::BTreeMap;
use std::rc::Rc;

use register_adapters::{AdapterError, Entry, Kind, Moment, Status, Tool};
use register_core::ids::{CommitId, SessionKey};
use register_core::query::Current;
use register_core::record::derive_prompt;
use register_core::session_tree::SessionTreeProblem;
use register_core::written::{Call, Ends, Wanted};
use register_host::{Host, Layout, StoreError};
use register_render::shown::{Start, start_of};

use super::{Looked, tree};
use crate::code::Code;
use crate::content::{self, Content};
use crate::place::open;

/// The most bytes of the name of a tool that are shown.
const NAME_BYTES: usize = 64;

/// The place of an entry in its transcript.
#[derive(Clone)]
pub struct Place {
    /// Which entry it is, from 1, as the text form of `transcript` counts them.
    pub number: u64,
    pub line: u64,
    /// The entry's own ID, in a format that has them.
    pub id: Option<String>,
}

impl Place {
    fn of(number: u64, entry: &Entry) -> Place {
        Place {
            number,
            line: entry.line,
            id: entry.id.clone(),
        }
    }

    /// The ID that the document of `transcript` has for the entry.
    pub fn in_document(&self) -> String {
        match &self.id {
            Some(id) => id.clone(),
            None => self.line.to_string(),
        }
    }
}

/// The start of a prompt and its place.
pub struct Prompt {
    pub start: Start,
    pub place: Place,
}

/// A call that wrote the block. A transcript can have texts of any size, so of its name and its summary only the start is kept.
/// The IDs are whole, so nothing here is copied for each file or each call that shares it.
pub struct Written {
    pub name: Option<String>,
    pub summary: Option<String>,
    /// How many bytes of the two are not there.
    pub left_out: u64,
    pub at: Option<Moment>,
    pub place: Place,
    /// The prompt in force, which is the last one before the call.
    pub prompt: Option<Rc<Prompt>>,
}

impl Written {
    fn of(tool: Tool, at: Option<Moment>, place: Place, prompt: Option<Rc<Prompt>>) -> Written {
        let mut left_out = 0;
        // A new text: one that is only made shorter keeps the memory of the whole.
        let name = tool.name.as_deref().map(|name| {
            let (start, rest) = name.split_at(name.floor_char_boundary(NAME_BYTES));
            left_out = rest.len() as u64;
            start.to_string()
        });
        let summary = tool.summary.as_deref().and_then(derive_prompt);
        let summary = summary.map(|summary| start_of(&summary)).map(|start| {
            left_out = start.left_out.saturating_add(left_out);
            start.text
        });
        Written {
            name,
            summary,
            left_out,
            at,
            place,
            prompt,
        }
    }
}

/// A call that wrote the block if the path that it says is that of the file.
pub struct Candidate {
    /// The place of its session among those that were looked at.
    session: usize,
    file: String,
    written: Rc<Written>,
}

/// The calls of these sessions that can have written the block, the last one last: by the order of the sessions, and in one by
/// the order of its transcript. Of the calls of a session that say the same path only the last one is there. One transcript is
/// held at a time. A session whose transcript turns out to be unreadable gets the state that says so.
pub fn calls(
    machine: &mut impl Host,
    layout: &Layout,
    sessions: &mut [Looked],
    wanted: &Wanted<'_>,
) -> Result<Vec<Candidate>, StoreError> {
    let mut found = Vec::new();
    for (at, session) in sessions.iter_mut().enumerate() {
        let Some(current) = session.shown().current() else {
            continue;
        };
        let Content::Here(manifest) = &session.content else {
            continue;
        };
        let missing = match transcript(machine, layout, &session.facts.key, current)? {
            Ok(transcript) => match content::read(manifest, &transcript) {
                Ok(entries) => {
                    let calls = calls_of(entries, wanted).into_iter();
                    found.extend(calls.map(|(file, written)| Candidate {
                        session: at,
                        file,
                        written,
                    }));
                    continue;
                }
                Err(AdapterError::UnsupportedFormat | AdapterError::Newer) => Content::Newer,
                Err(_) => Content::Damaged,
            },
            Err(missing) => missing,
        };
        session.content = missing;
    }
    Ok(found)
}

/// The last of these calls whose path is that of the file, with the place of its session. Git is asked once which files the
/// blamed commit has, and once for the commit that the blame started from, which is `HEAD` when none was named.
pub fn last(
    code: &mut Code<'_, impl Host>,
    blamed: &CommitId,
    from: Option<&CommitId>,
    path: &str,
    calls: Vec<Candidate>,
) -> Result<Option<(usize, Rc<Written>)>, String> {
    let mut ends = Ends::default();
    // The last ones first: there can be more to ask than what fits into one question.
    for call in calls.iter().rev() {
        ends.ask(&call.file, path);
    }
    tree::answer(code, blamed, from, &mut ends)?;
    let mut calls = calls.into_iter().rev();
    let last = calls.find(|call| ends.name(&call.file, path));
    Ok(last.map(|call| (call.session, call.written)))
}

/// The bytes of a transcript, or what there is instead of them.
fn transcript(
    machine: &mut impl Host,
    layout: &Layout,
    key: &SessionKey,
    current: &Current,
) -> Result<Result<Vec<u8>, Content>, StoreError> {
    let mut store = open(machine, layout);
    let own = match store.read_session(key) {
        Ok(Some(manifests)) => store.read_transcript(&manifests, &current.shown),
        Ok(None) => Ok(None),
        Err(error) => Err(error),
    };
    // Nearly always this clone captured it itself, and then no other transcript is read. Else a remote can have served it.
    let is_enough = match &own {
        Ok(transcript) => transcript.is_some(),
        Err(error) => !error.is_about_content(),
    };
    let read = match is_enough {
        true => own,
        false => store
            .read_shown_content(key, &current.shown)
            .map(|content| Some(content?.transcript()?.to_vec())),
    };
    match read {
        Ok(transcript) => Ok(transcript.ok_or(Content::NotHere)),
        Err(StoreError::Session { error, .. }) if error.problem == SessionTreeProblem::Newer => {
            Ok(Err(Content::Newer))
        }
        Err(error) if error.is_about_content() => Ok(Err(Content::Damaged)),
        Err(error) => Err(error),
    }
}

/// The calls of a transcript that can have written the block, each with a path that it says: the last one for each path.
fn calls_of(
    entries: impl Iterator<Item = Entry>,
    wanted: &Wanted<'_>,
) -> Vec<(String, Rc<Written>)> {
    let mut found: BTreeMap<String, Rc<Written>> = BTreeMap::new();
    let mut prompt = None;
    for (number, entry) in (1..).zip(entries) {
        if entry.kind == Kind::Prompt {
            // One without anything to show says nothing, and the one before it is still in force.
            if let Some(typed) = entry.text.as_deref().and_then(derive_prompt) {
                prompt = Some(Rc::new(Prompt {
                    start: start_of(&typed),
                    place: Place::of(number, &entry),
                }));
            }
            continue;
        }
        let place = Place::of(number, &entry);
        let Some(tool) = entry.tool else {
            continue;
        };
        let call = Call {
            files: &entry.files,
            args: tool.args.as_ref(),
            at: entry.at.map(Moment::seconds),
            has_failed: matches!(tool.status, Status::Failure | Status::Cancelled),
        };
        let files = call.places(wanted);
        if files.is_empty() {
            continue;
        }
        let files: Vec<String> = files.into_iter().map(str::to_string).collect();
        let written = Rc::new(Written::of(tool, entry.at, place, prompt.clone()));
        found.extend(files.into_iter().map(|file| (file, Rc::clone(&written))));
    }
    let mut found = Vec::from_iter(found);
    found.sort_by_key(|(_, written)| written.place.number);
    found
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use register_core::json::Json;
    use register_core::written::Block;

    use super::*;

    const LINE: &str = "a line that is long enough";

    fn entry(kind: Kind, id: &str, files: Vec<String>) -> Entry {
        let text = (kind == Kind::Prompt).then(|| "Write it".to_string());
        let tool = (kind == Kind::Tool).then(|| Tool {
            name: None,
            args: Some(Json::Object(
                files
                    .iter()
                    .map(|file| (file.clone(), Json::String(LINE.to_string())))
                    .collect(),
            )),
            summary: None,
            result: None,
            status: Status::Success,
        });
        Entry {
            line: 1,
            id: Some(id.to_string()),
            kind,
            at: None,
            end: None,
            text,
            tool,
            files,
            shell: false,
            cwd: None,
            tokens: None,
        }
    }

    // REQ-NFR-008: an ID can have megabytes. What is kept of a transcript must not have it once for each file of a call, or that
    // of the prompt once for each call: 1 MB with 300 files took 325 MB.
    #[test]
    fn what_is_kept_has_each_id_once() {
        let file = |call: usize, number: usize| format!("/{call}/{number}/f");
        let calls = (0..20).map(|call| {
            let files = (0..300).map(|number| file(call, number)).collect();
            entry(Kind::Tool, &format!("call {call}"), files)
        });
        let prompt = entry(Kind::Prompt, "prompt", Vec::new());
        let entries = [prompt].into_iter().chain(calls);
        let block = Block::of([LINE.as_bytes()]);
        let wanted = Wanted {
            path: "f",
            block: &block,
            committed: 0,
        };
        let found = calls_of(entries, &wanted);
        assert_eq!(found.len(), 20 * 300);
        let (mut calls, mut prompts) = (BTreeSet::new(), BTreeSet::new());
        for (_, written) in &found {
            let written: &Written = written;
            calls.insert(std::ptr::from_ref(written));
            let prompt: &Prompt = written.prompt.as_ref().unwrap();
            assert_eq!(prompt.place.id.as_deref(), Some("prompt"));
            prompts.insert(std::ptr::from_ref(prompt));
        }
        assert_eq!((calls.len(), prompts.len()), (20, 1));
    }

    // REQ-NFR-008: only the start of a text is kept, and with it no memory of the rest. Twelve calls with names of 5 MB took
    // 50 MB more than one.
    #[test]
    fn what_is_kept_has_no_room_for_the_rest() {
        let long = |start: &str| format!("{start}{}", "x".repeat(100_000));
        let roomy = |text: &str| {
            let mut roomy = String::with_capacity(100_000);
            roomy.push_str(text);
            roomy
        };
        let mut prompt = entry(Kind::Prompt, "", Vec::new());
        prompt.id = Some(roomy("prompt"));
        prompt.text = Some(long("Write it"));
        let mut call = entry(Kind::Tool, "", vec![roomy("/w/f")]);
        call.id = Some(roomy("call"));
        let tool = call.tool.as_mut().unwrap();
        tool.name = Some(long("Write"));
        tool.summary = Some(long("The file"));
        let block = Block::of([LINE.as_bytes()]);
        let wanted = Wanted {
            path: "f",
            block: &block,
            committed: 0,
        };
        let found = calls_of([prompt, call].into_iter(), &wanted);
        let [(file, written)] = &found[..] else {
            panic!("{} calls", found.len());
        };
        let prompt = written.prompt.as_ref().unwrap();
        let kept = [
            ("path", Some(file)),
            ("name", written.name.as_ref()),
            ("summary", written.summary.as_ref()),
            ("ID", written.place.id.as_ref()),
            ("prompt", Some(&prompt.start.text)),
            ("ID of the prompt", prompt.place.id.as_ref()),
        ];
        for (what, text) in kept {
            let text = text.unwrap();
            assert!(!text.is_empty() && text.len() < 1_000, "{what}");
            assert_eq!(text.capacity(), text.len(), "{what}");
        }
    }
}
