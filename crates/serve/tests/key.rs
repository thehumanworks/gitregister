//! Which requests are answered, given the key of the run (ARCHITECTURE section 5.12).

use register_core::http::{Limits, List, Parsed, Refusal, Request, Route, read_request};
use register_serve::{Key, admitted};

const PORT: u16 = 7788;
const DIGITS: &str = "00ff1032547698badcfe0123456789ab";
const BYTES: [u8; 16] = [
    0x00, 0xff, 0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc, 0xfe, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab,
];

/// What a request gets that is sent to the right host. `KEY` stands for the key.
fn asked(first: &str, headers: &str) -> Result<Route, Refusal> {
    let bytes = format!("{first} HTTP/1.1\r\nHost: 127.0.0.1:7788\r\n{headers}\r\n");
    let bytes = bytes.replace("KEY", DIGITS);
    let Parsed::Request(request): Parsed<'_> = read_request(bytes.as_bytes(), &Limits::VIEWER)
    else {
        panic!("{bytes}");
    };
    let request: Request<'_> = request;
    admitted(&request, PORT, &Key::new(BYTES))
}

fn commit() -> String {
    format!("GET /commits/{}", "a".repeat(40))
}

/// Whether an endpoint is answered to a request with these headers.
fn has_key(headers: &str) -> bool {
    match asked(&commit(), headers) {
        Ok(Route::CommitSessions(_)) => true,
        found => {
            assert_eq!(found, Err(Refusal::NoKey), "{headers}");
            false
        }
    }
}

// REQ-SERVE-003: at an endpoint the key counts as a bearer token, and nowhere else.
#[test]
fn an_endpoint_takes_a_token() {
    for headers in [
        "Authorization: Bearer KEY\r\n",
        "authorization: bearer  KEY\r\n",
        "Cookie: gitregister-7788=other\r\nAuthorization: Bearer KEY\r\n",
    ] {
        assert!(has_key(headers), "{headers}");
    }
    for headers in [
        "",
        "Cookie: KEY\r\n",
        "Cookie: gitregister-7788=KEY\r\n",
        "Cookie: gitregister-7788=KEY\r\nAuthorization: Basic eDp5\r\n",
        "Authorization: KEY\r\n",
        "Authorization: Basic KEY\r\n",
        "Authorization: Bearer\r\n",
        "Authorization: Bearer KEY KEY\r\n",
        "X-Key: KEY\r\n",
        "Referer: http://127.0.0.1:7788/KEY/\r\n",
    ] {
        assert!(!has_key(headers), "{headers}");
    }
}

// REQ-SERVE-003: a page has the key before it, and a header is no key of a page.
#[test]
fn a_page_is_below_the_key() {
    let first = Ok(Route::Commits(List::default()));
    assert_eq!(asked("GET /KEY/", ""), first);
    assert_eq!(
        asked("GET /KEY/-/assets/viewer.css", ""),
        Ok(Route::StyleSheet)
    );
    for path in [
        "/",
        "/-/assets/viewer.css",
        "//",
        "//KEY/",
        "/x/KEY/",
        "/?KEY/",
    ] {
        for headers in [
            "",
            "Authorization: Bearer KEY\r\n",
            "Cookie: gitregister-7788=KEY\r\n",
        ] {
            let found = asked(&format!("GET {path}"), headers);
            // A program with the key in its place learns that there is no such path.
            let expected = match headers.starts_with("Authorization") {
                true => Refusal::Path,
                false => Refusal::NoKey,
            };
            assert_eq!(found, Err(expected), "{path} {headers}");
        }
    }
}

// REQ-SERVE-003: a key that differs in any one place, or in its length, is another key.
#[test]
fn a_key_that_is_nearly_right_is_wrong() {
    let mut wrong = vec![
        String::new(),
        DIGITS[1..].to_string(),
        DIGITS[..31].to_string(),
        format!("{DIGITS}0"),
        DIGITS.repeat(2),
        DIGITS.to_uppercase(),
    ];
    for at in 0..DIGITS.len() {
        let mut other = DIGITS.as_bytes().to_vec();
        other[at] ^= 1;
        wrong.push(String::from_utf8(other).unwrap());
    }
    for key in wrong {
        assert!(
            !has_key(&format!("Authorization: Bearer {key}\r\n")),
            "{key}"
        );
        let found = asked(&format!("GET /{key}/"), "");
        assert_eq!(found, Err(Refusal::NoKey), "{key}");
    }
}

// REQ-SERVE-003: first what comes from elsewhere is refused, then what has no key, and only then the path is looked at.
#[test]
fn the_refusals_have_an_order() {
    let wrong = "0".repeat(32);
    for rest in ["/nowhere", "/?all=2", "/-/assets"] {
        let right = asked(&format!("GET /KEY{rest}"), "").unwrap_err();
        assert!(right != Refusal::NoKey);
        for (first, expected) in [
            (format!("GET /KEY{rest}"), right),
            (format!("GET /{wrong}{rest}"), Refusal::NoKey),
            (format!("GET {rest}"), Refusal::NoKey),
        ] {
            assert_eq!(asked(&first, ""), Err(expected), "{first}");
            let elsewhere = asked(&first, "Origin: http://attacker.example\r\n");
            assert_eq!(elsewhere, Err(Refusal::Origin), "{first}");
        }
    }
    assert_eq!(asked("PUT /KEY/", "").unwrap_err().status().code(), 405);
    assert_eq!(asked("PUT /", ""), Err(Refusal::NoKey));
}

// REQ-SERVE-003: the address can be opened from a link in another program or page, because whoever asks has the key. The
// endpoints are not for a browser, so there the header of one is still a reason to refuse.
#[test]
fn a_link_from_elsewhere_leads_to_a_page() {
    for site in ["cross-site", "same-site"] {
        let site = format!("Sec-Fetch-Site: {site}\r\n");
        for path in ["/KEY/", "/KEY/-/assets/viewer.css", "/KEY/view/session/a:b"] {
            assert!(asked(&format!("GET {path}"), &site).is_ok(), "{path}");
        }
        let with_key = format!("Authorization: Bearer KEY\r\n{site}");
        for first in [
            &commit(),
            "GET /agent_sessions/codex:a",
            "POST /commits/sessions/lookup",
        ] {
            assert_eq!(asked(first, &with_key), Err(Refusal::FetchSite), "{first}");
            assert_eq!(asked(first, &site), Err(Refusal::NoKey), "{first}");
        }
    }
}

// REQ-SERVE-002, REQ-SERVE-003
#[test]
fn the_probes_need_no_key() {
    assert_eq!(asked("GET /-/liveness", ""), Ok(Route::Liveness));
    assert_eq!(asked("HEAD /-/readiness", ""), Ok(Route::Readiness));
    let method = asked("POST /-/liveness", "").unwrap_err();
    assert_eq!(method.status().code(), 405);
}

// REQ-SERVE-003
#[test]
fn the_address_has_the_key() {
    let address = Key::new(BYTES).address(PORT);
    assert_eq!(address, format!("http://127.0.0.1:7788/{DIGITS}/"));
}
