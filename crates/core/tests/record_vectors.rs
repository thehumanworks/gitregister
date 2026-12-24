//! The records of `docs/spec/vectors/records.json` through `register_core::record`.

use register_core::ids::SessionKey;
use register_core::json::{self, Json, Limits};
use register_core::record::{
    Body, Manifest, Parsed, Prompt, Record, RecordError, derive_prompt, parse,
};
use register_kernel::names;

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/records.json"
));

/// The entries of one list of the vector file; there is at least one.
fn vectors(list: &str) -> Vec<Json> {
    let file = json::parse(VECTORS.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
    let entries = file.get(list).unwrap().as_array().unwrap().to_vec();
    assert!(!entries.is_empty(), "no vectors under {list}");
    entries
}

fn field<'a>(entry: &'a Json, key: &str) -> &'a str {
    entry.get(key).unwrap().as_str().unwrap()
}

/// The start and the length that a vector states for a prompt, if it has one.
fn stated_prompt(entry: &Json) -> Option<(&str, u64)> {
    let prompt = entry.get("prompt")?;
    let bytes = prompt.get("bytes").unwrap().as_u64().unwrap();
    Some((field(prompt, "start"), bytes))
}

fn said(prompt: &Prompt) -> (&str, u64) {
    (prompt.start(), prompt.bytes())
}

fn known(text: &str) -> Record {
    match parse(text.as_bytes()) {
        Ok(Parsed::Known(record)) => record,
        other => panic!("{text}: {other:?}"),
    }
}

// REQ-STORE-006, REQ-LEDGER-001
#[test]
fn every_valid_record_has_the_stated_bytes_id_and_path() {
    for entry in vectors("valid") {
        let text = field(&entry, "canonical_text");
        let record = known(text);
        assert_eq!(record.encode(), text.as_bytes());
        assert_eq!(record.id().as_str(), field(&entry, "record_id"), "{text}");
        assert_eq!(record.path(), field(&entry, "path"), "{text}");
        let class = match record.body() {
            Body::Link(_) => "link",
            Body::Void(_) => "void",
            Body::Session(_) => "session",
            Body::Tombstone(_) => "tombstone",
        };
        assert_eq!(class, field(&entry, "type"));
        assert_eq!(Record::new(record.body().clone()), Ok(record));
    }
}

// REQ-STORE-006, REQ-CAPTURE-010
#[test]
fn every_manifest_has_the_stated_snapshot_id_and_its_session_record() {
    let session_records: Vec<Record> = vectors("valid")
        .iter()
        .filter(|entry| field(entry, "type") == "session")
        .map(|entry| known(field(entry, "canonical_text")))
        .collect();
    let mut entries = Vec::new();
    let (mut parents, mut prompts) = (0, 0);
    for vector in vectors("snapshots") {
        let text = field(&vector, "canonical_text");
        let manifest = Manifest::parse(text.as_bytes()).unwrap();
        assert_eq!(manifest.encode(), text.as_bytes());
        assert_eq!(
            manifest.snapshot_id().as_str(),
            field(&vector, "snapshot_id")
        );
        let stated = vector.get("manifest").unwrap();
        assert_eq!(manifest.title(), Some(field(stated, "title")));
        let parent = stated.get("parent").map(|parent| parent.as_str().unwrap());
        assert_eq!(manifest.body().parent().map(SessionKey::native), parent);
        parents += usize::from(parent.is_some());
        let title = manifest.title().map(str::to_string);
        assert_eq!(manifest.prompt().map(said), stated_prompt(stated));
        prompts += usize::from(manifest.prompt().is_some());
        let prompt = manifest.prompt().cloned();
        assert_eq!(
            Manifest::with_prompt(manifest.body().clone(), title, prompt),
            Ok(manifest.clone())
        );
        entries.push(Record::new(Body::Session(manifest.entry().clone())).unwrap());
    }
    assert_eq!((session_records.len(), parents, prompts), (3, 2, 2));
    // The snapshots with a prompt stand behind those whose records are among the valid ones.
    assert_eq!(entries[..3], session_records);
    assert_eq!(entries.len(), 5);
}

// REQ-QUERY-001: what each first prompt gives a manifest, and that a manifest takes it.
#[test]
fn every_first_prompt_gives_the_stated_object() {
    let vectors = vectors("prompts");
    assert_eq!(vectors.len(), 19);
    for vector in &vectors {
        let name = field(vector, "name");
        let prompt = derive_prompt(field(vector, "text"));
        assert_eq!(prompt.as_ref().map(said), stated_prompt(vector), "{name}");
        if let Some(prompt) = prompt {
            let again = Prompt::new(prompt.start().to_string(), prompt.bytes());
            assert_eq!(again.as_ref(), Ok(&prompt), "{name}");
        }
    }
    assert!(vectors.iter().any(|vector| stated_prompt(vector).is_none()));
}

/// Why each invalid record is refused, so that none is refused by accident.
fn reason(name: &str) -> Option<RecordError> {
    use RecordError::{BadValue, BadVersion, MissingKey, Rule, UnknownKey, WrongType};
    let evidence_order = Rule("the items of a list must be sorted, without repeats");
    let evidence_set = Rule("this evidence does not go with this kind of link");
    let origin_unwanted = Rule("this link takes no origin");
    let origin_missing = Rule("this link needs an origin");
    Some(match name {
        "type with an uppercase letter" | "type longer than 16 characters" => BadValue("t"),
        "version as a string" => WrongType("v"),
        "link of version 2 without its commit" => MissingKey("commit"),
        "tombstone of version 3 with a bad session key" => BadValue("session"),
        "missing version" => MissingKey("v"),
        "version zero" => BadVersion,
        "link: unknown key"
        | "void: extra key"
        | "session: title in a ledger record"
        | "session: prompt in a ledger record"
        | "session: unknown stats key"
        | "tombstone: reason text" => UnknownKey,
        "link: missing session" => MissingKey("session"),
        "link: bad commit ID" | "link: uppercase commit ID" => BadValue("commit"),
        "link: bad session key" => BadValue("session"),
        "link: unknown kind" => BadValue("kind"),
        "link: evidence not sorted" | "link: evidence repeated" => evidence_order,
        "link: after not sorted" | "session: replaces not sorted" => evidence_order,
        "link: unknown evidence"
        | "link: files:0"
        | "link: files with leading zero"
        | "link: files:100000"
        | "link: file count with a plus sign"
        | "link: file count zero"
        | "link: file count with a space"
        | "link: forge number with a plus sign"
        | "link: forge number above 2^53 - 1"
        | "link: forge number zero"
        | "link: forge number with leading zeros"
        | "link: unknown forge" => BadValue("evidence"),
        "link: two file counts"
        | "link: agent with two file counts"
        | "link: agent from a scan with env evidence"
        | "link: agent from a scan without tool-commit"
        | "link: agent with a trailer tag"
        | "link: rewritten with a second tag"
        | "link: rewritten with two rewrite tags"
        | "link: derived with two tags"
        | "link: agent without env or tool-commit"
        | "link: assisted with env evidence"
        | "link: assisted without files"
        | "link: rewritten without rewrite evidence"
        | "link: manual with evidence" => evidence_set,
        "link: env of another provider" => {
            Rule("the env evidence must name the provider of the session")
        }
        "link: derived from a trailer with an origin"
        | "link: manual with an origin"
        | "link: origin on an agent link" => origin_unwanted,
        "link: derived through a forge without origin"
        | "link: rewritten without origin"
        | "link: derived without origin and without trailer" => origin_missing,
        "link: origin of another length than the commit" => {
            Rule("the origin must be as long as the commit ID")
        }
        "link: rewritten with origin equal to commit" => {
            Rule("the origin must differ from the commit")
        }
        "link: after on a link that is not manual" => Rule("only a manual link can have after"),
        "link: empty after" => Rule("after must not be empty; leave it out"),
        "link: after with a short ID" => BadValue("after"),
        "link: after with 17 IDs" => Rule("after holds at most 16 IDs"),
        "link: time above the limit" => BadValue("at"),
        "session: missing snapshot" => MissingKey("snapshot"),
        "session: bad snapshot ID" => BadValue("snapshot"),
        "session: provider kind differs from the session key" => {
            Rule("the provider kind must be that of the session key")
        }
        "session: unknown scope" => BadValue("scope"),
        "session: started after ended" => Rule("started must not be after ended"),
        "session: replaces itself" => Rule("a snapshot must not replace itself"),
        "session: model with a control character" | "session: model with a slash" => {
            BadValue("model")
        }
        "session: agent with a space" => BadValue("agent"),
        "session: client starting with a dot" => BadValue("client"),
        "session: version of 65 characters" => BadValue("version"),
        "session: replaces with 17 IDs" => Rule("replaces holds at most 16 IDs"),
        "session: parent is the session itself" => Rule("a session must not be its own parent"),
        "session: parent is a session key, not a native ID"
        | "session: empty parent"
        | "session: parent of 129 characters"
        | "session: parent with a space" => BadValue("parent"),
        "session: parent that is not a string" => WrongType("parent"),
        "session: transcript sha256 too short" => BadValue("sha256"),
        _ => return None,
    })
}

// REQ-LEDGER-001, REQ-LINK-004, REQ-LINK-006, REQ-LINK-009, REQ-NFR-008, REQ-CAPTURE-010
#[test]
fn every_invalid_record_is_refused_for_its_own_reason() {
    for entry in vectors("invalid") {
        let name = field(&entry, "name");
        let error = parse(field(&entry, "canonical_text").as_bytes())
            .expect_err(&format!("accepted: {name}"));
        let expected = reason(name).unwrap_or_else(|| panic!("no reason is listed for: {name}"));
        assert_eq!(error, expected, "{name}");
    }
}

// REQ-NFR-008
#[test]
fn every_invalid_manifest_is_refused_for_its_own_reason() {
    for entry in vectors("invalid_snapshots") {
        let name = field(&entry, "name");
        let error = Manifest::parse(field(&entry, "canonical_text").as_bytes())
            .expect_err(&format!("accepted: {name}"));
        let expected = match name {
            "a snapshot key in a manifest" => RecordError::UnknownKey,
            "type session in a manifest" => RecordError::UnknownType,
            "a manifest whose parent is its own session" => {
                RecordError::Rule("a session must not be its own parent")
            }
            "prompt that is a string" => RecordError::WrongType("prompt"),
            "prompt without bytes" => RecordError::MissingKey("bytes"),
            "prompt without start" => RecordError::MissingKey("start"),
            "prompt with another key" => RecordError::UnknownKey,
            "prompt whose bytes are a string" => RecordError::WrongType("bytes"),
            "prompt whose bytes are fewer than its start"
            | "prompt whose bytes are more than its start and not above 1,024" => {
                RecordError::BadValue("bytes")
            }
            _ if name.starts_with("prompt") => RecordError::BadValue("start"),
            _ => RecordError::BadValue("title"),
        };
        assert_eq!(error, expected, "{name}");
    }
}

// REQ-NFR-007
#[test]
fn every_newer_record_is_kept_as_unknown_with_the_key_of_a_known_type() {
    for entry in vectors("newer") {
        let name = field(&entry, "name");
        let text = field(&entry, "canonical_text");
        let value = json::parse(text.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        let Ok(Parsed::Unknown { t, v, key }) = parse(text.as_bytes()) else {
            panic!("not unknown: {name}");
        };
        assert_eq!(t, field(&value, "t"), "{name}");
        assert_eq!(Some(v), value.get("v").unwrap().as_u64(), "{name}");
        let is_known = ["link", "void", "session", "tombstone"].contains(&t.as_str());
        assert_eq!(key.is_some(), is_known, "{name}");
    }
}

fn is_identifier(text: &str) -> bool {
    text.len() <= 64
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._:@+-".contains(c))
}

/// Checks that the string at `path` is one of the closed forms that a ledger record may hold.
fn assert_no_free_text(path: &str, text: &str) {
    let is_allowed = match path {
        "t" => ["link", "void", "session", "tombstone"].contains(&text),
        "commit" | "origin" => names::is_commit_id(text),
        "parent" => names::is_native_id(text),
        "session" => names::split_session_key(text).is_some(),
        "kind" => ["agent", "assisted", "rewritten", "derived", "manual"].contains(&text),
        "snapshot" | "after[]" | "replaces[]" | "transcript.sha256" => names::is_hash_id(text),
        "evidence[]" => {
            let words = "tool-commit scan trailer patch-id range rewrite:amend rewrite:rebase";
            let number = |prefix| {
                text.strip_prefix(prefix)
                    .is_some_and(|n: &str| n.parse::<u64>().is_ok())
            };
            words.split(' ').any(|word| word == text)
                || text.strip_prefix("env:").is_some_and(names::is_provider)
                || ["files:", "forge:github:", "forge:gitlab:"]
                    .into_iter()
                    .any(number)
        }
        "provider.kind" => names::is_provider(text),
        "provider.agent" | "provider.client" | "provider.model" | "provider.version" => {
            is_identifier(text)
        }
        "transcript.format" => {
            ["claude-code-jsonl", "codex-jsonl", "generic-jsonl"].contains(&text)
        }
        "scope" => ["repo", "mixed"].contains(&text),
        _ => false,
    };
    assert!(is_allowed, "{path}: {text:?}");
}

fn walk(path: &str, value: &Json) {
    match value {
        Json::String(text) => assert_no_free_text(path, text),
        Json::Array(items) => items
            .iter()
            .for_each(|item| walk(&format!("{path}[]"), item)),
        Json::Object(members) => {
            for (key, member) in members {
                let dot = if path.is_empty() { "" } else { "." };
                walk(&format!("{path}{dot}{key}"), member);
            }
        }
        _ => {}
    }
}

// REQ-PRIV-005
#[test]
fn ledger_records_hold_no_free_text() {
    for entry in vectors("valid") {
        let record = known(field(&entry, "canonical_text"));
        walk(
            "",
            &json::parse(record.encode(), Limits::TRANSCRIPT_LINE).unwrap(),
        );
    }
    // The manifest has a title, and may have a prompt, and its ledger record must have neither.
    for vector in vectors("snapshots") {
        let manifest = Manifest::parse(field(&vector, "canonical_text").as_bytes()).unwrap();
        assert!(manifest.title().is_some());
        let record = Record::new(Body::Session(manifest.entry().clone())).unwrap();
        let text = str::from_utf8(record.encode()).unwrap();
        assert!(!text.contains("title") && !text.contains("prompt\""));
        let with_title = text.replace("\"transcript\":", "\"title\":\"x\",\"transcript\":");
        assert_eq!(parse(with_title.as_bytes()), Err(RecordError::UnknownKey));
        let prompt = "\"prompt\":{\"bytes\":1,\"start\":\"x\"},\"provider\":";
        let with_prompt = text.replace("\"provider\":", prompt);
        assert_eq!(parse(with_prompt.as_bytes()), Err(RecordError::UnknownKey));
    }
}
