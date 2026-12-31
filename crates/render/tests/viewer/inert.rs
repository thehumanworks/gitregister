//! No page holds anything that runs, loads or leads elsewhere, whatever the texts are.

use super::support::{Rng, check_hostile, hostile, visible};
use super::*;

/// The elements of the pages with their attributes; `#` stands for digits, `@` for an address of the viewer, and `*` for
/// a text in the search field.
const STARTS: &[&str] = &[
    "html | lang=en",
    "head",
    "meta | charset=utf-8",
    "meta | name=viewport | content=width=device-width, initial-scale=1",
    "link | rel=stylesheet | href=./-/assets/viewer.css",
    "link | rel=stylesheet | href=../../-/assets/viewer.css",
    "title",
    "body",
    "nav",
    "nav | class=pages",
    "header",
    "header | class=history",
    "header | class=revision",
    "main",
    "footer",
    "h1",
    "h2",
    "h3",
    "section",
    "bdi",
    "dl",
    "div",
    "div | class=bar",
    "div | class=byline",
    "div | class=opening",
    "div | class=reader",
    "div | class=reader summary",
    "dt",
    "dd",
    "ul",
    "li",
    "p",
    "p | class=about",
    "p | class=agent",
    "p | class=counts",
    "p | class=matches",
    "p | class=scope",
    "form | action=@",
    "label",
    "input | type=checkbox | name=kind | value=prompt",
    "input | type=checkbox | name=kind | value=prompt | checked",
    "input | type=checkbox | name=kind | value=tool",
    "input | type=checkbox | name=kind | value=tool | checked",
    "input | type=checkbox | name=kind | value=response",
    "input | type=checkbox | name=kind | value=response | checked",
    "input | type=search | name=find | maxlength=200 | value=*",
    "button",
    "article | class=commit",
    "article | class=prompt | id=e#",
    "article | class=tool | id=e#",
    "article | class=response | id=e#",
    "a | href=@",
    "span",
    "span | class=pending",
    "span | class=success",
    "span | class=failure",
    "span | class=cancelled",
    "span | class=unknown",
    "code",
    "code | dir=auto",
    "pre | dir=auto",
    "mark",
    "mark | class=active | id=match",
    "details",
    "details | open",
    "summary",
];

/// What stands for the value of an attribute that differs from page to page.
fn stand_in(start: &str) -> Option<String> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let field = "input | type=search | name=find | maxlength=200 | value=";
    if let Some(value) = start.strip_prefix(field) {
        // What follows the value would be another attribute. The texts that are looked for here have no such sign.
        return (!value.contains(" | ")).then(|| format!("{field}*"));
    }
    for prefix in ["a | href=", "form | action="] {
        if let Some(address) = start.strip_prefix(prefix) {
            // An address from the root would lead out of the key of the run.
            let below = address.strip_prefix("../../");
            let below = below.or_else(|| address.strip_prefix("./"));
            let is_own = below.is_some_and(|rest| !rest.starts_with(['/', '.']));
            let is_plain = |c: char| c.is_ascii_alphanumeric() || "/-._~%?&=#".contains(c);
            let is_entry = address.strip_prefix("#e").is_some_and(digits);
            let is_ours = is_entry || (is_own && address.chars().all(is_plain));
            return is_ours.then(|| format!("{prefix}@"));
        }
    }
    if let Some((prefix, number)) = start.split_once(" | id=e") {
        return digits(number).then(|| format!("{prefix} | id=e#"));
    }
    Some(start.to_string())
}

/// The first thing that a parser found in a page and that is not one of ours.
pub fn problem(events: &[String]) -> Option<String> {
    let is_time = |start: &str| {
        let value = start.strip_prefix("time | datetime=");
        value.is_some_and(|value| {
            value
                .chars()
                .all(|c| c.is_ascii_digit() || "-:.TZ".contains(c))
        })
    };
    let is_ours = |event: &&String| {
        if event.starts_with("text ")
            || event.starts_with("end ")
            || **event == "declaration doctype html"
        {
            return true;
        }
        let Some(start) = event.strip_prefix("start ") else {
            return false;
        };
        is_time(start) || stand_in(start).is_some_and(|start| STARTS.contains(&start.as_str()))
    };
    events.iter().find(|event| !is_ours(event)).cloned()
}

// REQ-SERVE-003, REQ-NFR-008: whatever the strings of a session are, a parser finds our elements with our attributes, and
// none of them runs, loads or leads elsewhere.
#[test]
fn a_hostile_session_is_inert() {
    check_hostile(1500, |cases| {
        let queries = [
            "",
            "find=a",
            "find=%3C",
            "find=%22&kind=tool",
            "find=%22+autofocus+onfocus=%22x",
            "find=x%22+style=%22x&kind=tool",
            "kind=prompt",
        ];
        let pages: Vec<String> = cases
            .iter()
            .enumerate()
            .map(|(at, case)| session(case, queries[at % queries.len()]))
            .collect();
        let found = html_events(&pages);
        assert_eq!(found.len(), pages.len());
        found.iter().map(|events| problem(events)).collect()
    });
}

// REQ-SERVE-003: the check above finds what it is there for.
#[test]
fn a_page_that_is_not_inert_is_found() {
    let good = session(&prompts(&["x y"]), "find=x");
    assert_eq!(problem(&events(&good)), None);
    for bad in [
        "<script>x</script>",
        "<script src=\"/x\"></script>",
        "<p onclick=\"x\">",
        "<p style=\"x\">",
        "<a href=\"http://evil.example/\">",
        "<a href=\"https://evil.example/\">",
        "<a href=\"//evil.example/\">",
        "<a href=\"javascript:x\">",
        "<a href=\"/\">",
        "<a href=\"/view/session/x\">",
        "<a href=\"../view/session/x\">",
        "<a href=\"../../../view/session/x\">",
        "<a href=\"..//evil.example/\">",
        "<a href=\".//evil.example/\">",
        "<a href=\"view/session/x\">",
        "<form action=\"/view/session/x\">",
        "<img src=\"/x\">",
        "<link rel=\"stylesheet\" href=\"/x\">",
        "<article class=\"prompt\" id=\"ex\">",
        "<details ontoggle=\"x\">",
        "<div class=\"reader\" style=\"x\">",
        "<!-- x -->",
        "<input type=\"search\" name=\"other\" value=\"\">",
        "<input type=\"search\" name=\"find\" maxlength=\"200\" value=\"\" autofocus onfocus=\"x\">",
        "<input type=\"search\" name=\"find\" maxlength=\"200\" value=\"\" style=\"x\">",
        "<input type=\"search\" name=\"find\" maxlength=\"200\" value=\"x\" \">",
    ] {
        let page = good.replace("<main>", &format!("<main>{bad}"));
        assert!(problem(&events(&page)).is_some(), "{bad}");
    }
}

// REQ-SERVE-003, REQ-NFR-008: the bytes of a text that tries everything at once.
#[test]
fn the_bytes_of_a_hostile_text() {
    let text = "<script>alert(1)</script></style></pre><img src=x onerror=\"x\"> & 'q' \0\u{1b}[31m\u{7f}\u{202e}abc\r\n\ttab https://evil.example";
    let shown = "&lt;script&gt;alert(1)&lt;/script&gt;&lt;/style&gt;&lt;/pre&gt;&lt;img src=x onerror=\"x\"&gt; &amp; 'q' \\u{0}\\u{1b}[31m\\u{7f}\\u{202e}abc\n\ttab https://evil.example";
    let mut one = prompts(&[text]);
    one.entries.as_mut().unwrap()[0].id = Some(text.to_string());
    let page = session(&one, "");
    assert!(
        page.contains(&format!("<pre dir=\"auto\">\n{shown}</pre>\n")),
        "{page}"
    );
    assert!(
        page.contains(&format!(", ID <code dir=\"auto\">{shown}</code>"))
            || page.contains(&format!("ID <code dir=\"auto\">{shown}</code>"))
    );
    // Outside these two texts the page has nothing of the kind.
    let rest = page.replace(shown, "");
    for forbidden in [
        "<script",
        " on",
        "style=",
        "http://",
        "https://",
        "//",
        "javascript:",
    ] {
        assert!(!rest.contains(forbidden), "{forbidden}");
    }
    // The same with every text marked, and with the text in the search field.
    let find = "find=%3Cscript%3Ealert(1)%3C/script%3E";
    let found = session(&one, find);
    assert_eq!(found.matches("<mark>").count(), 1);
    assert_eq!(found.matches("<script").count(), 0);
    assert_eq!(problem(&events(&found)), None);
}

// REQ-NFR-008: a text can hold any character, and each is shown.
#[test]
fn a_text_loses_nothing() {
    let mut pages = Vec::new();
    let mut texts = Vec::new();
    for seed in 0..500 {
        let mut text = hostile(&mut Rng::new(seed), 8);
        text.push('.');
        pages.push(session(&prompts(&[&text]), ""));
        texts.push(visible(&text));
    }
    for (events, text) in html_events(&pages).iter().zip(&texts) {
        assert!(events.contains(&format!("text \n{text}")), "{text:?}");
    }
}
