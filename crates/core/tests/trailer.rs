//! Where the trailer goes in a commit message (FORMATS section 7).

mod support;

use register_core::ids::SessionKey;
use register_core::trailer::add;
use support::{Rng, check};

fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

// REQ-LINK-005
#[test]
fn the_trailer_is_the_last_line_in_a_paragraph_of_trailers() {
    const T: &str = "Agent-Session: claude-code:s1";
    #[rustfmt::skip]
    let cases = [
        // One line, with and without its end.
        ("subject\n", format!("subject\n\n{T}\n")),
        ("subject", format!("subject\n\n{T}\n")),
        ("subject  ", format!("subject  \n\n{T}\n")),
        // The subject is never a trailer, whatever it looks like.
        ("fix: a thing\n", format!("fix: a thing\n\n{T}\n")),
        ("\n\nfix: a thing\n", format!("\n\nfix: a thing\n\n{T}\n")),
        // A body.
        ("subject\n\nbody\nmore\n", format!("subject\n\nbody\nmore\n\n{T}\n")),
        // A last paragraph of trailers.
        ("subject\n\nReviewed-by: Ana\n", format!("subject\n\nReviewed-by: Ana\n{T}\n")),
        ("subject\n\nReviewed-by: Ana", format!("subject\n\nReviewed-by: Ana\n{T}\n")),
        ("s\n\nbody\n\nA: b\nC-1: d\n", format!("s\n\nbody\n\nA: b\nC-1: d\n{T}\n")),
        ("s\n \t\nA: b\n", format!("s\n \t\nA: b\n{T}\n")),
        // One that only looks like it.
        ("s\n\nNote: this\nis text\n", format!("s\n\nNote: this\nis text\n\n{T}\n")),
        ("s\n\nis text\nNote: this\n", format!("s\n\nis text\nNote: this\n\n{T}\n")),
        ("s\n\nA note: this\n", format!("s\n\nA note: this\n\n{T}\n")),
        ("s\n\nfix(x): this\n", format!("s\n\nfix(x): this\n\n{T}\n")),
        ("s\n\n: this\n", format!("s\n\n: this\n\n{T}\n")),
        ("s\n\nNote:this\n", format!("s\n\nNote:this\n\n{T}\n")),
        ("s\n\nNote:\n", format!("s\n\nNote:\n\n{T}\n")),
        ("s\n\nNote: \n", format!("s\n\nNote: \n\n{T}\n")),
        ("s\n\nhttps://x: y\n", format!("s\n\nhttps://x: y\n\n{T}\n")),
        // An earlier paragraph of trailers is not the last one.
        ("s\n\nA: b\n\nbody\n", format!("s\n\nA: b\n\nbody\n\n{T}\n")),
        // Empty lines at the end: one is enough, and none may part the trailer from the other trailers.
        ("s\n\n", format!("s\n\n{T}\n")),
        ("s\n\n\n\n", format!("s\n\n\n\n{T}\n")),
        ("s\n  ", format!("s\n  \n{T}\n")),
        ("s\n\nA: b\n\n\n", format!("s\n\nA: b\n{T}\n")),
        ("s\n\nA: b  \n \n", format!("s\n\nA: b  \n{T}\n")),
        // CRLF stays, and what is added has it too.
        ("s\r\n", format!("s\r\n\r\n{T}\r\n")),
        ("s\r\n\r\nbody", format!("s\r\n\r\nbody\r\n\r\n{T}\r\n")),
        ("s\r\n\r\nA: b\r\n", format!("s\r\n\r\nA: b\r\n{T}\r\n")),
        ("s\r\n\r\n\r\n", format!("s\r\n\r\n\r\n{T}\r\n")),
        // The last line end decides in a message that has both.
        ("s\r\n\r\nbody\n", format!("s\r\n\r\nbody\n\n{T}\n")),
        ("s\n\nbody\r\n", format!("s\n\nbody\r\n\r\n{T}\r\n")),
        // The trailer of another session, and lines that are nearly this one.
        ("s\n\nAgent-Session: codex:s1\n", format!("s\n\nAgent-Session: codex:s1\n{T}\n")),
        ("s\n\nAgent-Session: claude-code:s10\n", format!("s\n\nAgent-Session: claude-code:s10\n{T}\n")),
        ("s\n\nAgent-Session: claude-code:S1\n", format!("s\n\nAgent-Session: claude-code:S1\n{T}\n")),
        ("s\n\nAgent-Sessions: claude-code:s1\n", format!("s\n\nAgent-Sessions: claude-code:s1\n{T}\n")),
        ("s\n\nsee Agent-Session: claude-code:s1\n", format!("s\n\nsee Agent-Session: claude-code:s1\n\n{T}\n")),
    ];
    for (message, expected) in cases {
        let new = add(message.as_bytes(), &[key("claude-code:s1")]).unwrap();
        assert_eq!(String::from_utf8(new).unwrap(), expected, "{message:?}");
    }
}

// REQ-LINK-005
#[test]
fn a_message_that_has_the_trailer_is_not_changed() {
    for message in [
        "s\n\nAgent-Session: claude-code:s1\n",
        "s\n\nAgent-Session: claude-code:s1",
        "s\n\nagent-session: claude-code:s1\n",
        "s\n\nAGENT-SESSION: claude-code:s1\r\n",
        "s\n\nAgent-Session: claude-code:s1  \nReviewed-by: Ana\n",
        "s\n\nAgent-Session: claude-code:s1\n\nmore\n\n",
    ] {
        let new = add(message.as_bytes(), &[key("claude-code:s1")]);
        assert_eq!(new, None, "{message:?}");
    }
}

// REQ-LINK-005: Git refuses to commit with an empty message, and a trailer would make it commit.
#[test]
fn an_empty_message_stays_empty() {
    for message in ["", "\n", "\n\n", " \t\r\n"] {
        let new = add(message.as_bytes(), &[key("codex:x")]);
        assert_eq!(new, None, "{message:?}");
    }
}

// REQ-LINK-005
#[test]
fn each_session_has_one_trailer_in_the_order_given() {
    let both = [key("claude-code:s1"), key("codex:t1")];
    let one = "s\n\nAgent-Session: claude-code:s1\n";
    let two = "s\n\nAgent-Session: claude-code:s1\nAgent-Session: codex:t1\n";
    assert_eq!(add(b"s\n", &both), Some(two.into()));
    assert_eq!(add(one.as_bytes(), &both), Some(two.into()));
    assert_eq!(add(two.as_bytes(), &both), None);
    assert_eq!(add(b"s\n", &[]), None);
    let twice = [key("claude-code:s1"), key("claude-code:s1")];
    assert_eq!(add(b"s\n", &twice), Some(one.into()));
}

// REQ-LINK-005
#[test]
fn bytes_that_are_not_utf8_are_kept() {
    let new = add(b"caf\xe9\n\n\xff\xfe: x\n", &[key("codex:x")]);
    let expected = b"caf\xe9\n\n\xff\xfe: x\n\nAgent-Session: codex:x\n";
    assert_eq!(new, Some(expected.to_vec()));
}

// REQ-LINK-005: for every message, what was written stays, the trailers end it, and a second run changes nothing.
#[test]
fn any_message_keeps_its_text_and_ends_with_the_trailers() {
    const PIECES: &[&[u8]] = &[
        b"\n",
        b"\n",
        b"\r\n",
        b"\r",
        b" ",
        b"A: b",
        b"word",
        b":",
        b"-",
        b"\xff",
        b"\0",
        b"Agent-Session: codex:t",
    ];
    let generate = |rng: &mut Rng, size: usize| {
        let pieces = (0..rng.below(size + 1)).map(|_| rng.pick(PIECES).to_vec());
        pieces.collect::<Vec<_>>().concat()
    };
    let session = [key("claude-code:s1")];
    check(6000, 24, generate, |message| {
        let text = message.trim_ascii_end();
        let Some(new) = add(message, &session) else {
            return text.is_empty();
        };
        let line = b"Agent-Session: claude-code:s1";
        let Some(before) = new.trim_ascii_end().strip_suffix(line) else {
            return false;
        };
        let end = &new[before.len() + line.len()..];
        // Only empty lines at the end can go, and only where trailers stand before them.
        let is_kept = before.starts_with(message) || before.trim_ascii_end() == text;
        is_kept
            && before.starts_with(text)
            && before.ends_with(b"\n")
            && (end == b"\n" || end == b"\r\n")
            && add(&new, &session).is_none()
    });
}
