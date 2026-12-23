//! Adding to a generated file and removing again.

use register_core::install::agent::{Agent, Event, Reason, add, is_ours, remove};
use register_core::install::{Change, Program};
use register_core::json::{Json, Limits, parse};

use crate::program;
use crate::support::{Rng, check};

/// Blanks as somebody might leave them: mostly in one style, sometimes any.
struct Blanks {
    line_end: &'static str,
    step: &'static str,
    is_wild: bool,
}

impl Blanks {
    fn any(rng: &mut Rng) -> Blanks {
        Blanks {
            line_end: rng.pick(&["\n", "\r\n", "", " "]),
            step: rng.pick(&["  ", "    ", "\t", ""]),
            is_wild: rng.below(4) == 0,
        }
    }

    fn put(&self, rng: &mut Rng, depth: usize, out: &mut String) {
        if self.is_wild {
            for _ in 0..rng.below(4) {
                out.push_str(rng.pick(&[" ", "\t", "\n", "\r", "\r\n", "  "]));
            }
        } else {
            out.push_str(self.line_end);
            if self.line_end.ends_with('\n') {
                out.push_str(&self.step.repeat(depth));
            }
        }
    }

    /// `elements` between brackets. An empty container has blanks half of the time.
    fn container(
        &self,
        rng: &mut Rng,
        depth: usize,
        brackets: &str,
        elements: &[String],
    ) -> String {
        let mut out = brackets[..1].to_string();
        for (number, element) in elements.iter().enumerate() {
            if number > 0 {
                out.push(',');
            }
            self.put(rng, depth + 1, &mut out);
            out.push_str(element);
        }
        if !elements.is_empty() || rng.below(2) == 0 {
            self.put(rng, depth, &mut out);
        }
        out + &brackets[1..]
    }
}

/// An array of groups, some of which are none.
fn groups(rng: &mut Rng, size: usize, blanks: &Blanks) -> String {
    let groups: Vec<String> = (0..rng.below(size.min(3) + 1))
        .map(|_| {
            let handlers: Vec<String> = (0..rng.below(3))
                .map(|_| {
                    rng.pick(&["{\"command\": \"say } ]\"}", "{\"type\":1}", "7"])
                        .to_string()
                })
                .collect();
            let handlers = blanks.container(rng, 4, "[]", &handlers);
            let hooks = format!("\"hooks\": {handlers}");
            match rng.below(4) {
                0 => "null".to_string(),
                1 => blanks.container(rng, 3, "{}", &["\"matcher\": \"\"".to_string(), hooks]),
                _ => blanks.container(rng, 3, "{}", &[hooks]),
            }
        })
        .collect();
    blanks.container(rng, 2, "[]", &groups)
}

fn settings(rng: &mut Rng, size: usize) -> String {
    let blanks = &Blanks::any(rng);
    let mut members = Vec::new();
    for name in ["a", "é\\n", "{", "Stop"]
        .iter()
        .take(rng.below(size.min(5)))
    {
        let value = *rng.pick(&[
            "1",
            "\"\\\"}\"",
            "[]",
            "{}",
            "[{\"hooks\": []}]",
            "{\"Stop\" :[ ] }",
        ]);
        members.push(format!("\"{name}\": {value}"));
    }
    if rng.below(4) > 0 {
        let mut events = Vec::new();
        for name in [
            "PreToolUse",
            "SessionEnd",
            "Stop",
            "SubagentStop",
            "SessionStart",
        ] {
            if rng.below(size + 1) > 1 {
                let groups = groups(rng, size, blanks);
                events.push(format!("\"{name}\": {groups}"));
            }
        }
        let events = blanks.container(rng, 1, "{}", &events);
        let place = rng.below(members.len() + 1);
        members.insert(place, format!("\"hooks\": {events}"));
    }
    let mut out = String::new();
    if blanks.is_wild {
        blanks.put(rng, 0, &mut out);
    }
    out += &blanks.container(rng, 0, "{}", &members);
    blanks.put(rng, 0, &mut out);
    out
}

fn write(change: Result<Change, Reason>) -> Vec<u8> {
    match change {
        Ok(Change::Write(new)) => new,
        other => panic!("{other:?}"),
    }
}

fn json(file: &[u8]) -> Json {
    parse(file, Limits::TRANSCRIPT_LINE).unwrap()
}

/// What the program that reads the file sees: the groups of each event.
fn groups_of(file: &Json, event: &str) -> Vec<Json> {
    let groups = file.get("hooks").and_then(|hooks| hooks.get(event));
    groups.and_then(Json::as_array).unwrap_or_default().to_vec()
}

// REQ-INST-002 REQ-INST-004
#[test]
fn adding_changes_no_other_byte_and_removing_gives_the_file_back() {
    check(6000, 8, settings, |file| {
        let file = file.as_bytes();
        let agent = Agent::ClaudeCode;
        let new = write(add(Some(file), agent, &program()));
        let (before, after) = (json(file), json(&new));
        // Every event has the groups that it had and ours after them; everything else has the value that it had.
        let has_ours = Event::ALL.into_iter().all(|event| {
            let old = groups_of(&before, event.name());
            let new = groups_of(&after, event.name());
            let handler = new
                .last()
                .unwrap()
                .get("hooks")
                .unwrap()
                .as_array()
                .unwrap()[0]
                .clone();
            new[..new.len() - 1] == old
                && handler
                    .get("command")
                    .unwrap()
                    .as_str()
                    .is_some_and(is_ours)
        });
        let others = |file: &Json| {
            let members = file.as_object().unwrap().iter();
            members
                .filter(|(key, _)| key != "hooks")
                .cloned()
                .collect::<Vec<_>>()
        };
        let moved = write(add(Some(&new), agent, &Program::on_path()));
        // `remove` only takes away, so what it gives back is the file, and every byte of it was still there.
        has_ours
            && others(&before) == others(&after)
            && groups_of(&before, "PreToolUse") == groups_of(&after, "PreToolUse")
            && add(Some(&new), agent, &program()) == Ok(Change::Unchanged)
            && write(remove(&new, agent)) == file
            && write(remove(&moved, agent)) == file
            && remove(file, agent) == Ok(Change::Unchanged)
    });
}

// REQ-INST-004
#[test]
fn what_the_user_adds_later_stays() {
    check(3000, 8, settings, |file| {
        let agent = Agent::ClaudeCode;
        let new = String::from_utf8(write(add(Some(file.as_bytes()), agent, &program()))).unwrap();
        // A handler of the user before each of ours, in the group of ours.
        let ours = "{\"type\": \"command\"";
        let squeezed: String = {
            let mut value = json(new.as_bytes());
            value = json(register_core::json::write(&value).as_bytes());
            register_core::json::write(&value)
        };
        let ours_squeezed = ours.replace(": ", ":");
        let edited = squeezed.replace(
            &ours_squeezed,
            &format!("{{\"command\":\"mine\"}},{ours_squeezed}"),
        );
        let left = json(&write(remove(edited.as_bytes(), agent)));
        Event::ALL.into_iter().all(|event| {
            let old = groups_of(&json(file.as_bytes()), event.name());
            let left = groups_of(&left, event.name());
            let mine = json(b"{\"hooks\":[{\"command\":\"mine\"}]}");
            left[..left.len() - 1] == old && left.last() == Some(&mine)
        })
    });
}
