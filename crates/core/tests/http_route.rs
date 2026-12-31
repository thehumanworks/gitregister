//! What a request asks for, and which requests are refused (ARCHITECTURE section 5.12).

mod support;

use std::num::NonZeroUsize;

use register_core::http::{
    COMMITS_A_PAGE, List, Methods, OPEN_THE_ADDRESS, PATHS, Place, Refusal, Request, Route,
    SessionName, Status, View,
};
use register_core::ids::{CommitId, SessionId, SessionKey};
use support::{Rng, check};

const PORT: u16 = 7788;
const KEY: &str = "0123456789abcdef0123456789abcdef";
const SHA1: &str = "3f786850e387550fdab836ed7e6dc881de23001b";
const SHA256: &str = "89e6c98d92887913cadf06b2adb97f26cde4849b89e6c98d92887913cadf06b2";

fn route(request: &Request<'_>, port: u16) -> Result<Route, Refusal> {
    register_core::http::route(request, port, |given| given == KEY)
}

/// The address of a page, below the key.
fn page(rest: &str) -> String {
    format!("/{KEY}{rest}")
}

/// A request with the key in its header, which counts at the endpoints alone.
fn get(target: &str) -> Request<'_> {
    asking("GET", target)
}

fn asking<'a>(method: &'a str, target: &'a str) -> Request<'a> {
    Request {
        method,
        target,
        host: Some("127.0.0.1:7788"),
        origin: None,
        sec_fetch_site: None,
        authorization: Some("Bearer 0123456789abcdef0123456789abcdef"),
        json: false,
        mirrors: Default::default(),
        content_length: None,
        body: b"",
    }
}

fn code(request: &Request<'_>) -> Option<u16> {
    let refusal = route(request, PORT).err()?;
    Some(refusal.status().code())
}

fn view(query: &str) -> View {
    View::parse(query).unwrap()
}

fn list(query: &str) -> List {
    List::parse(query).unwrap()
}

/// Every row of the table with a request for it.
fn rows() -> Vec<(&'static str, String, Route)> {
    let commit = |id| CommitId::new(id).unwrap();
    let id = SessionName::Id(SessionId::new(SHA256).unwrap());
    let key = SessionName::Key(SessionKey::new("claude-code:run_42.a").unwrap());
    let session = |name: &SessionName, query| Route::Session {
        name: name.clone(),
        view: view(query),
    };
    vec![
        ("GET", page("/"), Route::Commits(List::default())),
        (
            "GET",
            page(&format!("/?rev=main&after={SHA1}&all=1")),
            Route::Commits(list(&format!("rev=main&after={SHA1}&all=1"))),
        ),
        (
            "GET",
            page(&format!("/view/commit/{SHA1}")),
            Route::Commit(commit(SHA1)),
        ),
        (
            "GET",
            page(&format!("/view/commit/{SHA256}?find=x")),
            Route::Commit(commit(SHA256)),
        ),
        (
            "GET",
            page(&format!("/view/session/{SHA256}")),
            session(&id, ""),
        ),
        (
            "GET",
            page("/view/session/claude-code:run_42.a?kind=tool&find=x&at=2"),
            session(&key, "kind=tool&find=x&at=2"),
        ),
        (
            "GET",
            page("/view/session/claude-code%3Arun%5f42.a"),
            session(&key, ""),
        ),
        ("GET", page("/-/assets/viewer.css"), Route::StyleSheet),
        (
            "POST",
            "/commits/sessions/lookup".into(),
            Route::Lookup { most: 500 },
        ),
        (
            "GET",
            format!("/commits/{SHA1}"),
            Route::CommitSessions(commit(SHA1)),
        ),
        (
            "GET",
            format!("/agent_sessions/{SHA256}"),
            Route::AgentSession(id),
        ),
        (
            "GET",
            "/agent_sessions/claude-code:run_42.a".into(),
            Route::AgentSession(key),
        ),
        ("GET", "/-/liveness".into(), Route::Liveness),
        ("GET", "/-/readiness".into(), Route::Readiness),
    ]
}

// REQ-SERVE-001, REQ-SERVE-003
#[test]
fn every_row_of_the_table_is_a_route() {
    for (method, target, expected) in rows() {
        assert!(
            route(&asking(method, &target), PORT) == Ok(expected.clone()),
            "{target}"
        );
        if method == "GET" {
            // The head of an answer can be asked for alone.
            assert!(route(&asking("HEAD", &target), PORT) == Ok(expected));
        }
    }
    assert_eq!(COMMITS_A_PAGE, 50);
    // Each path of the table is among them, below the key or at the root as its place says.
    for path in &PATHS {
        let start = format!("/{}", path.words.join("/"));
        let start = match path.place {
            Place::BelowKey => page(&start),
            Place::Endpoint | Place::Probe => start,
        };
        let is_it = |target: &str| {
            let target = target.split('?').next().unwrap();
            match path.has_name {
                true => target.rsplit_once('/').unwrap().0 == start,
                false => target == start,
            }
        };
        assert!(rows().iter().any(|(_, target, _)| is_it(target)), "{start}");
    }
}

type Change = fn(&mut Request<'static>);

// REQ-SERVE-003: each refusal alone, on every route, and those of the two names before the path and the method are looked at.
#[test]
fn a_request_from_elsewhere_is_refused() {
    let hosts = [
        None,
        Some(""),
        Some("127.0.0.1"),
        Some("localhost"),
        Some("127.0.0.1:"),
        Some("127.0.0.1:7789"),
        Some("127.0.0.1:77880"),
        Some("127.0.0.1:07788"),
        Some("localhost:80"),
        Some("evil.example"),
        Some("evil.example:7788"),
        Some("localhost.evil.example:7788"),
        Some("evil.localhost:7788"),
        Some("user@localhost:7788"),
        Some("user:x@127.0.0.1:7788"),
        Some("LOCALHOST:7788"),
        Some("localhost.:7788"),
        Some("127.0.0.1.:7788"),
        Some("127.1:7788"),
        Some("0.0.0.0:7788"),
        Some("[::1]:7788"),
        Some("http://localhost:7788"),
        Some("localhost:7788, localhost:7788"),
        Some("localhost:7788/"),
    ];
    let origins = [
        "",
        "null",
        "http://127.0.0.1",
        "http://127.0.0.1:7789",
        "https://127.0.0.1:7788",
        "http://evil.example",
        "http://evil.example:7788",
        "http://localhost:7788/",
        "http://localhost:7788.evil.example",
        "http://user@localhost:7788",
        "HTTP://localhost:7788",
        "localhost:7788",
        "http://localhost:7788 http://evil.example",
    ];
    let sites = ["", "cross-site", "same-site", "None", "same-origin, none"];
    let others = [
        ("GET", "/nothing".to_string()),
        ("PUT", "/".to_string()),
        ("GET", page("/nothing")),
        ("PUT", page("/")),
    ];
    let targets = rows()
        .into_iter()
        .map(|(method, target, _)| (method, target));
    for (method, target) in targets.chain(others) {
        let good = asking(method, &target);
        for host in hosts {
            let refusal = route(&Request { host, ..good }, PORT).err();
            assert!(refusal == Some(Refusal::Host), "{target} {host:?}");
        }
        for origin in origins {
            let origin = Some(origin);
            let refusal = route(&Request { origin, ..good }, PORT).err();
            assert!(refusal == Some(Refusal::Origin), "{target} {origin:?}");
        }
        for site in sites {
            let sec_fetch_site = Some(site);
            let request = Request {
                sec_fetch_site,
                ..good
            };
            let refusal = route(&request, PORT).err();
            // Below the key it changes nothing, because whoever asks has the key, and without the key nothing is judged.
            let refusal_of_good = route(&good, PORT).err();
            let expected = match (target.starts_with(&page("/")), &refusal_of_good) {
                (true, _) | (false, Some(_)) => refusal_of_good,
                (false, None) => Some(Refusal::FetchSite),
            };
            assert!(refusal == expected, "{target} {site:?}");
        }
    }
    for refusal in [Refusal::Host, Refusal::Origin, Refusal::FetchSite] {
        assert_eq!(refusal.status(), Status::Forbidden);
    }
}

fn asked(method: &str, target: &str, authorization: Option<&str>) -> Result<Route, Refusal> {
    let request = Request {
        authorization,
        ..asking(method, target)
    };
    route(&request, PORT)
}

// REQ-SERVE-003: the key has one place for each path: before a page, and in the header of an endpoint. Without it there, what
// is answered is the same whatever is asked for. The two probes alone need none.
#[test]
fn the_key_has_one_place_for_each_path() {
    for (method, target, expected) in rows() {
        let is_open = matches!(expected, Route::Liveness | Route::Readiness);
        let is_page = target.starts_with(&page("/"));
        let alone = asked(method, &target, None);
        assert_eq!(alone.is_ok(), is_open || is_page, "{target}");
        for refused in [
            target.replacen(KEY, "", 1),
            target.replacen(&format!("/{KEY}"), "", 1),
            target.replacen(KEY, &KEY[1..], 1),
            target.replacen(KEY, &format!("%30{}", &KEY[1..]), 1),
            target.replacen(KEY, &format!("{KEY}%2F"), 1),
        ] {
            if is_page {
                let bearer = format!("Bearer {KEY}");
                for authorization in [None, Some(bearer.as_str())] {
                    let found = asked(method, &refused, authorization);
                    // A program with the key is told that its path is wrong, and not that its key is.
                    let expected = match authorization {
                        Some(_) => Refusal::Path,
                        None => Refusal::NoKey,
                    };
                    assert_eq!(found, Err(expected), "{refused}");
                }
            }
        }
        if !is_page {
            // Below the key there are only the pages.
            assert_eq!(
                asked(method, &page(&target), None),
                Err(Refusal::Path),
                "{target}"
            );
        }
        for (value, has_key) in [
            (format!("Bearer {KEY}"), true),
            (format!("bearer   {KEY}"), true),
            (KEY.to_string(), false),
            (format!("Basic {KEY}"), false),
            (format!("Bearer{KEY}"), false),
            (format!("Bearer {KEY} {KEY}"), false),
            (format!("Bearer {}", &KEY[1..]), false),
            ("Bearer ".to_string(), false),
            ("Bearer".to_string(), false),
            (String::new(), false),
        ] {
            let found = asked(method, &target, Some(&value));
            if is_page || is_open || has_key {
                assert!(found == Ok(expected.clone()), "{target} {value}");
            } else {
                assert_eq!(found, Err(Refusal::NoKey), "{target} {value}");
            }
        }
    }
    // The key alone is no page, because the links of one would lead to a place without it.
    for target in [format!("/{KEY}"), format!("/{KEY}?all=1")] {
        assert_eq!(route(&get(&target), PORT), Err(Refusal::Path), "{target}");
    }
}

// REQ-SERVE-003
#[test]
fn a_request_from_here_is_answered() {
    let changes: [Change; 6] = [
        |request| request.host = Some("localhost:7788"),
        |request| request.origin = Some("http://127.0.0.1:7788"),
        |request| request.origin = Some("http://localhost:7788"),
        |request| request.sec_fetch_site = Some("same-origin"),
        |request| request.sec_fetch_site = Some("none"),
        |request| {
            request.host = Some("localhost:7788");
            request.origin = Some("http://localhost:7788");
            request.sec_fetch_site = Some("same-origin");
        },
    ];
    for change in changes {
        let mut request = get("/commits/3f786850e387550fdab836ed7e6dc881de23001b");
        change(&mut request);
        assert_eq!(code(&request), None);
    }
    let first = page("/");
    let on_port_1 = Request {
        host: Some("localhost:1"),
        origin: Some("http://localhost:1"),
        ..get(&first)
    };
    assert!(route(&on_port_1, 1).is_ok());
}

const OTHER_METHODS: [&str; 9] = [
    "PUT", "DELETE", "PATCH", "OPTIONS", "TRACE", "CONNECT", "get", "GETS", "post",
];

// REQ-SERVE-003: no method but GET and HEAD, and POST for the lookup alone. The refusal says which methods the path has.
#[test]
fn other_methods_are_refused() {
    let mut targets: Vec<String> = rows().into_iter().map(|(_, target, _)| target).collect();
    // The method is looked at before what the query says.
    targets.extend(["/?all=x", "/view/session/a:b?at=0", "/?after=x"].map(page));
    for target in &targets {
        let (methods, wrong) = if target == "/commits/sessions/lookup" {
            (Methods::Lookup, &["GET", "HEAD"][..])
        } else {
            (Methods::Read, &["POST"][..])
        };
        for method in OTHER_METHODS.iter().chain(wrong) {
            let refusal = route(&asking(method, target), PORT).err();
            assert_eq!(refusal, Some(Refusal::Method(methods)), "{method} {target}");
            // Who asks counts before the method, where it counts.
            let from_elsewhere = Request {
                sec_fetch_site: Some("cross-site"),
                ..asking(method, target)
            };
            let expected = match target.starts_with(&page("/")) {
                true => Refusal::Method(methods),
                false => Refusal::FetchSite,
            };
            let refusal = route(&from_elsewhere, PORT).err();
            assert_eq!(refusal, Some(expected), "{method} {target}");
        }
    }
    for methods in [Methods::Read, Methods::Lookup] {
        let status = Refusal::Method(methods).status();
        assert_eq!(status, Status::MethodNotAllowed(methods));
        assert_eq!(status.code(), 405);
    }
}

// REQ-SERVE-003: a browser leaves the port out when it is 80, and only then does a name alone count.
#[test]
fn on_port_80_the_names_count_without_a_port() {
    let first = page("/");
    let names = ["127.0.0.1", "localhost", "127.0.0.1:80", "localhost:80"];
    for (port, is_open) in [
        (80, true),
        (8080, false),
        (443, false),
        (PORT, false),
        (0, false),
    ] {
        for name in names {
            let origin = format!("http://{name}");
            let from_name = Request {
                host: Some(name),
                ..get(&first)
            };
            let here = format!("localhost:{port}");
            let from_origin = Request {
                host: Some(&here),
                origin: Some(&origin),
                ..get(&first)
            };
            let refusals = [from_name, from_origin].map(|request| route(&request, port).err());
            let expected = if is_open {
                [None, None]
            } else {
                [Some(Refusal::Host), Some(Refusal::Origin)]
            };
            assert_eq!(refusals, expected, "{name} {port}");
        }
    }
    for host in [
        "",
        "evil.example",
        "LOCALHOST",
        "localhost:",
        "localhost:8",
        "localhost:080",
    ] {
        let origin = format!("http://{host}");
        let named = Request {
            host: Some(host),
            ..get(&first)
        };
        assert_eq!(route(&named, 80).err(), Some(Refusal::Host), "{host}");
        let named = Request {
            host: Some("localhost"),
            origin: Some(&origin),
            ..get(&first)
        };
        assert_eq!(route(&named, 80).err(), Some(Refusal::Origin), "{host}");
    }
    let secure = Request {
        host: Some("localhost"),
        origin: Some("https://localhost"),
        ..get(&first)
    };
    assert_eq!(route(&secure, 80).err(), Some(Refusal::Origin));
}

// REQ-SERVE-003, REQ-NFR-008
#[test]
fn a_path_that_is_not_in_the_table_is_not_found() {
    let short = &SHA1[1..];
    let long = format!("{SHA1}0");
    let capitals = SHA1.to_uppercase();
    let paths = [
        "*".to_string(),
        "http://127.0.0.1:7788/".to_string(),
        "127.0.0.1:7788".to_string(),
        "/x?all=1".to_string(),
        "nothing".to_string(),
        "//".to_string(),
        "/index.html".to_string(),
        "/view".to_string(),
        "/view/".to_string(),
        "/View/commit/".to_string() + SHA1,
        "/view/commit".to_string(),
        "/view/commit/".to_string(),
        format!("/view/commit/{short}"),
        format!("/view/commit/{long}"),
        format!("/view/commit/{capitals}"),
        format!("/view/commit/{SHA1}/"),
        format!("/view/commit//{SHA1}"),
        format!("//view/commit/{SHA1}"),
        format!("/view//commit/{SHA1}"),
        format!("/view/commit/{SHA1}#x"),
        format!("/view/commit/{SHA1}%00"),
        format!("/view/commit/{SHA1}%0a"),
        format!("/view/commit/{SHA1}+"),
        format!("/view/commit%2F{SHA1}"),
        format!("/view%2fcommit/{SHA1}"),
        format!("/view/commit/../commit/{SHA1}"),
        format!("/view/commit/%2e%2e/{SHA1}"),
        "/../etc/passwd".to_string(),
        "/..".to_string(),
        "/.".to_string(),
        "/%2e%2e/%2e%2e/etc/passwd".to_string(),
        "/-/assets/../assets/viewer.css".to_string(),
        "/-/assets/viewer.css/".to_string(),
        "/-/assets/page.css".to_string(),
        "/-/assets".to_string(),
        "/view/session/".to_string(),
        "/view/session/claude-code".to_string(),
        "/view/session/claude-code:".to_string(),
        "/view/session/Claude:x".to_string(),
        "/view/session/claude-code:a%2Fb".to_string(),
        "/view/session/claude-code:a%00".to_string(),
        "/view/session/claude-code:a%7f".to_string(),
        "/view/session/claude-code:a%20b".to_string(),
        "/view/session/claude-code:a+b".to_string(),
        // It is decoded once.
        "/view/session/claude-code%253Ax".to_string(),
        "/view/session/claude-code:x%".to_string(),
        "/view/session/claude-code:x%4".to_string(),
        "/view/session/claude-code:x%zz".to_string(),
        "/view/session/claude-code:x%+1".to_string(),
        "/view/session/claude-code:x%ff".to_string(),
        format!("/view/session/{}", &SHA256[..8]),
        format!("/view/session/{SHA1}"),
        format!("/view/session/claude-code:{}", "x".repeat(129)),
        "/agent_sessions".to_string(),
        "/agent_sessions/".to_string(),
        format!("/agent_sessions/{SHA1}"),
        "/commits".to_string(),
        "/commits/".to_string(),
        "/commits/sessions".to_string(),
        "/commits/sessions/lookup/".to_string(),
        format!("/commits/{short}"),
        format!("/commits/{SHA1}/sessions"),
        "/-/".to_string(),
        "/-/metrics".to_string(),
        "/metrics".to_string(),
        "/blobs/x".to_string(),
        "/-/liveness/".to_string(),
        "/-/Liveness".to_string(),
        "/view/session/nothing?kind=wrong".to_string(),
    ];
    // Whatever the method is.
    for method in OTHER_METHODS.iter().chain(&["GET", "HEAD", "POST"]) {
        for path in &paths {
            // Also when a page of another site asks: there is nothing that it could be kept from.
            for sec_fetch_site in [None, Some("cross-site")] {
                let asks = Request {
                    sec_fetch_site,
                    ..asking(method, path)
                };
                let refusal = route(&asks, PORT).err();
                assert!(refusal == Some(Refusal::Path), "{method} {path}");
                let without_key = Request {
                    authorization: None,
                    ..asks
                };
                let refusal = route(&without_key, PORT).err();
                assert!(refusal == Some(Refusal::NoKey), "{method} {path}");
            }
            if path.starts_with('/') {
                let refusal = route(&asking(method, &page(path)), PORT).err();
                assert!(refusal == Some(Refusal::Path), "{method} {path}");
            }
        }
    }
    assert_eq!(Refusal::Path.status(), Status::NotFound);
}

fn number(number: usize) -> Option<NonZeroUsize> {
    NonZeroUsize::new(number)
}

// REQ-SERVE-001
#[test]
fn the_view_of_a_session_comes_from_the_query() {
    let none: [&str; 0] = [];
    assert!(view("") == View::default());
    let nothing = View::default();
    assert_eq!(nothing.kinds(), none);
    assert_eq!(
        (nothing.find(), nothing.at(), nothing.page()),
        (None, None, None)
    );

    let all = view("kind=tool&find=a+b%2B%26%3d%c3%a9%25&at=12&page=007");
    assert_eq!(all.kinds(), ["tool"]);
    assert_eq!(all.find(), Some("a b+&=\u{e9}%"));
    assert_eq!((all.at(), all.page()), (number(12), number(7)));

    let kinds = [
        ("kind=tool&kind=prompt&kind=tool", vec!["prompt", "tool"]),
        ("kind=response", vec!["response"]),
        // All of them is what nothing is.
        ("kind=response&kind=tool&kind=prompt", vec![]),
        ("kind=", vec![]),
        ("kind", vec![]),
    ];
    for (query, expected) in kinds {
        assert_eq!(view(query).kinds(), expected, "{query}");
    }
    // A field that was left empty says nothing, and a key that is not known neither.
    assert!(view("find=&at=&page=&kind=") == View::default());
    assert!(view("&&=&=x&finds=y&FIND=z&x=%zz&%zz=1&rev=a&sort=b") == View::default());
    assert_eq!(view("fin%64=x").find(), Some("x"));
    assert_eq!(view("find=a=b").find(), Some("a=b"));
    assert_eq!(view("at=18446744073709551615").at(), number(usize::MAX));
}

// REQ-SERVE-003, REQ-NFR-008
#[test]
fn a_value_that_the_viewer_does_not_take_is_refused() {
    let full = |unit: &str, count: usize| format!("find={}", unit.repeat(count));
    // Characters are counted, and not their bytes.
    for (letter, encoded) in [
        ("x", "x"),
        ("\u{e9}", "%c3%a9"),
        ("\u{1f600}", "%F0%9F%98%80"),
    ] {
        let longest = view(&full(encoded, 200));
        assert_eq!(longest.find(), Some(&*letter.repeat(200)));
        let refusal = View::parse(&full(encoded, 201)).err();
        assert!(refusal.is_some_and(|why| why.to_string().contains("'find' stands once")));
    }
    let bad = [
        full("x", 201),
        full("%20", 201),
        "find=%ff".to_string(),
        "find=%".to_string(),
        "find=%4".to_string(),
        "find=%g0".to_string(),
        "find=a&find=b".to_string(),
        "find=a&find=a".to_string(),
        "kind=Tool".to_string(),
        "kind=tool,prompt".to_string(),
        "kind=tools".to_string(),
        "kind=tool&kind=x".to_string(),
        "at=0".to_string(),
        "at=-1".to_string(),
        "at=%2B1".to_string(),
        "at=1.0".to_string(),
        "at=x".to_string(),
        "at=1&at=1".to_string(),
        "at=18446744073709551616".to_string(),
        "page=0".to_string(),
        "page=00".to_string(),
        "page=%2B1".to_string(),
        "page=2&page=3".to_string(),
    ];
    for query in &bad {
        let target = page(&format!("/view/session/claude-code:x?{query}"));
        assert_eq!(code(&get(&target)), Some(400), "{query}");
    }
    let bad = [
        "after=x".to_string(),
        format!("after={}", &SHA1[1..]),
        format!("after={SHA1}&after={SHA1}"),
        "rev=a&rev=b".to_string(),
        "rev=%".to_string(),
        "all=0".to_string(),
        "all=true".to_string(),
        "all=1&all=1".to_string(),
    ];
    for query in &bad {
        assert_eq!(
            code(&get(&page(&format!("/?{query}")))),
            Some(400),
            "{query}"
        );
    }
}

// REQ-SERVE-001, REQ-NFR-009: such a text could match nothing, because the page shows an escape for the character.
#[test]
fn a_text_with_a_character_that_is_shown_as_an_escape_is_refused() {
    for encoded in [
        "%E2%80%AE",
        "%00",
        "%1b",
        "%7f",
        "%C2%85",
        "%EF%BB%BF",
        "%F3%A0%81%81",
    ] {
        for find in [encoded.to_string(), format!("a{encoded}b")] {
            let refusal = View::parse(&format!("find={find}")).err().unwrap();
            assert_eq!(refusal.status().code(), 400);
            let text = refusal.to_string();
            assert!(
                text.contains("'find'") && text.contains("type the escape as it is shown"),
                "{text}"
            );
        }
    }
    // The escape is a text like any other, and so are the ends of lines and tabs.
    assert_eq!(view("find=%5cu%7b202e%7d").find(), Some("\\u{202e}"));
    assert_eq!(view("find=a%0d%0a%09b").find(), Some("a\r\n\tb"));
}

// REQ-SERVE-001
#[test]
fn the_list_of_commits_comes_from_the_query() {
    let none = list("find=x&rev=&after=&all=");
    assert!(none == List::default());
    assert_eq!((none.rev(), none.after(), none.all()), (None, None, false));
    let all = list(&format!("rev=%ff-x+y&after={SHA1}&all=1"));
    // A name is bytes: Git has names that are not UTF-8.
    assert_eq!(all.rev(), Some(&b"\xff-x y"[..]));
    // One that no commit can have is still a name, which is then not found.
    assert_eq!(list("rev=--all%00%01").rev(), Some(&b"--all\0\x01"[..]));
    assert_eq!(all.after().map(CommitId::as_str), Some(SHA1));
    assert!(all.all());

    let next = all.after_commit(&CommitId::new(SHA256).unwrap());
    assert!(next == list(&format!("rev=%ff-x+y&after={SHA256}&all=1")));
    assert!(all.from_start() == list("rev=%ff-x+y&all=1"));
    assert!(all.with_all(false) == list("rev=%ff-x+y"));
    assert!(list("").with_all(true) == list("all=1"));
}

// REQ-SERVE-001
#[test]
fn a_view_leads_to_its_neighbours() {
    let from = view("kind=tool&find=x&at=3&page=9");
    let at = from.at_match(number(4).unwrap());
    assert!(at == view("kind=tool&find=x&at=4"));
    let page = from.on_page(number(2).unwrap());
    assert!(page == view("kind=tool&find=x&page=2"));
}

// REQ-NFR-008: what a link is made of reads back to the same thing and has no character that means anything in a URL,
// in HTML or in a header.
#[test]
fn a_query_reads_back() {
    assert_eq!(
        view("page=3&find=%22%3c%26+%c3%a9~._-&at=2&kind=tool&kind=prompt").to_query(),
        "kind=prompt&kind=tool&find=%22%3C%26%20%C3%A9~._-&at=2&page=3"
    );
    assert_eq!(View::default().to_query(), "");
    assert_eq!(
        list(&format!("all=1&after={SHA1}&rev=a/b%0a")).to_query(),
        format!("rev=a%2Fb%0A&after={SHA1}&all=1")
    );
    assert_eq!(List::default().to_query(), "");
    let generate = |rng: &mut Rng, size: usize| -> Vec<u8> {
        // Every byte but NUL, and more often those that mean something in a query.
        (0..size)
            .map(|_| match rng.below(3) {
                0 => *rng.pick(b"%+&=?#/ "),
                _ => 1 + rng.below(255) as u8,
            })
            .collect()
    };
    check(3000, 60, generate, |bytes: &Vec<u8>| {
        // Without those that are refused, of which a few are no controls.
        let is_text = |c: &char| !c.is_control() && !['\u{ad}', '\u{61c}'].contains(c);
        let text: String = String::from_utf8_lossy(bytes)
            .chars()
            .filter(is_text)
            .collect();
        let encoded = |bytes: &[u8]| {
            bytes
                .iter()
                .map(|byte| format!("%{byte:02x}"))
                .collect::<String>()
        };
        let list = list(&format!("rev={}", encoded(bytes)));
        let view = view(&format!("find={}&at=7&kind=tool", encoded(text.as_bytes())));
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "-._~%=&".contains(c);
        [list.to_query(), view.to_query()]
            .iter()
            .all(|text| text.chars().all(is_plain))
            && list.rev() == Some(&bytes[..])
            && view.find() == Some(&text[..]).filter(|text| !text.is_empty())
            && List::parse(&list.to_query()) == Ok(list)
            && View::parse(&view.to_query()) == Ok(view)
    });
}

// REQ-SERVE-003, REQ-NFR-006: a refusal says why, and nothing of the request.
#[test]
fn a_refusal_says_why() {
    let refused = |request: &Request<'_>| route(request, PORT).err().unwrap();
    let cases = [
        (
            refused(&Request {
                host: Some("made-up"),
                ..get("/")
            }),
            403,
            "Host",
        ),
        (
            refused(&Request {
                origin: Some("made-up"),
                ..get("/")
            }),
            403,
            "Origin",
        ),
        (
            refused(&Request {
                sec_fetch_site: Some("made-up"),
                ..get("/-/liveness")
            }),
            403,
            "Sec-Fetch-Site",
        ),
        (Refusal::NoKey, 401, "that 'gitregister serve' printed."),
        (refused(&asking("MADE-UP", &page("/"))), 405, "read-only"),
        (refused(&get(&page("/made-up"))), 404, "no page"),
        (
            refused(&get(&page("/view/session/a:b?kind=made-up"))),
            400,
            "prompt, tool or response",
        ),
        (refused(&get(&page("/?all=made-up"))), 400, "'all' "),
        (refused(&get(&page("/?rev=made-up%0"))), 400, "'rev' "),
        (refused(&get(&page("/?after=made-up"))), 400, "'after' "),
        (
            refused(&get(&page(&format!(
                "/view/session/a:b?find={}",
                "made-up".repeat(30)
            )))),
            400,
            "200 characters",
        ),
        (
            refused(&get(&page("/view/session/a:b?at=made-up"))),
            400,
            "'at' ",
        ),
        (
            refused(&get(&page("/view/session/a:b?page=made-up"))),
            400,
            "'page' ",
        ),
    ];
    for (refusal, code, word) in cases {
        let text = refusal.to_string();
        assert_eq!(refusal.status().code(), code, "{text}");
        assert!(text.contains(word), "{text}");
        // Nothing but the address that was printed leads to the first page.
        let is_led = matches!(code, 401 | 403 | 404);
        let last = OPEN_THE_ADDRESS.split_once(' ').unwrap().1;
        assert_eq!(text.ends_with(last), is_led, "{text}");
        assert!(
            !text.contains("made-up") && !text.contains("MADE-UP"),
            "{text}"
        );
        assert!(!format!("{refusal:?}").contains("made-up"));
    }
    // What somebody looks for is told by its length alone.
    for private in [
        format!("{:?}", view("find=made-up")),
        format!("{:?}", list("rev=made-up")),
    ] {
        assert!(!private.contains("made-up"), "{private}");
        assert!(private.contains('7'), "{private}");
    }
}
