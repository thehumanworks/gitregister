//! Sessions with the sessions that they started (REQ-CAPTURE-010).

use register_cli::drain::{Packing, drain};
use register_core::ids::SessionKey;

use super::{
    CLAUDE, CLAUDE_ID, CLAUDE_SUB, CODEX, CODEX_ID, CODEX_SUB, CODEX_SUB_ID, another_prompt,
    claude, codex,
};
use crate::Fixture;
use crate::disturbed::Disturbed;

const AGENT: &str = "a1b2c3d4e5f60718";

/// The file of a sub-agent of the session `main` with this ID.
fn sub_agent(main: &str, agent: &str) -> String {
    CLAUDE_SUB.replace(CLAUDE_ID, main).replace(AGENT, agent)
}

/// The smallest file of a sub-agent.
fn small(agent: usize) -> String {
    format!(
        "{{\"isSidechain\":true,\"agentId\":\"{agent:04}\",\"type\":\"user\",\"uuid\":\"u\",\"sessionId\":\"{CLAUDE_ID}\",\"version\":\"2.1.356\",\"timestamp\":\"2026-11-03T08:10:00.000Z\",\"message\":{{\"role\":\"user\",\"content\":\"x\"}}}}\n"
    )
}

// REQ-CAPTURE-010, REQ-CAPTURE-001: sub-agents lie beside the file of the session, those of a workflow in a directory of
// its own, and those of a sub-agent beside the file of that.
#[test]
fn a_session_of_claude_code_is_captured_with_its_sub_agents() {
    let fixture = Fixture::with_store("sha1");
    let main = claude(CLAUDE_ID);
    let of = |agent: &str| claude(&format!("{CLAUDE_ID}.{agent}"));
    let transcript = fixture.place(&format!("p/{CLAUDE_ID}.jsonl"), CLAUDE);
    let beside = format!("p/{CLAUDE_ID}/subagents");
    fixture.place(
        &format!("{beside}/agent-one.jsonl"),
        sub_agent(CLAUDE_ID, "one"),
    );
    fixture.place(
        &format!("{beside}/workflows/w/agent-two.jsonl"),
        sub_agent(CLAUDE_ID, "two"),
    );
    let deep = sub_agent(&format!("{CLAUDE_ID}.one"), "three");
    fixture.place(
        &format!("{beside}/agent-one/subagents/agent-three.jsonl"),
        deep,
    );
    // None of these is a session that this one started.
    fixture.place(&format!("{beside}/agent-one.meta.json"), "{}");
    fixture.place(&format!("{beside}/notes.jsonl"), sub_agent(CLAUDE_ID, "no"));
    fixture.place(&format!("{beside}/agent-empty.jsonl"), "");
    let other = sub_agent("00000000-1c2d-4e3f-8a9b-0c1d2e3f4a5b", "other");
    fixture.place(&format!("{beside}/agent-other.jsonl"), other);

    fixture.stop(1, &main, &transcript);
    fixture.drain();
    assert_eq!(fixture.ledger().sessions().len(), 4);
    let parent = |session: &SessionKey| fixture.stated(session).1;
    assert_eq!(parent(&main), None);
    assert_eq!(parent(&of("one")), Some(main.clone()));
    assert_eq!(parent(&of("two")), Some(main.clone()));
    assert_eq!(parent(&of("one.three")), Some(of("one")));
    assert_eq!((fixture.log(), fixture.queued().len()), (String::new(), 0));

    // A second time every file is known by its size and time.
    let mut machine = Disturbed::new(&fixture.code);
    let refs = fixture.refs();
    fixture.stop(2, &main, &transcript);
    fixture.drain_with(&mut machine);
    let read = |(path, bytes): &&(String, usize)| path.ends_with(".jsonl") && *bytes > 0;
    assert_eq!(machine.read.iter().find(read), None);
    assert_eq!(fixture.refs(), refs);
}

// REQ-CAPTURE-010, REQ-CAPTURE-002: the rollout files of Codex name the thread that started theirs. They lie in the
// directories of the days since the session began.
#[test]
fn a_session_of_codex_is_captured_with_its_sub_agents() {
    let fixture = Fixture::with_store("sha1");
    let main = codex(CODEX_ID);
    let place = |day: &str, id: &str, text: &str| {
        let name = format!("codex/sessions/{day}/rollout-2026-11-03T09-00-00-{id}.jsonl");
        fixture.place(&name, text)
    };
    let transcript = place("2026/11/03", CODEX_ID, CODEX);
    place("2026/11/03", CODEX_SUB_ID, CODEX_SUB);
    let deep_id = CODEX_SUB_ID.replace("1b2c", "2b2c");
    let deep = CODEX_SUB
        .replace(CODEX_SUB_ID, &deep_id)
        .replace(CODEX_ID, CODEX_SUB_ID);
    place("2027/01/02", &deep_id, &deep);
    // Of another session, of a day before this one began, and what no reader can open.
    let other = "01a1a06c-1400-7c2b-9d3e-000000000000";
    place("2026/11/04", other, &CODEX.replace(CODEX_ID, other));
    let early = CODEX_SUB_ID.replace("1b2c", "3b2c");
    let early_text = CODEX_SUB.replace(CODEX_SUB_ID, &early);
    place("2026/11/02", &early, &early_text);
    fixture.place("codex/sessions/2026/11/04/rollout-x.jsonl.zst", "x");
    fixture.place("codex/sessions/2026/11/04/rollout-empty.jsonl", "");

    fixture.stop(1, &main, &transcript);
    // Its clock says a day after all of these.
    fixture.drain_with(&mut Disturbed::new(&fixture.code));
    assert_eq!(fixture.ledger().sessions().len(), 3);
    let parent = |session: &str| fixture.stated(&codex(session)).1;
    assert_eq!(parent(CODEX_SUB_ID), Some(main));
    assert_eq!(parent(&deep_id), Some(codex(CODEX_SUB_ID)));
    assert_eq!((fixture.log(), fixture.queued().len()), (String::new(), 0));
}

// REQ-CAPTURE-010: 1,000 sessions of one, and the rest is counted.
#[test]
fn more_than_1000_sub_agents_are_counted() {
    let fixture = Fixture::with_store("sha1");
    let main = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    for agent in 0..1001 {
        let name = format!("p/s/subagents/agent-{agent:04}.jsonl");
        fixture.place(&name, small(agent));
    }
    fixture.stop(1, &main, &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    assert_eq!(fixture.ledger().sessions().len(), 1001);
    let last = fixture.dir.at("p/s/subagents/agent-1000.jsonl");
    assert_eq!(machine.reads_of(&last), 0);
    let expected = format!(
        "drain-capture left-out left-out=1 session={}",
        main.id().as_str()
    );
    assert_eq!(fixture.logged(), [expected]);
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-NFR-004, REQ-CAPTURE-009: transcripts that are too large to be held together are taken one round after the other,
// and one that is too large by itself is taken alone.
#[test]
fn large_transcripts_are_taken_in_several_rounds() {
    const MIB: usize = 1024 * 1024;
    let fixture = Fixture::with_store("sha1");
    let line = another_prompt(&"a word, ".repeat(8000));
    let sizes = [17 * MIB, 17 * MIB, 34 * MIB];
    let sessions = ["1", "2", "3"].map(|end| claude(&format!("{}{end}", &CLAUDE_ID[..35])));
    for (number, (session, size)) in (1..).zip(sessions.iter().zip(sizes)) {
        let id = session.native();
        let text = CLAUDE.to_string() + &line.repeat(size / line.len() + 1);
        let transcript = fixture.place(&format!("p/{id}.jsonl"), text.replace(CLAUDE_ID, id));
        fixture.stop(number, session, &transcript);
    }
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    let done = drain(&mut &mut machine, &fixture.layout(), Packing::Never).unwrap();
    assert_eq!(done.rounds, 3);
    assert!((68 * MIB..70 * MIB).contains(&done.most_held), "{done:?}");
    assert_eq!(fixture.ledger().sessions().len(), 3);
    assert_eq!(fixture.queued(), [""; 0]);
}
