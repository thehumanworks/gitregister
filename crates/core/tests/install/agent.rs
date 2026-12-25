//! The edits of an agent's file.

use register_core::install::agent::{Agent, Event, Reason, add, programs, remove};
use register_core::install::{Change, Program};
use register_core::json::{Json, JsonError, Limits, parse};

use crate::program;

/// The agents whose files have groups of handlers under `hooks`.
const WITH_GROUPS: [Agent; 2] = [Agent::ClaudeCode, Agent::Codex];

fn change(change: Result<Change, Reason>) -> String {
    match change {
        Ok(Change::Write(new)) => String::from_utf8(new).unwrap(),
        other => panic!("{other:?}"),
    }
}

fn added(file: &str) -> String {
    let new = change(add(Some(file.as_bytes()), Agent::ClaudeCode, &program()));
    parse(new.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
    assert_eq!(
        add(Some(new.as_bytes()), Agent::ClaudeCode, &program()),
        Ok(Change::Unchanged)
    );
    new
}

fn removed(file: &str) -> String {
    change(remove(file.as_bytes(), Agent::ClaudeCode))
}

/// The command as the text of a JSON string.
fn command(agent: Agent, program: &Program) -> String {
    let text = agent.command(program);
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `template` with the command for each `COMMAND`.
fn fill(template: &str) -> String {
    template.replace("COMMAND", &command(Agent::ClaudeCode, &program()))
}

const NEW: &str = r#"{
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "command": COMMAND
          }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": COMMAND
          }
        ]
      }
    ],
    "SubagentStop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": COMMAND
          }
        ]
      }
    ],
    "SessionEnd": [
      {
        "hooks": [
          {
            "type": "command",
            "command": COMMAND
          }
        ]
      }
    ]
  }
}
"#;

// REQ-INST-002
#[test]
fn a_new_file_has_only_the_hooks() {
    for agent in WITH_GROUPS {
        let new = change(add(None, agent, &program()));
        assert_eq!(new, NEW.replace("COMMAND", &command(agent, &program())));
        // `init` did not know the file, so what is left is not its to delete.
        let left = change(remove(new.as_bytes(), agent));
        assert_eq!(left, "{}\n");
    }
    assert_eq!(added("{}\n"), fill(NEW));
    assert_eq!(removed(&fill(NEW)), "{}\n");
}

// REQ-INST-003
#[test]
fn a_file_tells_the_program_of_each_event() {
    let ours = Some(program());
    for agent in WITH_GROUPS {
        let new = change(add(None, agent, &program()));
        let all = [(); 4].map(|()| ours.clone());
        assert_eq!(programs(new.as_bytes(), agent), Ok(all.clone()));
        let without_stop = new.replacen("\"Stop\"", "\"Other\"", 1);
        let [first, _, third, fourth] = all;
        let expected = [first, None, third, fourth];
        assert_eq!(programs(without_stop.as_bytes(), agent), Ok(expected));
        for empty in ["{}", "{\"hooks\":{}}", "{\"hooks\":{\"Stop\":7}}"] {
            let none = [(); 4].map(|()| None);
            assert_eq!(programs(empty.as_bytes(), agent), Ok(none), "{empty}");
        }
        assert_eq!(programs(b"[]", agent), Err(Reason::NotAnObject));
        let hooks = programs(b"{\"hooks\":[]}", agent);
        assert_eq!(hooks, Err(Reason::HooksNotAnObject));
    }
}

// REQ-INST-002
#[test]
fn the_text_follows_the_indentation_and_the_line_ends_of_the_file() {
    let new = fill(NEW);
    let hooks = new
        .strip_prefix("{\n")
        .unwrap()
        .strip_suffix("\n}\n")
        .unwrap();
    for (indent, line_end) in [("  ", "\n"), ("    ", "\n"), ("\t", "\n"), ("  ", "\r\n")] {
        let hooks: Vec<String> = hooks
            .lines()
            .map(|line| {
                let text = line.trim_start();
                let depth = (line.len() - text.len()) / 2;
                format!("{}{text}", indent.repeat(depth))
            })
            .collect();
        let hooks = hooks.join(line_end);
        let file = format!("{{{line_end}{line_end}{indent}\"model\" : \"x\"{line_end}}}{line_end}");
        let expected = format!(
            "{{{line_end}{line_end}{indent}\"model\" : \"x\",{line_end}{hooks}{line_end}}}{line_end}"
        );
        assert_eq!(added(&file), expected);
        assert_eq!(removed(&expected), file);
    }
}

// REQ-INST-002
#[test]
fn hooks_of_the_user_stay_and_ours_come_after_them() {
    let file = r#"{
    "hooks": {
        "Stop": [
            {"hooks": [{"type": "command", "command": "say done"}]}
        ],
        "PreToolUse": [],
        "SessionEnd": []
    },
    "model": "x"
}"#;
    let expected = r#"{
    "hooks": {
        "Stop": [
            {"hooks": [{"type": "command", "command": "say done"}]},
            {
                "hooks": [
                    {
                        "type": "command",
                        "command": COMMAND
                    }
                ]
            }
        ],
        "PreToolUse": [],
        "SessionEnd": [ {
                "hooks": [
                    {
                        "type": "command",
                        "command": COMMAND
                    }
                ]
            }],
        "SessionStart": [
            {
                "hooks": [
                    {
                        "type": "command",
                        "command": COMMAND
                    }
                ]
            }
        ],
        "SubagentStop": [
            {
                "hooks": [
                    {
                        "type": "command",
                        "command": COMMAND
                    }
                ]
            }
        ]
    },
    "model": "x"
}"#;
    assert_eq!(added(file), fill(expected));
    assert_eq!(removed(&fill(expected)), file);
}

// REQ-INST-002
#[test]
fn a_file_in_one_line_stays_in_one_line() {
    let group = r#"{"hooks": [{"type": "command","command": COMMAND}]}"#;
    let all = format!(
        r#""SessionStart": [{group}],"Stop": [{group}],"SubagentStop": [{group}],"SessionEnd": [{group}]"#
    );
    let cases = [
        (r#"{"a":1}"#, format!(r#"{{"a":1,"hooks": {{{all}}}}}"#)),
        (
            r#"{ "a": 1 }"#,
            format!(r#"{{ "a": 1, "hooks": {{{all}}} }}"#),
        ),
        (r#"{"hooks":{}}"#, format!(r#"{{"hooks":{{ {all}}}}}"#)),
        (
            r#"{"hooks":{"Stop":[ ]}}"#,
            format!(
                r#"{{"hooks":{{"Stop":[ {group} ],"SessionStart": [{group}],"SubagentStop": [{group}],"SessionEnd": [{group}]}}}}"#
            ),
        ),
    ];
    for (file, expected) in cases {
        assert_eq!(added(file), fill(&expected));
        assert_eq!(removed(&fill(&expected)), file);
    }
}

// REQ-INST-002
#[test]
fn a_container_that_was_empty_is_empty_again() {
    for file in [
        "{}",
        "  {}",
        "{ }",
        "{\n}\n",
        "{\r\n\r\n}",
        "{\n  \"hooks\": {}\n}",
        "{\n  \"hooks\": {\n  }\n}",
        "{\n\t\"hooks\":\n\t{\n\t\t\"Stop\": [\n\t\t]\n\t}\n}",
        "{\"hooks\":{\n\"Stop\":[]\n}}",
    ] {
        assert_eq!(removed(&added(file)), file, "{file:?}");
    }
}

// REQ-INST-002
#[test]
fn a_handler_that_looks_elsewhere_gets_the_new_path() {
    let agent = Agent::ClaudeCode;
    let old = change(add(Some(b"{\"a\": 1}"), agent, &Program::on_path()));
    let new = change(add(Some(old.as_bytes()), agent, &program()));
    assert_eq!(new, added("{\"a\": 1}"));
    assert_eq!(removed(&new), "{\"a\": 1}");
    // Beside one that is right already, too.
    let two = fill(r#"{"hooks": {"Stop": [{"hooks": [{"command": COMMAND}, {"command": OLD}]}]}}"#);
    let two = two.replace("OLD", &command(agent, &Program::on_path()));
    let stop = |file: &str| {
        let hooks = parse(file.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        let groups = hooks.get("hooks").unwrap().get("Stop").unwrap().clone();
        let handlers = groups.as_array().unwrap()[0].get("hooks").unwrap().clone();
        let commands = handlers.as_array().unwrap().iter();
        let commands =
            commands.map(|one| one.get("command").unwrap().as_str().unwrap().to_string());
        commands.collect::<Vec<_>>()
    };
    assert_eq!(
        stop(&added(&two)),
        [agent.command(&program()), agent.command(&program())]
    );
}

// REQ-INST-004
#[test]
fn only_our_handlers_go_from_a_file_that_was_edited_since() {
    let mine = r#"{"type": "command", "command": "say done"}"#;
    // The user put handlers of their own into, before and after our groups, wrote our handler into a group with a
    // matcher, and formatted the file again.
    let file = r#"{"hooks": {
      "SessionStart": [{"hooks": [COMMAND_HANDLER, COMMAND_HANDLER, MINE]}],
      "Stop": [{"hooks": [MINE, COMMAND_HANDLER, MINE, COMMAND_HANDLER]}, {"matcher": "*", "hooks": [ COMMAND_HANDLER ]}],
      "Notification": [{"hooks": [COMMAND_HANDLER]}],
      "SubagentStop": [ {"hooks": [COMMAND_HANDLER]}, {"hooks": [MINE]}, {"hooks": [COMMAND_HANDLER]} ],
      "SessionEnd": [{"hooks": [COMMAND_HANDLER, COMMAND_HANDLER]}, {"hooks": [COMMAND_HANDLER]}]
    }}"#;
    let left = r#"{"hooks": {
      "SessionStart": [{"hooks": [MINE]}],
      "Stop": [{"hooks": [MINE, MINE]}],
      "SubagentStop": [ {"hooks": [MINE]} ]
    }}"#;
    let ours = r#"{"timeout": 5, "command": COMMAND, "type": "command"}"#;
    let file = file.replace("COMMAND_HANDLER", ours).replace("MINE", mine);
    assert_eq!(removed(&fill(&file)), left.replace("MINE", mine));
    let again = left.replace("MINE", mine);
    let again = remove(again.as_bytes(), Agent::ClaudeCode);
    assert_eq!(again, Ok(Change::Unchanged));
}

// REQ-INST-004
#[test]
fn values_that_are_no_handlers_are_passed_over() {
    let file = fill(
        r#"{"hooks": {"Stop": [1, {"hooks": 2}, {"hooks": [3, {"command": 4}, {"command": "if [ -f "}, []]}, {"hooks": []}], "X": 5, "Y": {"hooks": [{"command": COMMAND}]}}}"#,
    );
    let unchanged = remove(file.as_bytes(), Agent::ClaudeCode);
    assert_eq!(unchanged, Ok(Change::Unchanged));
    assert_eq!(removed(&added(&file)), file);
    for file in ["{}", "{\"hooks\": {}}", "{\"a\": [{\"hooks\": 1}]}"] {
        let unchanged = remove(file.as_bytes(), Agent::ClaudeCode);
        assert_eq!(unchanged, Ok(Change::Unchanged));
    }
}

// REQ-INST-002
#[test]
fn a_file_of_another_shape_is_left_alone() {
    let not_json = |error| Reason::NotJson(error);
    let cases: [(&str, Reason); 13] = [
        ("", not_json(JsonError::UnexpectedEnd(0))),
        ("\u{feff}{}", not_json(JsonError::ByteOrderMark(0))),
        ("{} // note", not_json(JsonError::TrailingData(3))),
        ("{\"a\": 1,}", not_json(JsonError::ExpectedKey(8))),
        ("[]", Reason::NotAnObject),
        ("null", Reason::NotAnObject),
        ("{\"hooks\": []}", Reason::HooksNotAnObject),
        ("{\"hooks\": null}", Reason::HooksNotAnObject),
        ("{\"hooks\": {}, \"hooks\": {}}", Reason::KeyTwice(14)),
        ("{\"hooks\": {}, \"\\u0068ooks\": {}}", Reason::KeyTwice(14)),
        ("{\"a\": [{\"b\": 1, \"b\": 1}]}", Reason::KeyTwice(16)),
        (
            "{\"hooks\": {\"Stop\": {}}}",
            Reason::EventNotAnArray(Event::Stop),
        ),
        (
            "{\"hooks\": {\"SessionEnd\": 1}}",
            Reason::EventNotAnArray(Event::SessionEnd),
        ),
    ];
    for (file, reason) in cases {
        for agent in WITH_GROUPS {
            let refused = add(Some(file.as_bytes()), agent, &program());
            assert_eq!(refused, Err(reason.clone()), "{file}");
            let refused = remove(file.as_bytes(), agent);
            if let Reason::EventNotAnArray(_) = reason {
                assert_eq!(refused, Ok(Change::Unchanged));
            } else {
                assert_eq!(refused, Err(reason.clone()), "{file}");
            }
        }
    }
    let refused = add(Some(b"{\"a\": \"\xff\"}"), Agent::Codex, &program());
    assert_eq!(refused, Err(not_json(JsonError::InvalidUtf8(7))));
}

#[test]
fn a_reason_says_where_and_never_what() {
    let texts = [
        (
            Reason::NotJson(JsonError::ExpectedKey(8)),
            "(byte offset 8)",
        ),
        (Reason::NotAnObject, "object"),
        (Reason::KeyTwice(14), "(byte offset 14)"),
        (Reason::HooksNotAnObject, "`hooks`"),
        (
            Reason::EventNotAnArray(Event::SubagentStop),
            "`SubagentStop`",
        ),
    ];
    for (reason, part) in texts {
        assert!(reason.to_string().contains(part), "{reason}");
    }
}

#[test]
fn the_new_handlers_say_what_they_are() {
    let file = parse(added("{}").as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
    let hooks = file.get("hooks").unwrap();
    let names: Vec<&str> = hooks
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(
        names,
        ["SessionStart", "Stop", "SubagentStop", "SessionEnd"]
    );
    assert_eq!(names, Event::ALL.map(Event::name));
    let handler = Json::Object(vec![
        ("type".into(), Json::String("command".into())),
        (
            "command".into(),
            Json::String(Agent::ClaudeCode.command(&program())),
        ),
    ]);
    let group = Json::Object(vec![("hooks".into(), Json::Array(vec![handler]))]);
    for name in names {
        assert_eq!(hooks.get(name), Some(&Json::Array(vec![group.clone()])));
    }
}
