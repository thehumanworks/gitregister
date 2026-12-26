//! That the pages lead to each other, below the key and without holding it: whoever starts at the printed address gets to
//! everything by links and forms alone.

use std::collections::{BTreeMap, VecDeque};

use super::*;
use crate::family::started_by;
use crate::import::EXAMPLE;
use crate::recorded::key;

/// A key with all that means something in an address: the colon that every key has, and dots.
const DOTTED: &str = "my-agent:..run.4";

/// The addresses in a page, as they stand there, with those that its forms lead to.
fn addresses(page: &str) -> Vec<String> {
    let mut all = Vec::new();
    for tag in page.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap();
        for name in ["href", "src"] {
            if let Some(address) = attribute(tag, name) {
                all.push(address);
            }
        }
    }
    for form in page.split("<form ").skip(1) {
        let form = form.split("</form>").next().unwrap();
        let (tag, fields) = form.split_once('>').unwrap();
        let action = attribute(tag, "action").unwrap();
        let action = action.split('#').next().unwrap();
        let mut sent = vec!["find=PICK+UP".to_string()];
        assert!(fields.contains("name=\"find\""), "{fields}");
        for input in fields.split("<input ").skip(1) {
            let input = input.split('>').next().unwrap();
            if attribute(input, "type").as_deref() == Some("checkbox") {
                let name = attribute(input, "name").unwrap();
                sent.push(format!("{name}={}", attribute(input, "value").unwrap()));
            }
        }
        // Each field alone, and all of them.
        all.extend(sent.iter().map(|field| format!("{action}?{field}")));
        all.push(format!("{action}?{}", sent.join("&")));
    }
    all
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let (_, value) = tag.split_once(&format!("{name}=\""))?;
    Some(value.split('"').next().unwrap().replace("&amp;", "&"))
}

/// The path and the query that a browser asks for when a page at `base` has this address (RFC 3986, section 5.2).
fn resolved(base: &str, address: &str) -> String {
    let address = address.split('#').next().unwrap();
    if address.is_empty() {
        return base.to_string();
    }
    let first = address.split(['/', '?']).next().unwrap();
    assert!(!first.contains(':'), "it has a scheme: {address}");
    assert!(!address.starts_with("//"), "it has a host: {address}");
    let base = base.split('?').next().unwrap();
    let (path, query) = match address.split_once('?') {
        Some((path, query)) => (path, format!("?{query}")),
        None => (address, String::new()),
    };
    let whole = match path {
        "" => return format!("{base}{query}"),
        path if path.starts_with('/') => path.to_string(),
        path => format!("{}/{path}", base.rsplit_once('/').unwrap().0),
    };
    let mut segments = Vec::new();
    let mut parts = whole.split('/').skip(1).peekable();
    while let Some(part) = parts.next() {
        let is_last = parts.peek().is_none();
        match part {
            "." | ".." => {
                if part == ".." {
                    segments.pop();
                }
                if is_last {
                    segments.push("");
                }
            }
            part => segments.push(part),
        }
    }
    format!("/{}{query}", segments.join("/"))
}

#[test]
fn an_address_is_resolved_as_a_browser_does() {
    for (base, address, expected) in [
        ("/k/", "./", "/k/"),
        ("/k/?a=/b", "./?all=1", "/k/?all=1"),
        ("/k/", "./view/session/a:b", "/k/view/session/a:b"),
        ("/k/view/session/a:..b", "../../", "/k/"),
        (
            "/k/view/session/x?a",
            "../../view/commit/y#z",
            "/k/view/commit/y",
        ),
        ("/k/view/session/x", "../../../", "/"),
        ("/k/view/session/x", "/view", "/view"),
        ("/k/view/session/x?a", "#e1", "/k/view/session/x?a"),
    ] {
        assert_eq!(resolved(base, address), expected, "{base} {address}");
    }
}

/// Follows every link and every form from a path on. Gives the pages by their paths.
fn crawled(site: &mut Site<'_, impl Machine>, from: &str) -> BTreeMap<String, String> {
    let start = format!("/{DIGITS}/");
    let mut pages = BTreeMap::new();
    let mut next = VecDeque::from([from.to_string()]);
    while let Some(path) = next.pop_front() {
        if pages.contains_key(&path) {
            continue;
        }
        assert!(path.starts_with(&start), "it leads out of the key: {path}");
        // A `Reply` is one that does not hold the key.
        let reply = site.ask(&format!("GET {path} HTTP/1.1\r\nHOST\r\n"));
        assert_eq!(reply.status, 200, "{path}: {}", reply.body);
        if reply.content_type == HTML {
            assert!(!reply.body.contains("<base"), "{path}");
            let found = addresses(&reply.body);
            assert!(!found.is_empty(), "{path}");
            next.extend(found.iter().map(|address| resolved(&path, address)));
        } else {
            assert_eq!(path, format!("{start}-/assets/viewer.css"));
        }
        pages.insert(path, reply.body);
    }
    pages
}

// REQ-SERVE-001, REQ-SERVE-003: from the printed address every page is reached by links and forms, and none of them leads out
// of the key or tells it.
#[test]
fn everything_is_reached_from_the_printed_address() {
    let fixture = Fixture::with_store("sha1");
    // More commits than a page of the list has.
    fixture.commits("long", 51);
    crate::git(&fixture.code, &["symbolic-ref", "HEAD", "refs/heads/long"]);
    fixture.imported(EXAMPLE);
    let dotted = EXAMPLE.replace("run_42", "..run.4");
    fixture.imported(&dotted);
    let sub = "my-agent:sub";
    fixture.imported(&started_by(DOTTED, sub, "PICK UP this", 1));
    for session in ["my-agent:run_42", DOTTED, sub] {
        fixture.ok(&["link", "HEAD", session]);
    }
    let mut machine = real(&fixture.code);
    let mut site = Site::new(&mut machine);
    let address = site.key.address(site.port);
    let origin = format!("http://127.0.0.1:{}", site.port);
    let first = address.strip_prefix(&origin).unwrap();
    let pages = crawled(&mut site, first);

    let id = |session: &str| key(session).id().as_str().to_string();
    let (head, last) = (fixture.id("HEAD"), fixture.id("HEAD~49"));
    for rest in [
        String::new(),
        "-/assets/viewer.css".to_string(),
        "?all=1".to_string(),
        format!("?after={last}&all=1"),
        format!("view/commit/{head}"),
        format!("view/commit/{}", fixture.id("HEAD~50")),
        format!("view/session/{}", id("my-agent:run_42")),
        format!("view/session/{}", id(DOTTED)),
        format!("view/session/{}", id(sub)),
        format!("view/session/{}?kind=tool", id(DOTTED)),
        format!("view/session/{}?find=PICK+UP", id(DOTTED)),
    ] {
        assert!(pages.contains_key(&format!("{first}{rest}")), "{rest}");
    }
    // The same from a page that was opened by the key of its session.
    let by_key = format!("{first}view/session/{DOTTED}");
    let from_there = crawled(&mut site, &by_key);
    assert_eq!(from_there.len(), pages.len() + 1);
    assert_eq!(
        from_there[&by_key],
        pages[&format!("{first}view/session/{}", id(DOTTED))]
    );
}

// REQ-SERVE-003: what is refused or not found does not tell the key either. That is seen by `Reply`.
#[test]
fn no_error_tells_the_key() {
    let fixture = Fixture::with_store("sha1");
    let mut machine = real(&fixture.code);
    let mut site = Site::new(&mut machine);
    for (path, status) in [
        (format!("/{DIGITS}"), 404),
        (format!("/{DIGITS}/{DIGITS}"), 404),
        (format!("/{DIGITS}/?rev={DIGITS}"), 404),
        (format!("/{DIGITS}/?find={DIGITS}"), 200),
        (format!("/{DIGITS}/?after={DIGITS}"), 400),
        (format!("/{DIGITS}/view/session/codex:{DIGITS}"), 404),
        (format!("/{DIGITS}/view/session/a:b?kind={DIGITS}"), 400),
        (format!("/x{DIGITS}/"), 401),
    ] {
        let reply = site.ask(&format!("GET {path} HTTP/1.1\r\nHOST\r\n"));
        assert_eq!(reply.status, status, "{path}");
    }
    real(&fixture.code).remove_register().unwrap();
    assert_eq!(site.get("/").status, 503);
    assert_eq!(site.get("/agent_sessions/codex:a").status, 503);
}
