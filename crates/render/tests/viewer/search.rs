//! Find-in-log: which matches there are, which one is active, and which page is shown.

use register_adapters::{Status, Tool};
use register_core::json::write;

use super::support::{Rng, grouped, hostile, hostile_case, visible, visible_json, word_for};
use super::*;

const ACTIVE: &str = "<mark class=\"active\" id=\"match\">";

/// The marked texts of a page, still escaped, and which of them are active.
fn marks(page: &str) -> Vec<(&str, bool)> {
    let parts = page.split("<mark").skip(1);
    parts
        .map(|part| {
            let (tag, rest) = part.split_once('>').unwrap();
            let is_active = tag == " class=\"active\" id=\"match\"";
            assert!(is_active || tag.is_empty(), "{tag}");
            (rest.split_once("</mark>").unwrap().0, is_active)
        })
        .collect()
}

/// What the page says about the matches, without its links.
fn said(page: &str) -> String {
    let line = between(page, "<p class=\"matches\">", "</p>");
    let mut words = String::new();
    for part in line.split('<') {
        match part.split_once('>') {
            // The words of a link are not wanted.
            Some(("/a", rest)) => words.push_str(rest),
            Some(_) => {}
            None => words.push_str(part),
        }
    }
    words.trim().to_string()
}

/// The links to the match before and after.
fn neighbours(page: &str) -> [Option<&str>; 2] {
    let line = between(page, "<p class=\"matches\">", "</p>");
    ["Match before", "Match after"].map(|words| {
        let (before, _) = line.split_once(&format!("\">{words}</a>"))?;
        Some(before.rsplit_once("href=\"").unwrap().1)
    })
}

// REQ-SERVE-001, REQ-NFR-008: the text is found as it is shown, without case for ASCII, and never as a pattern.
#[test]
fn a_text_is_found_as_it_is_shown() {
    let cases: [(&str, &str, &[&str]); 24] = [
        ("a cat and a Cat", "CAT", &["cat", "Cat"]),
        ("a cat", "dog", &[]),
        // What had to be escaped.
        ("if a < b && c", "<", &["&lt;"]),
        ("if a < b && c", "< B &", &["&lt; b &amp;"]),
        ("if a < b && c", "&", &["&amp;", "&amp;"]),
        ("&lt; <", "&lt;", &["&amp;lt;"]),
        ("a &amp; b", "amp", &["amp"]),
        ("a & b", "amp", &[]),
        ("a < b", "lt", &[]),
        ("\"x\" 'y'", "\"X\" '", &["\"x\" '"]),
        // Characters of patterns.
        ("a.c abc", "a.c", &["a.c"]),
        ("a*", ".*", &[]),
        (
            "[a-z]+ (x|y)$ \\d",
            "[a-z]+ (x|y)$ \\D",
            &["[a-z]+ (x|y)$ \\d"],
        ),
        ("100%_", "%_", &["%_"]),
        // Only ASCII letters have no case.
        ("\u{c9} \u{e9}", "\u{e9}", &["\u{e9}"]),
        ("\u{212a} k", "K", &["k"]),
        // Matches do not overlap.
        ("aaaaa", "aa", &["aa", "aa"]),
        // Characters that show nothing are found by what stands for them.
        ("a\u{202e}b", "\\u{202E}", &["\\u{202e}"]),
        ("a\\u{202e}b", "\\u{202e}", &["\\u{202e}"]),
        ("a\0", "{0", &["{0"]),
        ("a\r\nb", "a\nB", &["a\nb"]),
        ("a\tb", "\t", &["\t"]),
        // Words of ours are not a text of the session.
        ("x", "Prompt", &[]),
        ("", "empty", &[]),
    ];
    for (text, find, expected) in cases {
        let page = session(&prompts(&[text]), &query(find));
        let found: Vec<&str> = marks(&page).into_iter().map(|(text, _)| text).collect();
        assert_eq!(found, expected, "{find:?} in {text:?}");
        let words = match expected.len() {
            0 => "no match".to_string(),
            count => format!("1 of {count}"),
        };
        assert_eq!(said(&page), words);
    }
}

fn query(find: &str) -> String {
    let encoded = find.bytes().map(|byte| format!("%{byte:02x}"));
    format!("find={}", encoded.collect::<String>())
}

// REQ-SERVE-001: a match ends with its text, so none crosses two of them or two entries.
#[test]
fn a_match_does_not_cross_two_texts() {
    let mut call = entry(Kind::Tool);
    call.id = Some("onetwo".to_string());
    call.files = vec!["/one".to_string(), "two".to_string()];
    call.tool = Some(Tool {
        name: Some("one".to_string()),
        args: Some(super::support::parse_json(r#"["two","one"]"#)),
        summary: Some("two one".to_string()),
        result: Some("two".to_string()),
        status: Status::Success,
    });
    let mut other = entry(Kind::Response);
    other.text = Some("one".to_string());
    let case = case(Some(vec![call, other]));
    let count = |find: &str| marks(&session(&case, &query(find))).len();
    assert_eq!(count("onetwo"), 1);
    // The name, the ID, a file, an argument, the summary, and the text of the response.
    assert_eq!(count("one"), 6);
    assert_eq!(count("two"), 5);
    assert_eq!(count("one\ntwo"), 0);
    // The status and the labels are ours.
    assert_eq!(count("success"), 0);
    assert_eq!(count("Arguments"), 0);
}

// REQ-SERVE-001, REQ-NFR-008: the field holds what was looked for, and no text gets out of its quotes.
#[test]
fn the_field_holds_the_text() {
    for find in [
        "x",
        "\"><script>alert(1)</script>",
        "\" autofocus onfocus=\"x",
        "'&quot;&\\u{202e}\"",
        "a | onfocus=x",
        "\"",
        " a  b ",
    ] {
        let page = session(&prompts(&["x"]), &query(find));
        let field = format!(
            "start input | type=search | name=find | maxlength=200 | value={}",
            visible(find)
        );
        let events = events(&page);
        assert_eq!(
            events.iter().filter(|event| **event == field).count(),
            1,
            "{find:?}"
        );
        assert!(!page.contains("<script"));
    }
    let nothing = session(&prompts(&["x"]), "");
    assert!(nothing.contains(" maxlength=\"200\" value=\"\"></label>"));
    // The links look for the same text again.
    let page = session(&prompts(&["a\"&b a\"&b"]), &query("A\"&b"));
    let next = neighbours(&page)[1].unwrap();
    assert!(next.ends_with("?find=A%22%26b&amp;at=2#match"), "{next}");
}

/// A log of `count` prompts, of which those at `places` have so many matches of `x`, in capitals.
fn log(count: usize, places: &[(usize, usize)]) -> Case {
    let mut texts = vec![String::from("-"); count];
    for &(place, matches) in places {
        texts[place] = "-X".repeat(matches);
    }
    prompts(&texts.iter().map(String::as_str).collect::<Vec<_>>())
}

/// The numbers of the match before and the match after.
type Neighbours = [Option<usize>; 2];

// REQ-SERVE-001: the page is the one that holds the active match, whose number counts from the start of the log.
#[test]
fn the_page_holds_the_active_match() {
    // Two on the first page, none on the second, three on the third, one on the fourth, none on the fifth.
    let case = log(900, &[(0, 1), (199, 1), (400, 2), (599, 1), (600, 1)]);
    let cases: [(&str, usize, &str, Option<usize>, Neighbours); 16] = [
        // The query, the page, what is said, which mark of the page is active, the neighbours.
        ("", 1, "1 of 6", Some(0), [None, Some(2)]),
        ("&at=1", 1, "1 of 6", Some(0), [None, Some(2)]),
        ("&at=2", 1, "2 of 6", Some(1), [Some(1), Some(3)]),
        ("&at=3", 3, "3 of 6", Some(0), [Some(2), Some(4)]),
        ("&at=4", 3, "4 of 6", Some(1), [Some(3), Some(5)]),
        ("&at=5", 3, "5 of 6", Some(2), [Some(4), Some(6)]),
        ("&at=6", 4, "6 of 6", Some(0), [Some(5), None]),
        // Past the end stands the last one.
        ("&at=7", 4, "6 of 6", Some(0), [Some(5), None]),
        (
            "&at=18446744073709551615",
            4,
            "6 of 6",
            Some(0),
            [Some(5), None],
        ),
        // The match decides, not the page.
        ("&at=3&page=1", 3, "3 of 6", Some(0), [Some(2), Some(4)]),
        // A page alone shows itself, with its first match.
        ("&page=1", 1, "1 of 6", Some(0), [None, Some(2)]),
        (
            "&page=2",
            2,
            "none on this page, of 6",
            None,
            [Some(2), Some(3)],
        ),
        ("&page=3", 3, "3 of 6", Some(0), [Some(2), Some(4)]),
        ("&page=4", 4, "6 of 6", Some(0), [Some(5), None]),
        (
            "&page=5",
            5,
            "none on this page, of 6",
            None,
            [Some(6), None],
        ),
        (
            "&page=9",
            5,
            "none on this page, of 6",
            None,
            [Some(6), None],
        ),
    ];
    for (query, number, words, active, links) in cases {
        let page = session(&case, &format!("find=x{query}"));
        assert!(
            page.contains(&format!("<span>Page {number} of 5: ")),
            "{query}"
        );
        assert_eq!(numbers(&page)[0], (number - 1) * 200 + 1, "{query}");
        assert_eq!(said(&page), words, "{query}");
        assert_eq!(
            marks(&page).iter().position(|(_, is)| *is),
            active,
            "{query}"
        );
        assert_eq!(page.matches(ACTIVE).count(), usize::from(active.is_some()));
        let expected =
            links.map(|link| link.map(|at| format!("{}?find=x&amp;at={at}#match", address(&case))));
        assert_eq!(
            neighbours(&page).map(|link| link.map(str::to_string)),
            expected
        );
    }
    // The links between the pages keep the search.
    let page = session(&case, "find=x&at=3&kind=prompt");
    let nav = format!("{}?kind=prompt&amp;find=x&amp;page=4\"", address(&case));
    assert_eq!(page.matches(&nav).count(), 2);
}

// REQ-SERVE-001: a search leads to its first match, wherever that is, and one that finds nothing leaves the page alone.
#[test]
fn a_search_leads_to_its_first_match() {
    let late = log(900, &[(450, 1), (700, 1)]);
    let nothing = log(900, &[]);
    for (case, query, number, words) in [
        (&late, "find=x", 3, "1 of 2"),
        (&late, "find=x&at=2", 4, "2 of 2"),
        (&late, "find=x&page=1", 1, "none on this page, of 2"),
        (&nothing, "find=x", 1, "no match"),
        (&nothing, "find=x&at=1", 1, "no match"),
        (&nothing, "find=x&page=2", 2, "no match"),
        (&nothing, "find=x&at=1&page=2", 2, "no match"),
    ] {
        let page = session(case, query);
        assert_eq!(numbers(&page)[0], (number - 1) * 200 + 1, "{query}");
        assert_eq!(said(&page), words, "{query}");
        assert_eq!(page.contains(ACTIVE), words.starts_with(char::is_numeric));
    }
}

// REQ-SERVE-001: only the kinds that are shown are searched.
#[test]
fn the_kinds_and_the_search_go_together() {
    let texts = |kind: Kind, text: &str| Entry {
        text: Some(text.to_string()),
        ..entry(kind)
    };
    let mut entries: Vec<Entry> = Vec::new();
    for _ in 0..300 {
        entries.push(texts(Kind::Prompt, "x"));
        entries.push(texts(Kind::Response, "x x"));
    }
    let case = case(Some(entries));
    for (query, words, number) in [
        ("find=x&at=300", "300 of 900", 200),
        ("find=x&kind=prompt&at=300", "300 of 300", 599),
        ("find=x&kind=response&at=300", "300 of 600", 300),
        ("find=x&kind=tool&at=300", "no match", 0),
    ] {
        let page = session(&case, query);
        assert_eq!(said(&page), words, "{query}");
        // The active match is in this entry.
        let before = page.split_once(ACTIVE).map(|(before, _)| before);
        let found = before.map_or(0, |before| *numbers(before).last().unwrap());
        assert_eq!(found, number, "{query}");
    }
}

const MORE: &str =
    " (there are more: only the first 10,000 are counted and marked, so narrow the search)";

// REQ-SERVE-001, REQ-NFR-009: the first 10,000 are the matches. They are counted, marked and reached, and every page of such a
// search says that there are more.
#[test]
fn the_count_stops() {
    // The log, and the pages with how many marks each has.
    let logs: [(Case, &[usize], &str); 8] = [
        (log(1, &[(0, 9_999)]), &[9_999], ""),
        (log(1, &[(0, 10_000)]), &[10_000], ""),
        (log(1, &[(0, 10_001)]), &[10_000], MORE),
        (log(2, &[(0, 10_000), (1, 1)]), &[10_000], MORE),
        (log(300, &[(0, 9_000), (250, 1_000)]), &[9_000, 1_000], ""),
        (log(300, &[(0, 9_000), (250, 1_001)]), &[9_000, 1_000], MORE),
        // The last one falls within an entry that has more, and others follow.
        (
            log(500, &[(0, 9_000), (250, 40_000), (299, 1), (450, 2)]),
            &[9_000, 1_000, 0],
            MORE,
        ),
        (log(500, &[(0, 10_001), (450, 2)]), &[10_000, 0, 0], MORE),
    ];
    for (case, pages, more) in &logs {
        let count: usize = pages.iter().sum();
        let count = grouped(count as u64);
        let page = session(case, "find=x&at=20000");
        assert_eq!(said(&page), format!("{count} of {count}{more}"));
        assert_eq!(neighbours(&page)[1], None);
        // It is the last mark that there is.
        let found = marks(&page);
        let active = found.iter().position(|(_, is_active)| *is_active);
        assert_eq!(active, Some(found.len() - 1));

        let mut first = 1;
        for (index, expected) in pages.iter().enumerate() {
            let page = session(case, &format!("find=x&page={}", index + 1));
            assert_eq!(marks(&page).len(), *expected);
            assert_eq!(page.matches(ACTIVE).count(), usize::from(*expected > 0));
            let words = match expected {
                0 => format!("none on this page, of {count}{more}"),
                _ => format!("{} of {count}{more}", grouped(first)),
            };
            assert_eq!(said(&page), words);
            first += *expected as u64;
        }
    }
    // From a page after them, the match before is the last one.
    let page = session(&logs[7].0, "find=x&page=3");
    let last = format!("{}?find=x&amp;at=10000#match", address(&logs[7].0));
    assert_eq!(neighbours(&page), [Some(&*last), None]);
}

// REQ-SERVE-001: a part is unfolded for its marks, and not for what is no match any more.
#[test]
fn a_part_without_marks_stays_folded() {
    let call = |result: &str| Entry {
        tool: Some(Tool {
            name: None,
            args: None,
            summary: None,
            result: Some(result.to_string()),
            status: Status::Success,
        }),
        ..entry(Kind::Tool)
    };
    let text = |count: usize| Entry {
        text: Some("x".repeat(count)),
        ..entry(Kind::Prompt)
    };
    for (before, open) in [(9_998, 2), (9_999, 1), (10_000, 0), (10_001, 0)] {
        let case = case(Some(vec![text(before), call("x"), call("x")]));
        let page = session(&case, "find=x");
        assert_eq!(page.matches("<details open>").count(), open, "{before}");
        assert_eq!(articles(&page).matches("<details").count(), 2);
    }
}

// REQ-SERVE-001: a character is refused in a search exactly when the page shows an escape for it.
#[test]
fn what_cannot_be_found_is_refused() {
    let is_refused = |c: char| View::parse(&query(&c.to_string())).is_err();
    let is_escaped = |c: char| visible(&c.to_string()).starts_with("\\u{");
    let differs = |c: &char| is_refused(*c) != is_escaped(*c);
    assert_eq!(('\0'..=char::MAX).find(differs), None);
}

/// The matches of a text in each entry, found in another way than the pages find them.
fn expected_marks(case: &Case, find: &str) -> Vec<usize> {
    let needle = visible(find).to_ascii_lowercase();
    let count = |shown: &str| {
        let shown = shown.to_ascii_lowercase();
        let (mut at, mut count) = (0, 0);
        while let Some(rest) = shown.get(at..) {
            if rest.starts_with(&needle) {
                count += 1;
                at += needle.len();
            } else {
                at += rest.chars().next().map_or(1, char::len_utf8);
            }
        }
        count
    };
    let of_entry = |entry: &Entry| {
        let tool = entry.tool.as_ref();
        let summary = tool.and_then(|tool| tool.summary.clone());
        let name = tool.and_then(|tool| tool.name.clone());
        let lines = [entry.id.clone(), name, summary].into_iter().flatten();
        let lines = lines.chain(entry.files.clone());
        let lines = lines.filter(|line| word_for(line).is_none());
        let result = tool.and_then(|tool| tool.result.clone());
        let blocks = [entry.text.clone(), result].into_iter().flatten();
        let args = tool.and_then(|tool| tool.args.as_ref());
        let args = args.map(|args| visible_json(&write(args)));
        let shown = lines.chain(blocks).map(|text| visible(&text)).chain(args);
        shown.map(|text| count(&text)).sum()
    };
    case.entries.iter().flatten().map(of_entry).collect()
}

/// Something to look for in this session: a part of one of its texts, or anything.
fn something(rng: &mut Rng, case: &Case) -> String {
    let texts = case.entries.iter().flatten().flat_map(|entry| {
        let tool = entry.tool.as_ref();
        let result = tool.and_then(|tool| tool.result.as_ref());
        [entry.text.as_ref(), entry.id.as_ref(), result]
    });
    let texts: Vec<&String> = texts.flatten().filter(|text| !text.is_empty()).collect();
    let text = if texts.is_empty() || rng.one_in(4) {
        hostile(rng, 2)
    } else {
        let text = rng.pick(&texts);
        let start = text.floor_char_boundary(rng.below(text.len()));
        let end = text.ceil_char_boundary(start + 1 + rng.below(6));
        text[start..end].to_string()
    };
    let mut text = if text.is_empty() {
        "a".to_string()
    } else {
        text
    };
    // What the page shows an escape for is not taken, and has to be typed as that.
    text = visible(&text).chars().take(200).collect();
    if rng.one_in(2) {
        text.to_ascii_uppercase()
    } else {
        text
    }
}

// REQ-SERVE-001, REQ-NFR-008: whatever the texts are, the marks are the matches, and they change nothing else on the page.
#[test]
fn the_marks_are_the_matches_and_change_nothing_else() {
    let mut pages = Vec::new();
    let mut wanted = Vec::new();
    for seed in 0..1500 {
        let mut rng = Rng::new(seed);
        let mut case = hostile_case(&mut rng, 1 + seed as usize % 8);
        case.entries.get_or_insert_default();
        let find = something(&mut rng, &case);
        let total: usize = expected_marks(&case, &find).iter().sum();
        let page = session(&case, &query(&find));
        let found = marks(&page);
        assert_eq!(found.len(), total, "seed {seed}");
        assert_eq!(
            found.iter().position(|(_, is)| *is),
            (total > 0).then_some(0)
        );
        let is_needle = |text: &str| {
            let text = text.replace("&lt;", "<").replace("&gt;", ">");
            text.replace("&amp;", "&")
                .eq_ignore_ascii_case(&visible(&find))
        };
        assert!(found.iter().all(|(text, _)| is_needle(text)), "seed {seed}");
        let without = articles(&page)
            .replace(ACTIVE, "")
            .replace("<mark>", "")
            .replace("</mark>", "")
            .replace("<details open>", "<details>");
        assert!(without == articles(&session(&case, "")), "seed {seed}");
        wanted.push((find, total));
        pages.push(page);
    }
    // The parser finds as many, and the field with the text.
    for ((find, total), events) in wanted.iter().zip(html_events(&pages)) {
        let count = |start: &str| {
            events
                .iter()
                .filter(|event| event.starts_with(start))
                .count()
        };
        assert_eq!(count("start mark"), *total);
        assert_eq!(count("start input | type=search"), 1);
        assert!(events.iter().any(|event| {
            event.strip_prefix("start input | type=search | name=find | maxlength=200 | value=")
                == Some(&visible(find))
        }));
    }
    let found = wanted.iter().filter(|(_, total)| *total > 0).count();
    assert!(found > 600, "{found}");
}
