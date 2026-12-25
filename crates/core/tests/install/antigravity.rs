//! The edits of Antigravity's `hooks.json`, whose top level maps the name of a hook to its events.

use register_core::install::agent::{Agent, Event, Reason, add, is_ours, programs, remove};
use register_core::install::{Change, Program};
use register_core::json::{Json, Limits, parse, write as compact};

use crate::program;
use crate::support::{Rng, check};

const AGENT: Agent = Agent::Antigravity;

fn change(change: Result<Change, Reason>) -> String {
    match change {
        Ok(Change::Write(new)) => String::from_utf8(new).unwrap(),
        other => panic!("{other:?}"),
    }
}

/// The file with our hook, which a second time does not change.
fn added(file: &str) -> String {
    let new = change(add(Some(file.as_bytes()), AGENT, &program()));
    let again = add(Some(new.as_bytes()), AGENT, &program());
    assert_eq!(again, Ok(Change::Unchanged), "{new}");
    new
}

fn removed(file: &str) -> String {
    change(remove(file.as_bytes(), AGENT))
}

/// `template` with the command for each `COMMAND`.
fn fill(template: &str, program: &Program) -> String {
    let command = compact(&Json::String(AGENT.command(program)));
    template.replace("COMMAND", &command)
}

const NEW: &str = r#"{
  "gitregister": {
    "SessionStart": [
      {
        "type": "command",
        "command": COMMAND,
        "timeout": 5
      }
    ],
    "Stop": [
      {
        "type": "command",
        "command": COMMAND,
        "timeout": 5
      }
    ]
  }
}
"#;

/// Our hook in one line.
const LINE: &str = r#"{"SessionStart": [{"type": "command","command": COMMAND,"timeout": 5}],"Stop": [{"type": "command","command": COMMAND,"timeout": 5}]}"#;

// REQ-CAPTURE-004, REQ-INST-002, REQ-INST-004
#[test]
fn a_new_file_has_only_the_named_hook() {
    let new = change(add(None, AGENT, &program()));
    assert_eq!(new, fill(NEW, &program()));
    assert_eq!(added("{}\n"), new);
    assert_eq!(removed(&new), "{}\n");
    assert_eq!(remove(b"{}\n", AGENT), Ok(Change::Unchanged));
}

// REQ-INST-002, REQ-INST-004: what others have there keeps every byte, whatever stands before and after our hook.
#[test]
fn the_named_hooks_of_others_stay() {
    let theirs = r#""lint" : {"enabled":false, "Stop":[ {"command":"say done","timeout":7} ]}"#;
    let with = |ours: &str| fill(&ours.replace("LINE", LINE), &program());
    for (file, expected) in [
        (
            format!("{{{theirs}}}"),
            format!("{{{theirs},\"gitregister\": LINE}}"),
        ),
        (
            format!("{{\n\t{theirs}\n}}\n"),
            format!(
                "{{\n\t{theirs},\n\t\"gitregister\": {{\n\t\t\"SessionStart\": [\n\t\t\t{{\n\t\t\t\t\"type\": \"command\",\n\t\t\t\t\"command\": COMMAND,\n\t\t\t\t\"timeout\": 5\n\t\t\t}}\n\t\t],\n\t\t\"Stop\": [\n\t\t\t{{\n\t\t\t\t\"type\": \"command\",\n\t\t\t\t\"command\": COMMAND,\n\t\t\t\t\"timeout\": 5\n\t\t\t}}\n\t\t]\n\t}}\n}}\n"
            ),
        ),
    ] {
        assert_eq!(added(&file), with(&expected));
        assert_eq!(removed(&with(&expected)), file);
    }
    // Somebody put hooks before and after ours since.
    for (file, left) in [
        (
            "{\"a\": 1, \"gitregister\": LINE, \"b\": 2}",
            "{\"a\": 1, \"b\": 2}",
        ),
        ("{ \"gitregister\": LINE , \"b\": 2 }", "{ \"b\": 2 }"),
        ("{\"a\": 1, \"gitregister\": LINE}", "{\"a\": 1}"),
    ] {
        assert_eq!(removed(&with(file)), left);
    }
}

// REQ-INST-002: another program can write the file again, in its own order and spacing.
#[test]
fn our_hook_is_known_by_its_values() {
    let command = compact(&Json::String(AGENT.command(&program())));
    let handler = format!("{{\"timeout\":5,\"command\":{command},\"type\":\"command\"}}");
    let file = format!(
        "{{\"gitregister\":{{\"Stop\":[{handler}],\"SessionStart\":[{handler}]}},\"x\":{{}}}}"
    );
    let unchanged = add(Some(file.as_bytes()), AGENT, &program());
    assert_eq!(unchanged, Ok(Change::Unchanged));
    assert_eq!(removed(&file), "{\"x\":{}}");
}

// REQ-INST-002, REQ-INST-004
#[test]
fn a_hook_that_looks_elsewhere_gets_the_new_path() {
    let old = change(add(Some(b"{\"a\": {}}"), AGENT, &Program::on_path()));
    let new = change(add(Some(old.as_bytes()), AGENT, &program()));
    assert_eq!(new, added("{\"a\": {}}"));
    assert_eq!(removed(&old), "{\"a\": {}}");
}

// REQ-INST-002, REQ-INST-004: a member of this name that no version of `init` writes is somebody's.
#[test]
fn a_hook_of_this_name_that_is_not_ours_is_left_alone() {
    let ours = fill(LINE, &program());
    let of_codex = compact(&Json::String(Agent::Codex.command(&program())));
    let cases = [
        "{}".to_string(),
        "7".to_string(),
        "null".to_string(),
        "[]".to_string(),
        r#"{"Stop": [{"type": "command", "command": "say done", "timeout": 5}]}"#.to_string(),
        ours.replacen('{', "{\"enabled\": false,", 1),
        ours.replacen("SessionStart", "PreInvocation", 1),
        ours.replacen(": 5", ": 30", 1),
        ours.replacen(": 5", ": \"5\"", 1),
        ours.replacen(",\"timeout\": 5", "", 1),
        ours.replacen("\"timeout\": 5", "\"timeout\": 5,\"x\": 1", 1),
        ours.replacen("\"type\": \"command\"", "\"type\": \"other\"", 1),
        ours.replacen("[{", "[{}, {", 1),
        ours.replacen("SessionStart\": [", "SessionStart\": 1, \"X\": [", 1),
        fill(LINE, &program()).replace(
            &compact(&Json::String(AGENT.command(&program()))),
            &of_codex,
        ),
        // Without the end of the session's turn it is not what `init` writes.
        ours.split_once(",\"Stop\"").unwrap().0.to_string() + "}",
    ];
    for theirs in cases {
        let file = format!("{{\"gitregister\": {theirs}, \"a\": 1}}");
        parse(file.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        let foreign = Err(Reason::SomebodysHook);
        assert_eq!(
            add(Some(file.as_bytes()), AGENT, &program()),
            foreign,
            "{file}"
        );
        assert_eq!(remove(file.as_bytes(), AGENT), foreign, "{file}");
        let found = programs(file.as_bytes(), AGENT);
        assert_eq!(found, Err(Reason::SomebodysHook), "{file}");
    }
    assert!(Reason::SomebodysHook.to_string().contains("`gitregister`"));
}

// REQ-INST-002
#[test]
fn a_file_that_is_no_object_is_left_alone() {
    for file in ["[]", "7", "null"] {
        let refused = Err(Reason::NotAnObject);
        assert_eq!(add(Some(file.as_bytes()), AGENT, &program()), refused);
        assert_eq!(remove(file.as_bytes(), AGENT), refused);
    }
    let twice = b"{\"gitregister\": {}, \"gitregister\": {}}";
    assert_eq!(
        add(Some(twice), AGENT, &program()),
        Err(Reason::KeyTwice(20))
    );
    // The key of the other agents says nothing here.
    assert!(matches!(
        add(Some(b"{\"hooks\": []}"), AGENT, &program()),
        Ok(Change::Write(_))
    ));
}

// REQ-INST-003
#[test]
fn a_file_tells_the_program_of_its_two_events() {
    assert_eq!(AGENT.events(), [Event::SessionStart, Event::Stop]);
    for agent in [Agent::ClaudeCode, Agent::Codex] {
        assert_eq!(agent.events(), Event::ALL);
    }
    let new = added("{}");
    let ours = || Some(program());
    let found = programs(new.as_bytes(), AGENT);
    assert_eq!(found, Ok([ours(), ours(), None, None]));
    for file in ["{}", "{\"hooks\": {}}"] {
        let found = programs(file.as_bytes(), AGENT);
        assert_eq!(found, Ok([const { None }; 4]));
    }
}

// REQ-CAPTURE-004, REQ-CAPTURE-008
#[test]
fn the_command_ends_with_an_object() {
    assert_eq!(AGENT.name(), "antigravity");
    assert_eq!(Agent::ALL.map(Agent::timeout), [None, None, Some(5)]);
    let command = AGENT.command(&program());
    let like_the_others = Agent::Codex.command(&program());
    let like_the_others = like_the_others.replace("agent codex", "agent antigravity");
    let rest = command.strip_prefix(&like_the_others).unwrap();
    assert_eq!(rest, "; echo '{}' 2>/dev/null || :");
    assert!(is_ours(&command));
    assert!(!is_ours(&like_the_others));
}

/// Files with members of others, as somebody may have laid them out.
fn hooks_of_others(rng: &mut Rng, size: usize) -> String {
    let gap = *rng.pick(&["", " ", "\n", "\n  ", "\r\n\t", "\n\n    "]);
    let end = *rng.pick(&["", " ", "\n", "\r\n"]);
    let mut members = Vec::new();
    for name in ["a", "hooks", "{", "é", "gitregister2"]
        .iter()
        .take(rng.below(size.min(5) + 1))
    {
        let value = *rng.pick(&[
            "1",
            "{}",
            "[ ]",
            "{\"Stop\": [{\"command\": \"}\"}]}",
            "\"\\\"\"",
        ]);
        members.push(format!("{gap}\"{name}\":{value}"));
    }
    format!("{{{}{end}}}{end}", members.join(","))
}

// REQ-INST-002, REQ-INST-004
#[test]
fn adding_changes_no_other_byte_and_removing_gives_the_file_back() {
    check(3000, 8, hooks_of_others, |file| {
        let new = added(file);
        let value = |text: &str| parse(text.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        let (before, after) = (value(file), value(&new));
        let members = after.as_object().unwrap();
        let ours = value(&fill(LINE, &program()));
        let moved = change(add(Some(new.as_bytes()), AGENT, &Program::on_path()));
        members[..members.len() - 1] == *before.as_object().unwrap()
            && members.last() == Some(&("gitregister".to_string(), ours))
            && removed(&new) == *file
            && removed(&moved) == *file
            && remove(file.as_bytes(), AGENT) == Ok(Change::Unchanged)
    });
}
