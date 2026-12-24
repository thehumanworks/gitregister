//! How often a drain starts Git (REQ-NFR-004, ARCHITECTURE section 5.1).

use register_core::ids::SessionKey;
use register_kernel::names::LEDGER_REF;

use super::{CLAUDE, CLAUDE_ID, CLAUDE_SUB, claude};
use crate::Fixture;
use crate::disturbed::Disturbed;
use crate::git as git_in;

/// The commands of a drain in which each session has an event, and none of the transcripts changed.
fn commands(sessions: usize) -> Vec<String> {
    let fixture = Fixture::with_store("sha1");
    let placed: Vec<(SessionKey, String)> = (0..sessions)
        .map(|number| {
            let id = CLAUDE_ID.replace("0c1d2e3f4a5b", &format!("{number:012}"));
            let of = |text: &str| text.replace(CLAUDE_ID, &id);
            let sub = format!("p/{id}/subagents/agent-a1b2c3d4e5f60718.jsonl");
            fixture.place(&sub, of(CLAUDE_SUB));
            let transcript = fixture.place(&format!("p/{id}.jsonl"), of(CLAUDE));
            (claude(&id), transcript)
        })
        .collect();
    let mut git = Vec::new();
    for _ in 0..2 {
        for (number, (session, transcript)) in (1..).zip(&placed) {
            fixture.stop(number, session, transcript);
        }
        let mut machine = Disturbed::new(&fixture.code);
        fixture.drain_with(&mut machine);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        // The second time no transcript is read.
        let is_read = |(path, _): &&(String, usize)| path.ends_with(".jsonl");
        let read = machine.read.iter().filter(is_read).count();
        let expected = if git.is_empty() { 2 * sessions } else { 0 };
        assert_eq!(read, expected);
        git = std::mem::take(&mut machine.git);
        // The one ID in the commands is another in each ledger.
        let ledger = git_in(fixture.store(), &["rev-parse", LEDGER_REF]);
        for command in &mut git {
            *command = command.replace(ledger.trim_end(), "<ledger>");
        }
    }
    assert_eq!(fixture.ledger().sessions().len(), 2 * sessions);
    git
}

// REQ-NFR-004, REQ-CAPTURE-010: the number of the sessions, each with a sub-agent, does not matter.
#[test]
fn unchanged_transcripts_cost_a_fixed_number_of_commands() {
    let one = commands(1);
    assert!(one.len() < 20, "{one:#?}");
    for sessions in [10, 200] {
        assert_eq!(commands(sessions), one, "{sessions}");
    }
}
