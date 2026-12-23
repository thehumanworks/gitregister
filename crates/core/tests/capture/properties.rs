//! Laws of the decision over generated histories of one file: it grows, is rewritten, is cut, and the redaction rules
//! change (packet M2-4-import, properties a to d).

use std::collections::BTreeMap;

use register_core::capture::Decision;
use register_core::ids::SnapshotId;
use register_core::record::Body;
use register_core::redaction::{Options, redact_transcript};

use crate::support::{Rng, check};
use crate::world::{LIMITS, TOKEN, World, header, prompt, rules, source};

/// The state of the file and of the rules at one capture.
#[derive(Debug, Clone)]
struct Step {
    text: String,
    literals: &'static [&'static str],
    /// The state file was lost before.
    forgets: bool,
    /// The content of the store was lost before.
    loses_content: bool,
    modified: u64,
}

const WORDS: [&str; 5] = ["alpha", "beta", TOKEN, "gamma delta", ""];
const LITERALS: [&[&str]; 3] = [&[], &["alph"], &["beta", "delta"]];

fn line(rng: &mut Rng) -> String {
    match rng.below(8) {
        0 => "not json alpha\n".to_string(),
        1 => "{ \"prompt\" : \"beta\" }\n".to_string(),
        _ => prompt(rng.pick(&WORDS), (rng.below(2) == 0).then_some(100)),
    }
}

fn history(rng: &mut Rng, size: usize) -> Vec<Step> {
    let mut text = header("");
    let mut literals = LITERALS[0];
    let mut steps = Vec::new();
    for number in 0..size {
        match rng.below(10) {
            0..5 => text += &line(rng),
            // Rewritten from some line on.
            5 => {
                let keep = 1 + rng.below(text.lines().count());
                text = text.split_inclusive('\n').take(keep).collect();
                text += &line(rng);
            }
            // Cut, also in the middle of a line.
            6 => {
                let least = header("").len();
                text.truncate(least + rng.below(text.len() - least + 1));
            }
            7 => literals = rng.pick(&LITERALS),
            _ => {}
        }
        steps.push(Step {
            text: text.clone(),
            literals,
            forgets: rng.below(6) == 0,
            loses_content: rng.below(12) == 0,
            modified: 1000 + number as u64,
        });
    }
    steps
}

fn redacted(text: &str, literals: &[&str]) -> Vec<u8> {
    let rules = rules(literals);
    let options = Options {
        custom: rules.custom(),
        max_bytes: LIMITS.bytes,
        line: LIMITS.line,
    };
    let outcome = redact_transcript(text.as_bytes(), &options).unwrap();
    outcome.transcript.as_bytes().to_vec()
}

fn holds(history: &[Step], keeps_state: bool) -> bool {
    let mut world = World::default();
    // What each snapshot was made of.
    let mut sources: BTreeMap<SnapshotId, &Step> = BTreeMap::new();
    let mut seen: Vec<&Step> = Vec::new();
    for step in history {
        if step.forgets || !keeps_state {
            world.captured = None;
        }
        if step.loses_content {
            world.tree.clear();
        }
        let before = world.clone();
        let rules = rules(step.literals);
        let file = source(step.text.as_bytes(), step.modified);
        let decision = world.capture(file, &rules);
        if let Decision::Write(writing) = &decision {
            let manifest = &writing.manifest;
            sources.insert(manifest.snapshot_id().clone(), step);
            // (c) The entry is the projection of the manifest.
            if let Some(record) = &writing.record {
                assert_eq!(record.body(), &Body::Session(manifest.entry().clone()));
            }
            // (d) What it replaces was current.
            let current = before.current();
            let replaces = manifest.body().replaces();
            assert!(writing.record.is_none() || replaces.iter().all(|id| current.contains(id)));
        }
        // The store holds current snapshots and nothing else, and what was here stays.
        let current = world.current();
        assert!(world.tree.keys().all(|id| current.contains(id)));
        let of_before = before.tree.keys();
        assert!(
            of_before
                .filter(|id| current.contains(id))
                .all(|id| world.tree.contains_key(id))
        );

        // (a) Every earlier source lives on in a current snapshot.
        seen.push(step);
        let holds = |old: &Step, id: &SnapshotId| {
            let new = sources[id];
            new.text.starts_with(&old.text)
                || redacted(&new.text, new.literals).starts_with(&redacted(&old.text, new.literals))
        };
        for old in &seen {
            assert!(current.iter().any(|id| holds(old, id)), "{old:?} is lost");
        }

        // (b) The second time there is nothing to do, whatever the clock says.
        let after = (world.ledger.clone(), world.tree.clone());
        let again = world.capture(source(step.text.as_bytes(), step.modified), &rules);
        assert!(matches!(
            again,
            Decision::Unchanged { captured: None, .. } | Decision::Known { .. }
        ));
        assert!((world.ledger.clone(), world.tree.clone()) == after);
    }
    true
}

// REQ-CAPTURE-005, REQ-STORE-007
#[test]
fn no_capture_loses_or_repeats_anything() {
    check(3000, 14, history, |history| holds(history, true));
}

// REQ-CAPTURE-005, REQ-STORE-007: the state file is a cache.
#[test]
fn no_capture_loses_or_repeats_anything_without_the_state() {
    check(3000, 14, history, |history| holds(history, false));
}
