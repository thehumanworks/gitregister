//! What is kept of a commit's message, and how many messages are read at once (ARCHITECTURE section 7.1). Git has no limit for
//! a message, a clone brings messages of any size, and similar ones pack to almost nothing.

use register_core::message::{self, Said};
use register_host::MAX_OUTPUT_BYTES;

/// The most bytes that are kept of a subject.
const MOST_OF_SUBJECT: usize = 4_096;

/// The most sessions that are read from one message, as in the core (FORMATS section 7).
const MOST_SESSIONS: usize = 64;

/// The most co-authors that are kept of a message, and the most bytes that the value of such a line may have.
const MOST_CO_AUTHORS: usize = 64;
const MOST_OF_CO_AUTHOR: usize = 1_024;

/// The most bytes of an answer of Git about several messages.
const MOST_AT_ONCE: u64 = 8 * 1024 * 1024;

/// How many bytes of the answer one byte of a commit can become: Git prints the first paragraph twice, alone and in the
/// message, and turns a byte of another encoding into at most three of UTF-8.
const PRINTED: u64 = 2 * 3;

/// What stands at the end of a subject that is cut.
const CUT: &str = "…";

/// The subject line of a commit, as far as it is kept. As a string it is what a person reads, with a mark when it is cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    shown: String,
    is_cut: bool,
}

impl Subject {
    /// The start of the line that Git prints, in which each byte that is no text becomes a sign for that.
    pub fn new(line: &[u8]) -> Subject {
        // No byte becomes less than one, so these always give more than is kept when there is more. They can end inside a
        // character, which then lies behind what is kept.
        let start = &line[..line.len().min(MOST_OF_SUBJECT + 4)];
        let start = String::from_utf8_lossy(start);
        let kept = &start[..start.floor_char_boundary(MOST_OF_SUBJECT)];
        let is_cut = kept.len() < start.len();
        let mark = if is_cut { CUT } else { "" };
        Subject {
            shown: format!("{kept}{mark}"),
            is_cut,
        }
    }

    /// What is kept of the subject itself.
    pub fn text(&self) -> &str {
        let mark = if self.is_cut { CUT } else { "" };
        self.shown.strip_suffix(mark).unwrap_or(&self.shown)
    }

    pub fn is_cut(&self) -> bool {
        self.is_cut
    }
}

impl AsRef<str> for Subject {
    fn as_ref(&self) -> &str {
        &self.shown
    }
}

/// What a message says, which can be any bytes: what [`message::read`] gives, but of the co-authors only the first ones,
/// and none whose value is too long. Each line is read alone, so that nothing grows with the message.
pub fn read(message: &[u8]) -> Said {
    let mut said = Said::default();
    for line in message.split(|byte| *byte == b'\n') {
        let one = message::read(line);
        for key in one.sessions {
            if said.sessions.contains(&key) {
                continue;
            }
            if said.sessions.len() < MOST_SESSIONS {
                said.sessions.push(key);
            } else {
                said.names_more = true;
            }
        }
        for address in one.co_authors {
            if said.co_authors.len() < MOST_CO_AUTHORS && value(line).len() <= MOST_OF_CO_AUTHOR {
                said.co_authors.insert(address);
            }
        }
    }
    said
}

/// What stands behind the first colon of a line, without the blanks around it.
fn value(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let mut value = line.splitn(2, |byte| *byte == b':').nth(1).unwrap_or(line);
    while let [b' ' | b'\t', rest @ ..] | [rest @ .., b' ' | b'\t'] = value {
        value = rest;
    }
    value
}

/// Commits whose messages are asked for in one question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    /// How many commits.
    pub count: usize,
    /// The most bytes that Git answers about them.
    pub bytes: u64,
}

/// How the commits with these sizes are asked for, so that no answer is larger than what is read at once. A commit that is
/// too large for that is asked for alone.
pub fn groups(sizes: &[u64]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for size in sizes {
        let printed = size.saturating_mul(PRINTED);
        if let Some(last) = groups.last_mut()
            && last.bytes.saturating_add(printed) <= MOST_AT_ONCE
        {
            last.count += 1;
            last.bytes += printed;
        } else {
            groups.push(Group {
                count: 1,
                bytes: printed,
            });
        }
    }
    groups
}

/// Empties `buffer` and gives it room for an answer of so many bytes before Git prints it. An answer that has no room makes
/// the buffer grow, which takes twice the memory for a moment.
pub fn make_room(buffer: &mut Vec<u8>, bytes: u64) {
    buffer.clear();
    // One byte more shows that an answer is larger than any may be.
    let most = bytes.min(MAX_OUTPUT_BYTES).saturating_add(1);
    let most = usize::try_from(most).unwrap_or(usize::MAX);
    if buffer.capacity() < most {
        // Growing would copy what is in the old memory.
        *buffer = Vec::new();
        // Without that much memory the answer may still fit.
        let _ = buffer.try_reserve_exact(most);
    }
}

/// Gives up the memory that only a commit which was read alone needed.
pub fn make_small(buffer: &mut Vec<u8>) {
    if buffer.capacity() as u64 > MOST_AT_ONCE.saturating_add(1) {
        *buffer = Vec::new();
    }
}

#[cfg(test)]
#[path = "../../../core/tests/support/mod.rs"]
mod random;

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::random::{Rng, check};
    use super::*;

    /// The subject as it was read without a limit, cut one character after the other.
    fn cut(line: &[u8]) -> (String, bool) {
        let whole = String::from_utf8_lossy(line);
        let mut kept = String::new();
        for one in whole.chars() {
            if kept.len() + one.len_utf8() > 4_096 {
                return (kept, true);
            }
            kept.push(one);
        }
        (kept, false)
    }

    // REQ-NFR-008, FORMATS section 8 (`subjectIsCut`)
    #[test]
    fn a_subject_is_kept_up_to_a_limit() {
        let x = |count: usize| "x".repeat(count);
        for (line, kept, is_cut) in [
            (x(0), x(0), false),
            (x(4_096), x(4_096), false),
            (x(4_097), x(4_096), true),
            (x(4_095) + "€", x(4_095), true),
            (x(4_093) + "€", x(4_093) + "€", false),
            (x(4_092) + "😀", x(4_092) + "😀", false),
            (x(4_093) + "😀" + &x(9), x(4_093), true),
            // A mark that somebody wrote is no cut.
            ("a…".to_string(), "a…".to_string(), false),
            (x(4_093) + "……", x(4_093) + "…", true),
        ] {
            let subject = Subject::new(line.as_bytes());
            assert_eq!((subject.text(), subject.is_cut()), (&*kept, is_cut));
            let mark = if is_cut { "…" } else { "" };
            assert_eq!(subject.as_ref(), format!("{kept}{mark}"));
        }
    }

    // REQ-NFR-008: whatever bytes a subject has around the limit, what is kept is what was read without one, cut.
    #[test]
    fn every_subject_is_the_whole_one_cut() {
        let pieces: [&[u8]; 9] = [
            b"x",
            b" ",
            "é".as_bytes(),
            "€".as_bytes(),
            "😀".as_bytes(),
            b"\xff",
            b"\xe2\x82",
            b"\xf0\x9f\x98",
            b"\x80",
        ];
        let any = |rng: &mut Rng, size: usize| {
            let mut line = vec![b'x'; [0, 1_360, 4_085, 4_090][rng.below(4)]];
            if rng.below(3) == 0 {
                line.fill(0xff);
            }
            (0..size).for_each(|_| line.extend_from_slice(rng.pick(&pieces)));
            line
        };
        check(20_000, 24, any, |line| {
            let subject = Subject::new(line);
            subject.text().len() <= 4_096
                && (subject.text().to_string(), subject.is_cut()) == cut(line)
        });
    }

    /// The co-authors that are kept, found in another way than the product does: the lines that the core reads one from
    /// alone, those with a value that is too long left out, and the first 64 addresses of the rest.
    fn first_co_authors(message: &[u8]) -> BTreeSet<String> {
        let mut found: Vec<String> = Vec::new();
        for line in message.split(|byte| *byte == b'\n') {
            let Some(address) = message::read(line).co_authors.pop_first() else {
                continue;
            };
            let start = line.iter().position(|byte| *byte == b':').unwrap();
            let is_blank = |byte: &u8| b" \t\r".contains(byte);
            let from = line[start + 1..].iter().position(|byte| !is_blank(byte));
            let end = line.iter().rposition(|byte| !is_blank(byte)).unwrap();
            let length = end - (start + 1 + from.unwrap()) + 1;
            if length <= 1_024 && !found.contains(&address) {
                found.push(address);
            }
        }
        found.into_iter().take(64).collect()
    }

    /// A message with around 64 sessions and 64 co-authors at most, some of them twice, some too long, and any bytes
    /// between them.
    fn any_message(rng: &mut Rng, size: usize) -> Vec<u8> {
        let mut message = b"Subject\n\n".to_vec();
        for _ in 0..size {
            let number = rng.below(90);
            let line = match rng.below(8) {
                0 | 1 => format!("Agent-Session: codex:{number}"),
                2..=4 => format!("co-authored-by: Name <{number}@Example.com>"),
                5 => {
                    // The value has 1,023 bytes to 1,026.
                    let address = format!("<{number:02}@example.com>");
                    let name = "n".repeat(1_023 + rng.below(4) - address.len());
                    format!("  Co-authored-by: \t{name}{address} \t")
                }
                6 => "\u{fffd}\r\r<a@b>".to_string(),
                _ => String::new(),
            };
            message.extend_from_slice(line.as_bytes());
            if rng.below(16) == 0 {
                message.push(rng.below(256) as u8);
            }
            message.extend_from_slice(rng.pick(&[&b"\n"[..], b"\r\n", b"\n\n"]));
        }
        message
    }

    // REQ-NFR-008, REQ-LINEAGE-002, REQ-FORGE-003: for any message, what is kept is within the bounds and is what was read
    // without them, cut. The sessions had their bound before.
    #[test]
    fn every_message_says_what_it_said_cut() {
        check(3_000, 400, any_message, |bytes| {
            let (said, whole) = (read(bytes), message::read(bytes));
            said.sessions.len() <= 64
                && (&said.sessions, said.names_more) == (&whole.sessions, whole.names_more)
                && said.co_authors.len() <= 64
                && said.co_authors.iter().all(|one| one.len() <= 1_024)
                && said.co_authors.is_subset(&whole.co_authors)
                && said.co_authors == first_co_authors(bytes)
        });
    }

    // REQ-NFR-008, REQ-FORGE-003
    #[test]
    fn the_first_64_co_authors_are_kept() {
        let line = |number: usize| format!("Co-authored-by: A <{number:03}@b.c>\n");
        let lines = |count: usize| (0..count).rev().map(line).collect::<String>();
        for (count, kept) in [(63, 63), (64, 64), (65, 64), (1_000, 64)] {
            let said = read(lines(count).as_bytes());
            assert_eq!(said.co_authors.len(), kept, "{count}");
            // The first ones of the message, whatever their order among themselves.
            let last = format!("{:03}@b.c", count - kept);
            assert_eq!(said.co_authors.first(), Some(&last), "{count}");
        }
        // One that was read already takes no place, and an agent among the first is found.
        let twice = lines(63) + &lines(63) + "Co-authored-by: Claude <noreply@anthropic.com>\n";
        let is_agent = |one: &String| message::is_agent(one, &[]);
        assert!(read(twice.as_bytes()).co_authors.iter().any(is_agent));

        for (length, is_kept) in [(1_024, true), (1_025, false)] {
            let value = format!("{}<a@b.c>", "n".repeat(length - 7));
            for (before, after) in [("", ""), (" \t", "  \t"), ("", "\r")] {
                let text = format!("s\n\nCo-authored-by:{before}{value}{after}\n");
                let said = read(text.as_bytes());
                assert_eq!(!said.co_authors.is_empty(), is_kept, "{length}");
            }
        }
    }

    // REQ-NFR-008: at most 8 MiB of an answer, each byte of a commit counted six times.
    #[test]
    fn commits_are_grouped_by_their_sizes() {
        const HALF: u64 = 4 * 1024 * 1024 / 6;
        let cases: [(&[u64], &[usize]); 9] = [
            (&[], &[]),
            (&[0], &[1]),
            (&[HALF, HALF], &[2]),
            (&[HALF, HALF, 1], &[3]),
            (&[HALF + 1, HALF], &[2]),
            (&[HALF + 1, HALF + 1], &[1, 1]),
            (&[1, 9 * HALF, 1, 1], &[1, 1, 2]),
            (&[u64::MAX, u64::MAX, 0], &[1, 1, 1]),
            (&[250; 1_000], &[1_000]),
        ];
        for (sizes, expected) in cases {
            let groups = groups(sizes);
            let counts: Vec<usize> = groups.iter().map(|group| group.count).collect();
            assert_eq!(counts, expected, "{sizes:?}");
            let bytes = groups.iter().map(|group| group.bytes);
            let bytes = bytes.fold(0, u64::saturating_add);
            let all = sizes.iter().fold(0, |all: u64, size| {
                all.saturating_add(size.saturating_mul(6))
            });
            assert_eq!(bytes, all, "{sizes:?}");
        }
    }

    // REQ-NFR-008: one buffer for all answers, never larger than any answer may be, and small after a large one.
    #[test]
    fn a_buffer_is_used_again() {
        let mut buffer = Vec::new();
        make_room(&mut buffer, MOST_AT_ONCE);
        let (place, room) = (buffer.as_ptr(), buffer.capacity());
        assert_eq!(room, 8 * 1024 * 1024 + 1);
        for bytes in [0, 5, MOST_AT_ONCE] {
            buffer.push(1);
            make_small(&mut buffer);
            make_room(&mut buffer, bytes);
            assert_eq!((buffer.len(), buffer.as_ptr()), (0, place));
        }
        for bytes in [MAX_OUTPUT_BYTES, MAX_OUTPUT_BYTES + 1, u64::MAX] {
            make_room(&mut buffer, bytes);
            assert_eq!(buffer.capacity(), 256 * 1024 * 1024 + 1);
            make_small(&mut buffer);
            assert_eq!(buffer.capacity(), 0);
        }
    }
}
