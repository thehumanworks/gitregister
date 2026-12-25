//! What a commit message says of sessions and agents (FORMATS section 7, "Reading").

mod support;

use register_core::ids::SessionKey;
use register_core::message::{KNOWN_AGENTS, Said, is_agent, read};
use support::{Rng, check};

const A: &str = "claude-code:5f0c2a9e-7b1d-4c3a-9e2f-0a1b2c3d4e5f";
const B: &str = "codex:b";

fn named(message: &[u8]) -> Vec<String> {
    let said = read(message);
    assert!(!said.names_more);
    let keys = said.sessions.iter();
    keys.map(|key| key.as_str().to_string()).collect()
}

fn co_authors(message: &[u8]) -> Vec<String> {
    read(message).co_authors.into_iter().collect()
}

// REQ-LINEAGE-002
#[test]
fn a_line_that_is_the_name_and_a_key_names_a_session() {
    #[rustfmt::skip]
    let cases = [
        format!("subject\n\nAgent-Session: {A}\n"),
        format!("subject\n\nAgent-Session: {A}"),
        format!("subject\n\nagent-session: {A}\n"),
        format!("subject\n\nAGENT-SESSION: {A}\n"),
        format!("subject\r\n\r\nAgent-Session: {A}\r\n"),
        format!("subject\n\n \t Agent-Session: {A}\n"),
        format!("subject\n\nAgent-Session: {A} \t \n"),
        format!("subject\n\nAgent-Session: {A} \t \r\n"),
        format!("subject\n\nAgent-Session:{A}\n"),
        format!("subject\n\nAgent-Session:\t  {A}\n"),
        // A squash on a forge: the messages of the commits stand in the body.
        format!("Merge (#12)\n\n* first\n\nAgent-Session: {A}\n\n* second\n\nmore text\n"),
        // Every line counts, the subject too.
        format!("Agent-Session: {A}"),
        // The same session twice.
        format!("s\n\nAgent-Session: {A}\n\nagent-session: {A}\n"),
    ];
    for message in &cases {
        assert_eq!(named(message.as_bytes()), [A], "{message:?}");
    }
}

// REQ-LINEAGE-002
#[test]
fn nothing_else_in_a_line_names_a_session() {
    #[rustfmt::skip]
    let cases = [
        format!("Agent-Session: {A} trailing words"),
        format!("Agent-Session: {A}, {B}"),
        format!("see Agent-Session: {A}"),
        format!("the session {A} did this"),
        format!("> Agent-Session: {A}"),
        format!("Agent-Session : {A}"),
        format!("Agent-Session {A}"),
        format!("Agent-Sessions: {A}"),
        format!("Session: {A}"),
        format!("Agent-Session:\n{A}"),
        // Only a line feed ends a line, only one CR is part of the end, and only it, a space and a tab are taken away.
        format!("subject\rAgent-Session: {A}"),
        format!("Agent-Session: {A}\r\r\n"),
        format!("Agent-Session: {A}\r \n"),
        format!("Agent-Session: {A}\u{c}\n"),
        format!("Agent-Session:\u{a0}{A}"),
        "Agent-Session: no-colon".to_string(),
        "Agent-Session: Upper:x".to_string(),
        "Agent-Session: codex:".to_string(),
        "Agent-Session: ".to_string(),
        "Agent-Session:".to_string(),
        "Agent-Session".to_string(),
        String::new(),
    ];
    for message in &cases {
        assert_eq!(read(message.as_bytes()), Said::default(), "{message:?}");
    }
}

// REQ-LINEAGE-002: the order is that of the message, and a line that is not UTF-8 hides nothing around it.
#[test]
fn each_session_is_named_once_in_the_order_of_the_message() {
    let text = format!("s\n\nAgent-Session: {B}\nAgent-Session: {A}\nAgent-Session: {B}\n");
    assert_eq!(named(text.as_bytes()), [B, A]);

    let mut bytes = b"caf\xe9\nAgent-Session: codex:\xff\nAgent-Session: codex:x\xe9\n".to_vec();
    bytes.extend_from_slice(text.as_bytes());
    assert_eq!(named(&bytes), [B, A]);
}

// REQ-FORGE-003: only the address is text. The name before it can be in any encoding.
#[test]
fn a_name_that_is_not_utf8_does_not_hide_the_address() {
    let known = co_authors(b"s\n\nCo-authored-by: Ren\xe9 <NoReply@Anthropic.com>\n");
    assert_eq!(known, ["noreply@anthropic.com"]);
    assert_eq!(co_authors(b"Co-authored-by: \xff<\xfe<a@b>"), ["a@b"]);
    // An address that is not UTF-8 is that of no agent, and hides no other line.
    let two = b"Co-authored-by: A <\xe9@b>\nCo-authored-by: B <b@c>\n";
    assert_eq!(co_authors(two), ["b@c"]);
}

// REQ-LINEAGE-002
#[test]
fn the_first_64_sessions_are_read() {
    let line = |number: usize| format!("Agent-Session: codex:{number}\n");
    let of = |count: usize| read((0..count).map(line).collect::<String>().as_bytes());
    let keys = |count: usize| -> Vec<SessionKey> {
        let keys = (0..count).map(|number| SessionKey::new(&format!("codex:{number}")));
        keys.map(Option::unwrap).collect()
    };
    for count in [63, 64] {
        let said = of(count);
        assert_eq!((said.sessions, said.names_more), (keys(count), false));
    }
    for count in [65, 66, 1_000] {
        let said = of(count);
        assert_eq!((said.sessions, said.names_more), (keys(64), true));
    }
    // One that was read already is no other one.
    let repeated = (0..64).chain([0, 63]).map(line).collect::<String>();
    assert!(!read(repeated.as_bytes()).names_more);
}

// REQ-FORGE-003
#[test]
fn the_address_of_a_co_author_ends_its_line() {
    let cases: [(&str, &[&str]); 16] = [
        ("Co-authored-by: Name <A@B.c>", &["a@b.c"]),
        ("CO-AUTHORED-BY: Name <a@b.c> \t\r\n", &["a@b.c"]),
        ("  co-authored-by:Name<a@b.c>\n", &["a@b.c"]),
        ("Co-authored-by: <a@b.c>", &["a@b.c"]),
        // The last `<` counts.
        ("Co-authored-by: A <x@y> <a@b.c>", &["a@b.c"]),
        ("Co-authored-by: \u{e9} <\u{c9}@B>", &["\u{c9}@b"]),
        // Several, each once.
        (
            "s\n\nCo-authored-by: A <a@b>\nCo-authored-by: C <c@d>\nCo-authored-by: X <A@B>",
            &["a@b", "c@d"],
        ),
        ("Co-authored-by: Name <a@b.c> and more", &[]),
        ("Co-authored-by: Name <a@b.c", &[]),
        ("Co-authored-by: Name a@b.c>", &[]),
        ("Co-authored-by: Name a@b.c", &[]),
        ("Co-authored-by: Name <>", &[]),
        ("Co-authored-by:", &[]),
        ("Co-authored-by Name <a@b.c>", &[]),
        ("by Co-authored-by: Name <a@b.c>", &[]),
        ("Signed-off-by: Name <a@b.c>", &[]),
    ];
    for (message, addresses) in cases {
        assert_eq!(co_authors(message.as_bytes()), addresses, "{message:?}");
    }
}

// REQ-FORGE-003
#[test]
fn an_agent_is_known_by_its_whole_address() {
    let expected = [
        "noreply@anthropic.com",
        "noreply@openai.com",
        "cursoragent@cursor.com",
    ];
    assert_eq!(KNOWN_AGENTS, expected);
    for address in expected {
        assert!(is_agent(address, &[]));
        assert!(is_agent(&address.to_uppercase(), &[]));
        assert!(!is_agent(&address[1..], &[]));
        assert!(!is_agent(&format!("{address}.example"), &[]));
    }
    let more = ["Bot@Example.com".to_string(), "x@y".to_string()];
    assert!(is_agent("bot@example.COM", &more));
    assert!(is_agent("x@y", &more));
    assert!(is_agent("noreply@anthropic.com", &more));
    assert!(!is_agent("bot@example.com", &[]));
    assert!(!is_agent("someone@example.com", &more));
    assert!(!is_agent("", &more));
}

/// Pieces of messages, and any bytes between them.
fn any_message(rng: &mut Rng, size: usize) -> Vec<u8> {
    let pieces: [&[u8]; 14] = [
        b"\n",
        b"\n",
        b"\r\n",
        b"\r",
        b" ",
        b"\t",
        b"Agent-Session:",
        b"agent-session: ",
        b"codex:one",
        b"my-agent:two",
        b"Co-authored-by: ",
        b"Name <",
        b"A@b.c",
        b">",
    ];
    let mut message = Vec::new();
    for _ in 0..size {
        if rng.below(8) == 0 {
            message.push(rng.below(256) as u8);
        } else {
            message.extend_from_slice(rng.pick(&pieces));
        }
    }
    message
}

/// The keys that whole lines name, found in another way than the product does: from each key to the lines that would name
/// it.
fn is_named_by_a_line(message: &[u8], key: &SessionKey) -> bool {
    message.split(|byte| *byte == b'\n').any(|line| {
        let Ok(line) = std::str::from_utf8(line) else {
            return false;
        };
        let line = line.strip_suffix('\r').unwrap_or(line);
        let before = line
            .trim_end_matches([' ', '\t'])
            .strip_suffix(key.as_str());
        let name = before.map(|before| before.trim_matches([' ', '\t']));
        name.is_some_and(|name| name.eq_ignore_ascii_case("agent-session:"))
    })
}

// REQ-LINEAGE-002: any bytes give an answer, and it has exactly the keys that whole lines name.
#[test]
fn every_key_is_that_of_a_whole_line_of_any_message() {
    check(20_000, 40, any_message, |message| {
        let said = read(message);
        let all = ["codex:one", "my-agent:two"].map(|key| SessionKey::new(key).unwrap());
        said.sessions
            .iter()
            .all(|key| is_named_by_a_line(message, key))
            && all
                .iter()
                .all(|key| said.sessions.contains(key) == is_named_by_a_line(message, key))
            && said.co_authors.iter().all(|address| {
                let text = message.to_ascii_lowercase();
                let inside = format!("<{address}>");
                text.windows(inside.len())
                    .any(|part| part == inside.as_bytes())
            })
    });
}

// REQ-LINEAGE-002: 10 MiB of whatever costs a look at each byte. With a second look at the rest from each place, this test
// would not end.
#[test]
fn a_message_of_ten_mebibytes_is_read_in_one_pass() {
    const SIZE: usize = 10 << 20;
    let long = |start: &str, fill: &str| -> Vec<u8> {
        let fill = fill.as_bytes().iter().copied().cycle();
        start.bytes().chain(fill).take(SIZE).collect()
    };
    for message in [
        long("", "\r"),
        long("", " "),
        long("", "\n"),
        long("", "\r\n"),
        long("Agent-Session: ", "a"),
        long("Agent-Session: codex:", "a"),
        long("Agent-Session:", " "),
        long("Co-authored-by: ", "<"),
        long("Co-authored-by: ", ">"),
        long("", "Agent-Session:"),
        long("", "Co-authored-by:\n"),
    ] {
        assert_eq!(read(&message), Said::default());
    }
    let same = read(&long(
        "",
        "Agent-Session: codex:a\nCo-authored-by: A <a@b>\n",
    ));
    assert_eq!((same.sessions.len(), same.co_authors.len()), (1, 1));

    // The result grows with what the message says, and the time with the logarithm of that at most.
    let distinct = |number: usize| format!("Co-authored-by: A <{number:07}@example.com>\n");
    let count = SIZE / distinct(0).len();
    let many = (0..count).rev().map(distinct).collect::<String>();
    let co_authors = read(many.as_bytes()).co_authors;
    assert_eq!(co_authors.len(), count);
    let first = co_authors.first().map(String::as_str);
    assert_eq!(first, Some("0000000@example.com"));
}
