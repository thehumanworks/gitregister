//! The detectors against the grammars of `docs/spec/DETECTORS.md`. No failure message shows a finding's text or a
//! literal: a message has the number of the case, kinds, places and lengths.

use std::fs;
use std::path::Path;

use register_core::detect::{Custom, CustomError, Finding, KINDS, is_secret_name, scan};

/// The kinds that have a file of fixtures: all but the two that the user defines.
fn built_in() -> &'static [&'static str] {
    &KINDS[..KINDS.len() - 2]
}

/// A line of a fixture file.
struct Fixture {
    sign: char,
    text: String,
    spans: Vec<(usize, usize)>,
    /// File and line, for a message.
    place: String,
}

/// Reads a file whose format `common.txt` describes.
fn fixtures(name: &str) -> Vec<Fixture> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/detect");
    let content = fs::read_to_string(folder.join(format!("{name}.txt"))).unwrap();
    let mut fixtures = Vec::new();
    for (index, line) in content.lines().enumerate() {
        let (sign, template) = line.split_once(' ').unwrap_or((line, ""));
        if sign == "#" {
            continue;
        }
        let place = format!("{name}.txt:{}", index + 1);
        assert!(["+", "-", "0"].contains(&sign), "{place}: unknown sign");
        let (text, spans) = expand(template);
        assert_eq!(sign == "+", !spans.is_empty(), "{place}: spans");
        fixtures.push(Fixture {
            sign: sign.chars().next().unwrap(),
            text,
            spans,
            place,
        });
    }
    fixtures
}

fn expand(template: &str) -> (String, Vec<(usize, usize)>) {
    let (mut text, mut spans, mut starts) = (String::new(), Vec::new(), Vec::new());
    let mut rest = template;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '«' => starts.push(text.len()),
            '»' => spans.push((starts.pop().unwrap(), text.len())),
            '⟨' => {
                let (piece, after) = rest.split_once('⟩').unwrap();
                rest = after;
                match piece {
                    "" => {}
                    "nl" => text.push('\n'),
                    "cr" => text.push('\r'),
                    "tab" => text.push('\t'),
                    "nbsp" => text.push('\u{a0}'),
                    _ => {
                        let (repeated, count) = piece.rsplit_once('*').unwrap();
                        text.push_str(&repeated.repeat(count.parse().unwrap()));
                    }
                }
            }
            _ => text.push(c),
        }
    }
    spans.sort();
    (text, spans)
}

fn spans_of(findings: &[Finding], kind: &str) -> Vec<(usize, usize)> {
    let of_kind = findings.iter().filter(|finding| finding.kind == kind);
    let mut spans: Vec<_> = of_kind
        .map(|finding| (finding.start, finding.end))
        .collect();
    spans.sort();
    spans
}

// REQ-REDACT-002: DETECTORS section 5.
#[test]
fn every_kind_is_found_exactly_where_its_grammar_says() {
    let mut wrong = Vec::new();
    for kind in built_in() {
        for fixture in fixtures(kind) {
            let findings = scan(&fixture.text, &Custom::none());
            let spans = spans_of(&findings, kind);
            if spans != fixture.spans || (fixture.sign == '0' && !findings.is_empty()) {
                wrong.push(format!(
                    "{}: {:?} and not {spans:?}",
                    fixture.place, fixture.spans
                ));
            }
        }
    }
    for fixture in fixtures("common") {
        assert_eq!(fixture.sign, '0');
        if !scan(&fixture.text, &Custom::none()).is_empty() {
            wrong.push(fixture.place);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// REQ-REDACT-002
#[test]
fn every_kind_has_enough_fixtures() {
    for kind in built_in() {
        let fixtures = fixtures(kind);
        let positive = fixtures.iter().filter(|one| one.sign == '+').count();
        let negative = fixtures.len() - positive;
        assert!(positive >= 6, "{kind}: only {positive} that must match");
        assert!(negative >= 8, "{kind}: only {negative} that must not");
        let marker = format!("[REDACTED:{kind}]");
        assert!(fixtures.iter().any(|one| one.text == marker), "{kind}");
    }
}

// REQ-REDACT-002
#[test]
fn the_kinds_are_those_of_the_specification() {
    // Row by row, sections 2 and 4 of DETECTORS.md.
    let kinds = [
        "private-key",
        "github-token",
        "gitlab-token",
        "anthropic-key",
        "openai-key",
        "stripe-key",
        "aws-access-key",
        "aws-secret-key",
        "slack-token",
        "google-api-key",
        "jwt",
        "authorization",
        "url-password",
        "assignment",
        "npm-token",
        "pypi-token",
        "huggingface-token",
        "literal",
        "env",
    ];
    assert_eq!(kinds, KINDS);
}

// REQ-REDACT-002: every list of prefixes and names, in full.
#[test]
fn every_prefix_counts() {
    let body = "a1B2".repeat(9);
    let upper = "A1B2".repeat(4);
    let mut tokens = Vec::new();
    for letter in "pousr".chars() {
        tokens.push(("github-token", format!("gh{letter}_{body}")));
    }
    for name in ["pat", "dt", "rt", "cbt", "ptt", "ft", "soat"] {
        tokens.push(("gitlab-token", format!("gl{name}-{body}")));
    }
    for letter in "abeoprs".chars() {
        tokens.push(("slack-token", format!("xox{letter}-{body}")));
    }
    for name in ["AK", "AS"] {
        tokens.push(("aws-access-key", format!("{name}IA{upper}")));
    }
    for (kind, token) in tokens {
        for (before, after) in [
            ("", ""),
            ("x ", " y"),
            ("\"", "\""),
            ("(", ")"),
            ("\n", "\n"),
        ] {
            let text = format!("{before}{token}{after}");
            let expected = Finding {
                start: before.len(),
                end: before.len() + token.len(),
                kind,
            };
            let len = token.len();
            assert!(
                scan(&text, &Custom::none()) == [expected],
                "{kind}, {len} bytes"
            );
        }
    }
    for letter in ('a'..='z').filter(|c| !"pousr".contains(*c)) {
        let text = format!("gh{letter}_{body}");
        assert_eq!(scan(&text, &Custom::none()), [], "gh{letter}");
    }
    for letter in ('a'..='z').filter(|c| !"abeoprs".contains(*c)) {
        let text = format!("xox{letter}-{body}");
        assert_eq!(scan(&text, &Custom::none()), [], "xox{letter}");
    }
}

// REQ-REDACT-002
#[test]
fn the_letters_of_escapes_do_not_hide_a_token() {
    let token = format!("gh{}_{}", "p", "a1B2".repeat(9));
    for letter in 'a'..='z' {
        let found = !scan(&format!("x\\{letter}{token}"), &Custom::none()).is_empty();
        assert_eq!(found, "bfnrt".contains(letter), "\\{letter}");
        // Without the backslash it is a letter like any other.
        assert_eq!(scan(&format!("x{letter}{token}"), &Custom::none()), []);
    }
}

// REQ-REDACT-002
#[test]
fn names_of_secrets() {
    let long = "a".repeat(100_000);
    for name in [
        "TOKEN",
        "secret",
        "Password",
        "PASSWD",
        "passphrase",
        "GITHUB_TOKEN",
        "my.password",
        "x-secret",
        "9token",
        "DB_PASS",
        "db-pass",
        "MYSQL_PWD",
        "_pwd",
        "KEY-Pass",
        "apiKey",
        "X-Api-Key",
        "SECRET_KEY",
        "secretAccessKey",
        "private-key",
        "KEYAPIKEY",
        &format!("{long}TOKEN"),
    ] {
        assert!(is_secret_name(name), "{} bytes", name.len());
    }
    for word in [
        "API",
        "ACCESS",
        "PRIVATE",
        "SECRET",
        "SIGNING",
        "ENCRYPTION",
        "AUTH",
        "MASTER",
    ] {
        for (joint, expected) in [
            ("", true),
            ("_", true),
            ("-", true),
            ("__", false),
            (".", false),
        ] {
            assert_eq!(is_secret_name(&format!("{word}{joint}KEY")), expected);
            let lower = format!("x{word}{joint}key").to_ascii_lowercase();
            assert_eq!(is_secret_name(&lower), expected);
        }
        assert!(!is_secret_name(&format!("{word}KEYS")));
    }
    for name in [
        "",
        "KEY",
        "_KEY",
        "public_key",
        "monkey",
        "PASS",
        "PWD",
        "OLDPWD",
        "bypass",
        "my.pass",
        "OKEN",
        "tokens",
        "token ",
        " token",
        "my token",
        "tok\u{e9}n",
        "\u{e9}token",
        "\u{17f}ecret",
        "access_key_id",
        "[REDACTED:github-token]",
        &long,
    ] {
        assert!(!is_secret_name(name), "{} bytes", name.len());
    }
}

// REQ-REDACT-002: DETECTORS section 3, "Quotes".
#[test]
fn a_quote_has_up_to_seven_backslashes() {
    let none = Custom::none();
    let spans = |text: &str, kind| spans_of(&scan(text, &none), kind);
    for quote in ['"', '\'', '`'] {
        for n in 0..=7 {
            let quote = format!("{}{quote}", "\\".repeat(n));
            let start = 9 + quote.len();
            let text = format!("password={quote}abc d{quote} e");
            assert_eq!(spans(&text, "assignment"), [(start, start + 5)], "{n}");
            // Another number of backslashes does not end the value.
            for other in (0..=9).filter(|other| *other != n) {
                let inner = format!("{}{}", "\\".repeat(other), &quote[n..]);
                let text = format!("password={quote}a{inner}b{quote} e");
                let end = start + 2 + inner.len();
                assert_eq!(spans(&text, "assignment"), [(start, end)], "{n} {other}");
            }
            if quote.ends_with('`') {
                continue;
            }
            let text =
                format!("password{quote}: abcdef Authorization{quote}={quote}Bearer abc{quote}");
            let start = 11 + quote.len();
            assert_eq!(spans(&text, "assignment"), [(start - 1, start + 5)], "{n}");
            let start = start + 5 + 1 + 13 + quote.len() + 1 + quote.len() + 7;
            assert_eq!(spans(&text, "authorization"), [(start, start + 3)], "{n}");
        }
        // With eight it is none: the backslashes are the value, or stand between the name and nothing.
        let quote = format!("{}{quote}", "\\".repeat(8));
        let text = format!("x password={quote}abc{quote}");
        assert_eq!(spans(&text, "assignment"), [(11, 19)]);
        assert_eq!(
            spans(&format!("x password{quote}=abcdef"), "assignment"),
            []
        );
        if !quote.ends_with('`') {
            let text = format!("authorization={quote}abc{quote}");
            assert_eq!(spans(&text, "authorization"), []);
        }
    }
}

fn custom(literals: &[&str], env: &[&str]) -> Result<Custom, CustomError> {
    let owned = |list: &[&str]| list.iter().map(|text| text.to_string()).collect::<Vec<_>>();
    Custom::new(&owned(literals), &owned(env))
}

/// Start, end and kind of each finding, by place.
fn found(text: &str, custom: &Custom) -> Vec<(usize, usize, &'static str)> {
    let findings = scan(text, custom);
    let mut found: Vec<_> = findings.iter().map(|f| (f.start, f.end, f.kind)).collect();
    found.sort();
    found
}

// REQ-REDACT-003
#[test]
fn literals_that_cannot_be_used_are_refused() {
    use CustomError::{InsideMarker, TooLong, TooMany, TooShort};
    let longest = "x".repeat(1024);
    let too_long = "x".repeat(1025);
    assert_eq!(
        custom(&["abcd", "abc"], &[]).err(),
        Some(TooShort { index: 1 })
    );
    assert_eq!(custom(&[""], &[]).err(), Some(TooShort { index: 0 }));
    assert!(custom(&["é1x", &longest], &[]).is_ok());
    assert_eq!(custom(&[&too_long], &[]).err(), Some(TooLong { index: 0 }));
    let inside = [
        "REDACTED",
        "[REDACTED:",
        "token]",
        "D:jwt]",
        "[REDACTED:env]",
    ];
    for (case, literal) in inside.into_iter().enumerate() {
        let refused = custom(&["fine", literal], &[]).err();
        assert_eq!(refused, Some(InsideMarker { index: 1 }), "case {case}");
    }
    for kind in KINDS.iter().filter(|kind| kind.len() >= 4) {
        assert_eq!(custom(&[kind], &[]).err(), Some(InsideMarker { index: 0 }));
    }
    let outside = ["redacted", "x[REDACTED", "jwt]x", "[REDACTED:other]"];
    for (case, literal) in outside.into_iter().enumerate() {
        assert!(custom(&[literal], &[]).is_ok(), "case {case}");
    }
    assert!(custom(&["abcd"; 256], &["abcd"; 256]).is_ok());
    assert_eq!(custom(&["abcd"; 257], &[]).err(), Some(TooMany));
    assert_eq!(custom(&[], &["abcd"; 257]).err(), Some(TooMany));
}

// REQ-REDACT-003, REQ-NFR-006: messages and debug output say which value it is and not what it is.
#[test]
fn errors_name_the_setting_and_not_the_value() {
    let long = "hunter2".repeat(200);
    for (literal, reason) in [("hun", "shorter"), (&long, "longer"), ("REDACT", "marker")] {
        let message = custom(&["fine", literal], &[]).unwrap_err().to_string();
        assert!(message.contains("value 2 of register.redact.literal"));
        assert!(message.contains(reason), "{reason}");
        assert!(!message.contains("hun"));
    }
    assert!(CustomError::TooMany.to_string().contains("256"));
    let debug = format!("{:?}", custom(&["hunter2"], &["abc"]).unwrap());
    assert!(debug == "Custom { skipped_env: [0], .. }");
}

// REQ-REDACT-003
#[test]
fn environment_values_that_cannot_be_used_are_skipped() {
    let too_long = "x".repeat(1025);
    let custom = custom(&[], &["abc", "wxyz", &too_long, "REDACTED", "", "1234"]).unwrap();
    assert_eq!(custom.skipped_env(), [0, 2, 3, 4]);
    let expected = [(0, 4, "env"), (5, 9, "env")];
    assert_eq!(found("wxyz-1234-abc-REDACTED", &custom), expected);
    assert_eq!(Custom::none().skipped_env(), [0; 0]);
}

// REQ-REDACT-003
#[test]
fn every_occurrence_of_a_literal_is_found() {
    let one = custom(&["wxyz"], &[]).unwrap();
    assert_eq!(found("wxyz", &one), [(0, 4, "literal")]);
    let expected = [(1, 5, "literal"), (5, 9, "literal"), (11, 15, "literal")];
    assert_eq!(found("awxyzwxyzwxwxyz", &one), expected);
    assert_eq!(found("wxy WXYZ wxy", &one), []);
    // Text of several bytes per character, and a literal with a line break.
    let other = custom(&["é€", "a\nb\"c"], &[]).unwrap();
    assert_eq!(
        found("éé€ a\nb\"c", &other),
        [(2, 7, "literal"), (8, 13, "literal")]
    );
    // Occurrences that overlap each other cover everything together.
    let overlapping = custom(&["abab"], &[]).unwrap();
    assert_eq!(covered("xabababy", &overlapping), [(1, 7)]);
    let run = custom(&["0000"], &[]).unwrap();
    for len in 4..20 {
        assert_eq!(covered(&"0".repeat(len), &run), [(0, len)], "{len}");
    }
    // A long run does not take a finding for every byte.
    assert!(scan(&"0".repeat(10_000), &run).len() < 10);
}

/// The findings, merged where they overlap or touch.
fn covered(text: &str, custom: &Custom) -> Vec<(usize, usize)> {
    let mut covered: Vec<(usize, usize)> = Vec::new();
    for (start, end, _) in found(text, custom) {
        match covered.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => covered.push((start, end)),
        }
    }
    covered
}

// REQ-REDACT-003: many literals at once, against a search for each one by itself.
#[test]
fn literals_that_share_parts_are_all_found() {
    let literals = [
        "abcd", "abcdef", "bcde", "cdefgh", "xabc", "ghab", "dddd", "bcdx",
    ];
    let custom = custom(&literals, &[]).unwrap();
    let mut text = String::new();
    let mut state: u32 = 7;
    for _ in 0..20_000 {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
        // Mostly the next letter, so that the literals occur.
        let previous = text.bytes().last().unwrap_or(b'a');
        text.push(match state >> 16 & 7 {
            0 => 'a',
            1 => 'x',
            2 | 3 => char::from(previous),
            _ if previous < b'h' => char::from(previous + 1),
            _ => 'a',
        });
    }
    let mut expected = vec![false; text.len()];
    for (case, literal) in literals.into_iter().enumerate() {
        let mut hits = 0;
        for start in 0..text.len() {
            if text[start..].starts_with(literal) {
                hits += 1;
                expected[start..start + literal.len()].fill(true);
            }
        }
        assert!(hits > 10, "literal {case} occurs {hits} times only");
    }
    let mut actual = vec![false; text.len()];
    for finding in scan(&text, &custom) {
        actual[finding.start..finding.end].fill(true);
    }
    assert!(actual == expected);
}

// REQ-REDACT-003
#[test]
fn a_literal_wins_over_an_equal_environment_value() {
    let both = custom(&["wxyz"], &["wxyz", "vwxyz"]).unwrap();
    assert_eq!(found("wxyz", &both), [(0, 4, "literal")]);
    // Only the longest of those that end at the same place is told.
    assert_eq!(found("vwxyz", &both), [(0, 5, "env")]);
}

// REQ-REDACT-003: of findings that start together the longest gives the marker its kind.
#[test]
fn literals_that_start_together_stay_apart() {
    let custom = custom(&["abcd", "abcdefgh"], &["abcdef"]).unwrap();
    let expected = [(0, 4, "literal"), (0, 6, "env"), (0, 8, "literal")];
    assert_eq!(found("abcdefgh", &custom), expected);
}

// REQ-REDACT-004: DETECTORS section 1. No finding shares a byte with a marker.
#[test]
fn literals_stay_away_from_markers() {
    let edges = [
        "]abcd",
        "abcd",
        "abcd[R",
        "x[REDACTED:jwt]y",
        "[REDACTED:jwt]abcd",
    ];
    let custom = custom(&edges, &[]).unwrap();
    assert_eq!(found("[REDACTED:jwt]abcd", &custom), [(14, 18, "literal")]);
    assert_eq!(found("abcd[REDACTED:jwt]", &custom), [(0, 4, "literal")]);
    assert_eq!(found("x[REDACTED:jwt]y", &custom), []);
    // This is not a marker: there is no such kind.
    assert_eq!(
        found("abcd[REDACTED:x]", &custom),
        [(0, 4, "literal"), (0, 6, "literal")]
    );
    let split = "[REDACTED:env]ab[REDACTED:env]cd[REDACTED:env]";
    assert_eq!(found(split, &custom), []);
}

// REQ-REDACT-004: DETECTORS section 1, rule 3. What stands after a token decides whether it is one, and neither a
// marker there nor another finding changes that.
#[test]
fn a_marker_is_no_end_of_a_token() {
    let custom = custom(&["QQQQ", "-lit"], &[]).unwrap();
    let access = format!("AK{}{}", "IA", "A1B2".repeat(4));
    let google = format!("AI{}{}", "za", "a_1-B".repeat(7));
    let secret = "aB3/".repeat(10);
    for (text, kinds) in [
        (format!("{access}QQQQ"), vec!["literal"]),
        (format!("{access}[REDACTED:literal]"), vec![]),
        (format!("{access}[REDACTED:x]"), vec!["aws-access-key"]),
        (format!("{google}-lit"), vec!["literal"]),
        (format!("{google}[REDACTED:literal]"), vec![]),
        (
            format!("{access} {secret}QQQQ"),
            vec!["aws-access-key", "literal"],
        ),
        (
            format!("{access} {secret}[REDACTED:env]"),
            vec!["aws-access-key"],
        ),
        (
            format!("{access} [REDACTED:env]{secret}"),
            vec!["aws-access-key"],
        ),
        (
            format!("{access} {secret}"),
            vec!["aws-access-key", "aws-secret-key"],
        ),
    ] {
        let found: Vec<&str> = scan(&text, &custom).iter().map(|f| f.kind).collect();
        assert_eq!(found, kinds);
    }
}

// REQ-REDACT-002: DETECTORS section 1, the earlier row first when two kinds cover the same bytes.
#[test]
fn findings_come_in_the_order_of_the_kinds() {
    let token = format!("gh{}_{}", "p", "a1B2".repeat(9));
    let custom = custom(&[&token, "4444"], &["5555"]).unwrap();
    let google = format!("AI{}{}", "za", "a_1-B".repeat(7));
    let text = format!("5555 4444 https://u:pw@h api_key={google} Authorization: {token}");
    let kinds: Vec<&str> = scan(&text, &custom).iter().map(|f| f.kind).collect();
    let expected = [
        "github-token",
        "google-api-key",
        "authorization",
        "url-password",
        "assignment",
        "literal",
        "literal",
        "env",
    ];
    assert_eq!(kinds, expected);
}

// REQ-REDACT-004 (bounded work): 1 MiB of what is worst for each detector. A detector that starts over at every
// place would need minutes for each of these.
#[test]
fn the_worst_inputs_take_linear_time() {
    let fill = |piece: &str| piece.repeat((1 << 20) / piece.len());
    let marker = "[REDACTED:jwt]";
    let begin = format!("-----BEGIN {} KEY-----", "PRIVATE");
    let end = format!("-----END {} KEY-----", "PRIVATE");
    let access = format!("AK{}{}", "IA", "A1B2".repeat(4));
    let dashed = format!("AI{}{}ab-", "za", "aB1-".repeat(8));
    let deep = format!("{}.ey{}{}.", "-eyJ".repeat(255), "J", "b".repeat(8193));
    // An opening quote of every kind.
    let openers: String = (0..24)
        .map(|n| format!("token={}{} ", "\\".repeat(n % 8), ["\"", "'", "`"][n / 8]))
        .collect();
    let inputs = [
        // Every block runs into the marker at the end.
        fill(&begin) + marker,
        fill(&begin) + marker + &fill(&end),
        fill("-----BEGIN A"),
        fill("ghp_"),
        fill("sk-"),
        fill("glpat-..............."),
        fill("xoxb-"),
        fill(&access),
        fill(&format!("{access} {}", "a".repeat(39))),
        // Whether the first is a key depends on the last.
        fill(&dashed) + "b",
        fill("-eyJ"),
        fill(&deep),
        fill("authorization:") + marker,
        fill("authorization: "),
        fill("ab://u:") + "@",
        fill("ab://:::::::::::::::"),
        fill("token=") + marker,
        fill("token=$("),
        fill("token=\"") + marker,
        fill("token='${"),
        fill("[REDACTED:"),
        fill(marker),
        fill("a"),
        fill(" "),
        // Values that all end at the same far place, or that no quote ends.
        fill("token=token="),
        fill("authorization:authorization=x") + &" \t".repeat(1000),
        "authorization:".repeat(40_000) + &" ".repeat(400_000) + &"\\".repeat(100_000) + "\"",
        "token=".repeat(80_000) + &"\\".repeat(500_000) + marker,
        fill(&openers),
        openers.repeat(3) + &"x".repeat(1 << 20),
        fill(&format!(
            "x token='$(token=a token:true {}",
            "token=\"${".repeat(100)
        )),
        "x token=$(".to_string() + &fill("token=a;"),
        "token=\"${".to_string() + &fill("password: 'true "),
        "authorization: $".to_string() + &fill("authorization:$"),
        fill("-eyJaaaaaaaa"),
        fill("-eyJaaaaaaaa.eyJaaaaaaaa.aaaaaaaaaa"),
        fill("--token "),
        fill("\ntoken=a b"),
        fill("  export"),
        fill("\\"),
        fill("\\\""),
        "a".repeat(1 << 20) + "token=x",
        fill("a_token."),
        "https://".to_string() + &"u".repeat(1 << 20),
        "https://u:".to_string() + &"p".repeat(1 << 20),
        fill("https://u:p"),
        fill(&(begin.clone() + marker)),
        fill(&(begin.clone() + "a.")),
        fill("pypi-"),
        fill("npm_"),
        fill("hf_"),
    ];
    for text in &inputs {
        scan(text, &Custom::none());
    }
    // Literals that nearly match at every place.
    let almost: Vec<String> = (0..256).map(|n| "a".repeat(700 + n) + "b").collect();
    let custom = Custom::new(&almost, &[]).unwrap();
    assert_eq!(scan(&fill("a"), &custom), []);
}
