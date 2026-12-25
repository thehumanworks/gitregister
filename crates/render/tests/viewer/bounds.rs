//! How large a page of a log can be.

use register_adapters::{Status, Tool};
use register_core::json::Json;
use register_render::Kinds;

use super::support::{grouped, visible};
use super::*;

const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;

fn session_key(case: &Case) -> &str {
    case.manifest.body().session().as_str()
}

/// What stands below an entry that is cut.
fn cut_line(case: &Case, bytes: usize) -> String {
    let left_out = match bytes {
        1 => "1 byte of this entry is left out, and a search does not look at it.".to_string(),
        more => format!(
            "{} bytes of this entry are left out, and a search does not look at them.",
            grouped(more as u64)
        ),
    };
    format!(
        "</article>\n<p class=\"about\">{left_out} To print all of it, run <code>git register transcript {}</code>.</p>\n",
        session_key(case)
    )
}

/// How many entries each page of a log has, when its prompts have texts of these lengths.
fn entries_of_pages(lengths: &[usize]) -> Vec<usize> {
    let texts: Vec<String> = lengths.iter().map(|length| "x".repeat(*length)).collect();
    let case = prompts(&texts.iter().map(String::as_str).collect::<Vec<_>>());
    let mut next = 1;
    let mut pages = Vec::new();
    loop {
        let page = session(&case, &format!("page={}", pages.len() + 1));
        let shown = numbers(&page);
        // The pages have every entry once and in order.
        assert!(shown.iter().copied().eq(next..next + shown.len()));
        next += shown.len();
        pages.push(shown.len());
        if next > lengths.len() {
            assert!(!page.contains("Page after"));
            return pages;
        }
        assert!(page.contains("Page after"));
        assert!(!shown.is_empty());
    }
}

// REQ-SERVE-001, REQ-NFR-008: 200 entries or 2 MiB of text, whichever is reached first.
#[test]
fn a_page_is_full_with_2_mib_of_text() {
    let cases: [(&[usize], &[usize]); 8] = [
        (&[MIB, MIB], &[2]),
        (&[MIB, MIB, 1], &[2, 1]),
        (&[MIB, MIB, 0], &[3]),
        (&[MIB, MIB - 1, 1], &[3]),
        (&[MIB, MIB - 1, 2], &[2, 1]),
        (&[1, MIB, MIB, MIB, 1], &[2, 2, 1]),
        // Only what is shown of an entry counts.
        (&[3 * MIB, 3 * MIB, 1], &[2, 1]),
        (&[2 * MIB], &[1]),
    ];
    for (lengths, expected) in cases {
        assert_eq!(entries_of_pages(lengths), expected, "{lengths:?}");
    }
    // The number of entries is reached first, and then the bytes begin again.
    let mut lengths = vec![1; 200];
    lengths.extend([MIB, MIB, 1]);
    assert_eq!(entries_of_pages(&lengths), [200, 2, 1]);
}

// REQ-SERVE-001: the search, the count, `at` and the links follow the pages, whatever ends them.
#[test]
fn the_search_follows_pages_that_the_bytes_end() {
    let text = format!("needle {}", "-".repeat(100 * KIB - 7));
    let case = prompts(&vec![&*text; 300]);
    // 20 texts of 100 KiB are less than 2 MiB, and 21 are more.
    for (query, page_number, first, last) in [
        ("", 1, 1, 20),
        ("find=needle", 1, 1, 20),
        ("find=needle&at=20", 1, 1, 20),
        ("find=needle&at=21", 2, 21, 40),
        ("find=needle&at=300", 15, 281, 300),
        ("find=needle&page=3", 3, 41, 60),
        ("page=99", 15, 281, 300),
    ] {
        let page = session(&case, query);
        assert!(numbers(&page).into_iter().eq(first..=last), "{query}");
        let place =
            format!("<span>Page {page_number} of 15: entries {first} to {last} of 300</span>");
        assert_eq!(page.matches(&place).count(), 2, "{query}");
        assert!(page.len() < 3 * MIB);
        assert!(!page.contains("left out"));
    }
    let page = session(&case, "find=needle&at=21");
    assert!(page.contains(">Match before</a> 21 of 300 <a "));
    let active = page.split_once(" id=\"match\"").unwrap().0;
    assert_eq!(numbers(active), [21]);
    // Of the kinds, only those that are shown fill a page.
    let mut mixed = case.entries.clone().unwrap();
    for one in mixed.iter_mut().step_by(2) {
        one.kind = Kind::Response;
    }
    let mixed = support::case(Some(mixed));
    let page = session(&mixed, "kind=prompt&page=2");
    assert!(numbers(&page).into_iter().eq((42..=80).step_by(2)));
}

// REQ-SERVE-001, REQ-NFR-008, REQ-NFR-009: at most 1 MiB of an entry is shown, cut at a character, and the page says so.
#[test]
fn a_long_entry_is_cut_at_a_character() {
    let cases = [
        // What follows so many letters, what is shown of it, how many bytes are left out.
        (MIB, "", "", 0),
        (MIB - 1, "y", "y", 0),
        (MIB, "y", "", 1),
        (MIB - 1, "yz", "y", 1),
        (MIB - 2, "\u{e9}", "\u{e9}", 0),
        (MIB - 1, "\u{e9}", "", 2),
        (MIB - 1, "\u{1f600}!", "", 5),
        (MIB - 3, "\u{1f600}!", "", 5),
        (MIB - 4, "\u{1f600}!", "\u{1f600}", 1),
        // What a character is written as is never cut.
        (MIB - 1, "<<", "&lt;", 1),
        (MIB - 1, "\0\0", "\\u{0}", 1),
        (MIB - 2, "\u{202e}", "", 3),
        (MIB - 3, "\u{202e}\u{202e}", "\\u{202e}", 3),
        (MIB, "yz".repeat(2 * MIB).leak(), "", 4 * MIB),
    ];
    for (count, end, shown, left_out) in cases {
        let case = prompts(&[&("x".repeat(count) + end), "next"]);
        let page = session(&case, "");
        let (_, text) = page.split_once("<pre dir=\"auto\">\n").unwrap();
        let (text, after) = text.split_once("</pre>\n").unwrap();
        assert!(text == "x".repeat(count) + shown, "{count} {left_out}");
        if left_out == 0 {
            assert!(after.starts_with("</article>\n<article "), "{count}");
            assert!(!page.contains("left out"));
        } else {
            let expected = cut_line(&case, left_out) + "<article ";
            assert!(after.starts_with(&expected), "{count}: {}", &after[..300]);
        }
        // The page that is written to a file has all of it.
        let whole = case.html(Kinds::ALL);
        assert!(whole.contains(&format!(
            "{}{}",
            "x".repeat(count),
            visible(end).replace('<', "&lt;")
        )));
        assert!(!whole.contains("left out"));
    }
}

// REQ-SERVE-001, REQ-NFR-009: a search finds what is shown, and says that it did not look at the rest.
#[test]
fn a_search_does_not_look_at_what_is_left_out() {
    let filler = "-".repeat(MIB);
    let long = format!("needle{filler}{filler}needle{filler}{filler}{filler}");
    let cut = |case: &Case| session(case, "find=needle");
    let one = prompts(&[&long]);
    let page = cut(&one);
    assert_eq!(page.matches("<mark").count(), 1);
    assert!(page.contains("<p class=\"matches\">1 of 1 (1 entry is cut, and what is left out of it was not searched)</p>"));
    assert!(page.contains(&cut_line(&one, long.len() - MIB)));

    // Those on other pages count too, for a search that finds nothing says it as well.
    let three = prompts(&[&long[6..], &long[6..], "short", &long[6..]]);
    assert!(cut(&three).contains("<p class=\"matches\">no match (3 entries are cut, and what is left out of them was not searched)</p>"));
    // Of a kind that is not shown nothing is said.
    let page = session(&three, "find=needle&kind=tool");
    assert!(page.contains("<p class=\"matches\">no match</p>"));

    // A match that the cut divides is none.
    let divided = format!("{}needle", "-".repeat(MIB - 3));
    assert!(cut(&prompts(&[&divided])).contains("no match (1 entry is cut"));
    let whole = format!("{}needle", "-".repeat(MIB - 6));
    assert!(cut(&prompts(&[&whole])).contains("<p class=\"matches\">1 of 1</p>"));
}

fn call(name: &str, args: Option<Json>, summary: Option<&str>, result: Option<String>) -> Entry {
    let mut call = entry(Kind::Tool);
    call.tool = Some(Tool {
        name: Some(name.to_string()),
        args,
        summary: summary.map(str::to_string),
        result,
        status: Status::Success,
    });
    call
}

// REQ-SERVE-001, REQ-NFR-008: the parts of an entry share its 1 MiB, and one that is left out whole is not shown as empty.
#[test]
fn the_parts_of_an_entry_share_the_room() {
    let args = || Some(support::parse_json(r#"["arg"]"#));
    let page_of = |entry: Entry| {
        let case = case(Some(vec![entry]));
        (session(&case, ""), case)
    };

    // The name and the summary with 4 bytes each, the ID with 2, a path with 1, and the arguments with 7.
    let mut whole = call("name", args(), Some("said"), None);
    whole.id = Some("id".to_string());
    whole.files = vec!["p".to_string()];
    let used = 4 + 4 + 2 + 7 + 1 + 40;
    let mut fits = whole.clone();
    fits.tool.as_mut().unwrap().result = Some("x".repeat(MIB - used));
    let (page, _) = page_of(fits);
    assert!(!page.contains("left out"));
    let mut long = whole.clone();
    long.tool.as_mut().unwrap().result = Some("x".repeat(MIB - used + 1));
    let (page, case) = page_of(long);
    assert!(page.contains(&cut_line(&case, 1)));
    for part in ["name", "said", "id", "p", "[\"arg\"]"] {
        assert!(
            page.contains(&format!("\">{part}</code>"))
                || page.contains(&format!("\n{part}</pre>")),
            "{part}"
        );
    }

    // The text comes first. Nothing is left for the others, which are not there.
    let mut full = whole.clone();
    full.text = Some("x".repeat(MIB));
    full.tool.as_mut().unwrap().result = Some(String::new());
    let (page, case) = page_of(full);
    // A path that is left out counts with its line end.
    assert!(
        page.contains(&cut_line(&case, 4 + 4 + 2 + 7 + 2)),
        "{}",
        &page[page.len() - 600..]
    );
    for absent in [">name<", ">said<", ">Files written", ">Arguments<"] {
        assert!(!page.contains(absent), "{absent}");
    }
    assert!(page.contains("</span>, line 2</p>"));
    // A result that is empty is still that.
    assert!(page.contains("<summary>Result</summary>\n<p>(empty)</p>"));
}

// REQ-NFR-008: a list of paths cannot make a page large with its markup, and no path is shown in part.
#[test]
fn a_long_list_of_paths_is_cut_between_two() {
    let mut many = entry(Kind::Tool);
    many.files = vec!["ab".to_string(); 100_000];
    let case = case(Some(vec![many]));
    let page = session(&case, "");
    // Each takes 2 bytes and 40 for its markup.
    let shown = MIB / 42;
    assert_eq!(
        page.matches("<li><code dir=\"auto\">ab</code></li>\n")
            .count(),
        shown
    );
    assert!(page.contains(&cut_line(&case, 3 * (100_000 - shown))));
    assert!(page.len() < 2 * MIB);

    let mut empty = entry(Kind::Tool);
    empty.files = vec![String::new(); 100_000];
    let page = session(&support::case(Some(vec![empty])), "");
    assert_eq!(page.matches("<li>(empty)</li>").count(), MIB / 40);
}

// REQ-NFR-008: arguments are shown as JSON, and none of its escapes is cut.
#[test]
fn arguments_are_not_cut_within_an_escape() {
    // How each is written, and how many bytes that takes at least before it can be cut.
    for (text, units) in [
        ("\u{202e}", &["\\u202e"][..]),
        ("\u{e0041}", &["\\udb40\\udc41"]),
        ("\"", &["\\\""]),
        ("\\", &["\\\\"]),
        ("\\u202e", &["\\\\", "u", "2", "0", "2", "e"]),
        ("\u{1f600}", &["\u{1f600}"]),
        ("a\u{e9}", &["a", "\u{e9}"]),
    ] {
        let whole = units.concat();
        for room in 0..=whole.len() + 1 {
            // One bracket, one quote, and the letters stand before it.
            let letters = MIB - 2 - room;
            let args = Json::Array(vec![Json::String("x".repeat(letters) + text)]);
            let case = case(Some(vec![Entry {
                files: Vec::new(),
                ..call("", Some(args), None, None)
            }]));
            let page = session(&case, "");
            let (_, rest) = page.split_once("[\"xx").unwrap();
            let shown = rest.split_once("</pre>").unwrap().0.trim_start_matches('x');
            let mut expected = String::new();
            for unit in units.iter().chain(&["\"", "]"]) {
                if expected.len() + unit.len() > room {
                    break;
                }
                expected.push_str(unit);
            }
            assert_eq!(shown, expected, "{text:?} {room}");
            let left_out = whole.len() + 2 - expected.len();
            assert!(page.contains(&cut_line(&case, left_out)), "{text:?} {room}");
        }
    }
}
