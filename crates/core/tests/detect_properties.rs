//! Properties of single detectors over generated texts, each against a plain search that the test does by itself.

mod support;

use std::cell::Cell;
use std::fmt;

use register_core::detect::{Custom, Finding, scan};
use support::{Rng, check};

/// Something that must not appear in a failure message, because in real use it would be a secret.
struct Hidden<T>(T);

impl<T> fmt::Debug for Hidden<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(not shown: it holds made-up secrets; the seed makes it again)")
    }
}

const MARKER: &str = "[REDACTED:jwt]";

/// The end of the begin or end line (`word` says which) of a private key that starts at `at` in `text`.
fn key_line(text: &str, at: usize, word: &str) -> Option<usize> {
    let label_start = at + "-----".len() + word.len() + 1;
    if !text.as_bytes()[at..].starts_with(format!("-----{word} ").as_bytes()) {
        return None;
    }
    let label = text[label_start..].split('-').next().unwrap();
    let is_label = label
        .bytes()
        .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b' ')
        && (11..=57).contains(&label.len())
        && ["KEY", "KEY BLOCK"]
            .iter()
            .any(|end| label.ends_with(&format!("PRIVATE {end}")));
    let label_end = label_start + label.len();
    (is_label && text[label_end..].starts_with("-----")).then_some(label_end + 5)
}

/// Row 1 of DETECTORS section 2 as it is written: for every begin line, a look at every end line of the text.
fn private_keys(text: &str) -> Vec<(usize, usize)> {
    let lines = |word: &str| -> Vec<(usize, usize)> {
        let places = 0..text.len();
        places
            .filter_map(|at| Some((at, key_line(text, at, word)?)))
            .collect()
    };
    let end_lines = lines("END");
    let is_body = |c: char| c.is_ascii_alphanumeric() || "\t\n\u{b}\u{c}\r +/=\\-:,".contains(c);
    let block = |(start, after): (usize, usize)| {
        let next = end_lines.iter().find(|line| line.0 >= after);
        let end = match next {
            Some((start, end)) if start - after <= 16_384 => *end,
            _ => {
                let rest = &text[after..];
                after + rest.find(|c| !is_body(c)).unwrap_or(rest.len())
            }
        };
        // A marker ends the value, and the backslashes before it are not a part of it.
        match text[after..].find(MARKER).map(|at| after + at) {
            Some(marker) if marker <= end => (start, text[..marker].trim_end_matches('\\').len()),
            _ => (start, end),
        }
    };
    lines("BEGIN").into_iter().map(block).collect()
}

/// Begin and end lines in any order, whole or almost, with next to nothing or a long body between them.
fn key_text(rng: &mut Rng, size: usize) -> String {
    let mut text = String::new();
    for _ in 0..rng.below(2 * size + 1) {
        // Without its first dashes a line can share those of the line before it.
        let dashes = *rng.pick(&["-----", "-----", "-----", ""]);
        let label = *rng.pick(&["PRIVATE", "PRIVATE", "RSA PRIVATE", "PUBLIC", "A private"]);
        let block = *rng.pick(&["", "", " BLOCK"]);
        match rng.below(12) {
            0..=3 => text.push_str(&format!("{dashes}BEGIN {label} KEY{block}-----")),
            4..=7 => text.push_str(&format!("{dashes}END {label} KEY{block}-----")),
            8 => text.push_str(MARKER),
            9 if rng.below(16) == 0 => {
                let len = 16_382 + rng.below(5);
                text.push_str(&rng.pick(&["a", "."]).repeat(len));
            }
            _ => text.push_str(rng.pick::<&str>(&["\n", "aB+/=", "\\n", "\\", ".", "é", "K: v, "])),
        }
    }
    text
}

// REQ-REDACT-002, REQ-REDACT-004 (bounded work): the end line of each begin line is the one that a search of the whole
// list for each of them finds.
#[test]
fn private_keys_are_found_like_a_plain_search_finds_them() {
    let (blocks, empty) = (Cell::new(0), Cell::new(0));
    let generate = |rng: &mut Rng, size| Hidden(key_text(rng, size));
    check(4_000, 16, generate, |Hidden(text)| {
        let expected = private_keys(text);
        blocks.set(blocks.get() + expected.len());
        let without_body = |span: &&(usize, usize)| text[span.0..span.1].contains("----------END ");
        empty.set(empty.get() + expected.iter().filter(without_body).count());
        let found = scan(text, &Custom::none());
        let found = found.iter().filter(|finding| finding.kind == "private-key");
        found
            .map(|finding| (finding.start, finding.end))
            .eq(expected)
    });
    assert!(blocks.get() > 4_000, "{} blocks", blocks.get());
    assert!(empty.get() > 500, "{} with an empty body", empty.get());
}

/// Literals, environment values and a text of a few characters, so that they occur often and overlap.
fn searched(rng: &mut Rng, size: usize) -> ([Vec<String>; 2], String) {
    let alphabet = &["a", "b", "é", "[", "]"][..*rng.pick(&[1, 2, 5])];
    let some = |rng: &mut Rng, pieces: usize| -> String {
        (0..pieces).map(|_| *rng.pick(alphabet)).collect()
    };
    // Some are too short; those are left out below.
    let list = |rng: &mut Rng| -> Vec<String> {
        let count = rng.below(4);
        let texts = (0..count).map(|_| {
            let pieces = 3 + rng.below(6);
            some(rng, pieces)
        });
        texts.filter(|text| text.len() >= 4).collect()
    };
    let mut lists = [list(rng), list(rng)];
    if let ([first, ..], 0) = (&*lists[0], rng.below(4)) {
        // The same text in both lists.
        lists[1].push(first.clone());
    }
    let mut text = String::new();
    for _ in 0..size {
        let known: Vec<&String> = lists.iter().flatten().collect();
        match rng.below(6) {
            0 if !known.is_empty() => text.push_str(rng.pick(&known)),
            1 if rng.below(4) == 0 => text.push_str(MARKER),
            _ => {
                let pieces = rng.below(5);
                text.push_str(&some(rng, pieces));
            }
        }
    }
    (lists, text)
}

/// Every occurrence of the texts, by a comparison at every place: start, end and kind. Those that share a byte with a
/// marker are none (DETECTORS section 1, "Stable").
fn occurrences(
    [literals, env]: &[Vec<String>; 2],
    text: &str,
) -> Vec<(usize, usize, &'static str)> {
    let markers: Vec<usize> = text.match_indices(MARKER).map(|(at, _)| at).collect();
    let mut all = Vec::new();
    for (list, kind) in [(literals, "literal"), (env, "env")] {
        for searched in list {
            for start in 0..text.len() {
                let end = start + searched.len();
                let is_free = |at: &usize| end <= *at || at + MARKER.len() <= start;
                if text.as_bytes()[start..].starts_with(searched.as_bytes())
                    && markers.iter().all(is_free)
                {
                    all.push((start, end, kind));
                }
            }
        }
    }
    all
}

// REQ-REDACT-003: DETECTORS section 4, what is reported for user literals and environment values.
#[test]
fn literals_and_environment_values_are_covered_and_nothing_else_is() {
    let (told, joined) = (Cell::new(0), Cell::new(0));
    let generate = |rng: &mut Rng, size| Hidden(searched(rng, size));
    check(6_000, 12, generate, |Hidden((lists, text))| {
        let custom = Custom::new(&lists[0], &lists[1]).unwrap();
        let findings = scan(text, &custom);
        let is_own = |finding: &&Finding| matches!(finding.kind, "literal" | "env");
        let findings: Vec<&Finding> = findings.iter().filter(is_own).collect();
        let occurrences = occurrences(lists, text);
        let covered = |spans: &mut dyn Iterator<Item = (usize, usize)>| {
            let mut covered = vec![false; text.len()];
            spans.for_each(|(start, end)| covered[start..end].fill(true));
            covered
        };
        let expected = covered(&mut occurrences.iter().map(|one| (one.0, one.1)));
        told.set(told.get() + findings.len());

        // Of those that end together the longest is told, and a literal before an equal environment value.
        let is_told = |one: &(usize, usize, &str)| {
            let together = occurrences.iter().filter(|other| other.1 == one.1);
            together.clone().all(|other| other.0 >= one.0)
                && together
                    .clone()
                    .all(|other| other.0 > one.0 || other.2 != "literal" || one.2 == "literal")
        };
        // The first of those that a finding stands for starts where it does.
        let has_its_kind = |finding: &&Finding| {
            let is_whole =
                |one: &&(usize, usize, &str)| (one.0, one.1) == (finding.start, finding.end);
            joined.set(joined.get() + usize::from(!occurrences.iter().any(|one| is_whole(&one))));
            occurrences.iter().any(|one| {
                one.0 == finding.start
                    && one.1 <= finding.end
                    && one.2 == finding.kind
                    && is_told(one)
            })
        };
        covered(&mut findings.iter().map(|f| (f.start, f.end))) == expected
            && findings.iter().all(has_its_kind)
    });
    assert!(told.get() > 6_000, "{} findings", told.get());
    assert!(
        joined.get() > 500,
        "{} for several occurrences",
        joined.get()
    );
}
