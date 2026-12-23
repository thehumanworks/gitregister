//! Examples for `register_core::redaction`. No failure message shows an input or an output, because in real use both
//! can hold a secret: a message has the number of the case, kinds and lengths.

use register_core::detect::Custom;
use register_core::json::{Json, Limits, parse, write};
use register_core::redaction::{
    Found, Options, Outcome, RedactionError, redact_text, redact_transcript,
};

const LIMITS: Limits = Limits::TRANSCRIPT_LINE;

fn options(custom: &Custom) -> Options<'_> {
    Options {
        custom,
        max_bytes: 32 << 20,
        line: LIMITS,
    }
}

fn redact(input: impl AsRef<[u8]>) -> Outcome {
    redact_transcript(input.as_ref(), &options(&Custom::none())).unwrap()
}

/// The output, after checking that redacting it again changes nothing and finds nothing.
fn stable(input: impl AsRef<[u8]>, options: &Options) -> Outcome {
    let once = redact_transcript(input.as_ref(), options).unwrap();
    let twice = redact_transcript(once.transcript.as_bytes(), options).unwrap();
    assert!(twice.transcript.as_bytes() == once.transcript.as_bytes());
    assert_eq!(twice.found, []);
    assert_eq!(twice.lines, once.lines);
    once
}

fn literals(texts: &[&str]) -> Custom {
    let texts: Vec<String> = texts.iter().map(|text| text.to_string()).collect();
    Custom::new(&texts, &[]).unwrap()
}

fn found(kind: &'static str, line: u64, bytes: usize) -> Found {
    Found {
        kind,
        line,
        bytes: bytes as u64,
    }
}

fn token() -> String {
    format!("gh{}_{}", "p", "a1B2".repeat(9))
}

fn same_shape(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::String(_), Json::String(_)) => true,
        (Json::Array(a), Json::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_shape(a, b))
        }
        (Json::Object(a), Json::Object(b)) => {
            let pairs = || a.iter().zip(b);
            a.len() == b.len() && pairs().all(|(a, b)| a.0 == b.0 && same_shape(&a.1, &b.1))
        }
        _ => a == b,
    }
}

// REQ-REDACT-004, REQ-REDACT-001: valid JSON with the same structure, and secrets by the names of their keys.
#[test]
fn a_json_line_keeps_its_structure() {
    let line = format!(
        r#"{{"password":"hunter2-long","note":"x","nested":{{"api_key":"k","list":["{}"]}},"n":-1.50e3,"b":[true,false,null,{{}}]}}"#,
        token()
    );
    let outcome = stable(&line, &options(&Custom::none()));
    let expected = r#"{"password":"[REDACTED:assignment]","note":"x","nested":{"api_key":"[REDACTED:assignment]","list":["[REDACTED:github-token]"]},"n":-1.50e3,"b":[true,false,null,{}]}"#;
    assert!(outcome.transcript.as_str() == expected);
    assert_eq!(outcome.transcript.count(), 3);
    let expected = [
        found("assignment", 1, 12),
        found("assignment", 1, 1),
        found("github-token", 1, 40),
    ];
    assert_eq!(outcome.found, expected);
    let before = parse(line.as_bytes(), LIMITS).unwrap();
    let after = parse(outcome.transcript.as_bytes(), LIMITS).unwrap();
    assert!(same_shape(&before, &after));
}

// REQ-REDACT-002: DETECTORS section 3, "In JSON structure" and the exceptions.
#[test]
fn a_member_with_the_name_of_a_secret_is_redacted_whole() {
    for (case, value) in [
        "k",
        " ",
        "a b",
        "$1",
        "${A:-b}",
        "truex",
        "{x}",
        "[REDACTED:other]",
        "é\n\"",
    ]
    .into_iter()
    .enumerate()
    {
        let line = write(&Json::Object(vec![
            ("Db.Password".to_string(), Json::String(value.to_string())),
            ("note".to_string(), Json::String(value.to_string())),
        ]));
        let outcome = stable(&line, &options(&Custom::none()));
        let rest = write(&Json::String(value.to_string()));
        let expected = format!(r#"{{"Db.Password":"[REDACTED:assignment]","note":{rest}}}"#);
        assert!(outcome.transcript.as_str() == expected, "case {case}");
        let expected = [found("assignment", 1, value.len())];
        assert_eq!(outcome.found, expected, "case {case}");
    }
    for (case, value) in [
        "\"\"",
        "\"true\"",
        "\"Required\"",
        "\"$NAME\"",
        "\"${NAME}\"",
        "\"${NAME}b\"",
        "\"$(cat x)\"",
        "\"%NAME%\"",
        "\"{{ x }}\"",
        "\"<your token>\"",
        "\"[REDACTED:jwt]\"",
        "\"[REDACTED:jwt]abcdefgh\"",
        "\"\\\\[REDACTED:jwt]\"",
        "\"tr[REDACTED:jwt]\"",
        "\"$a-b[REDACTED:jwt]\"",
        "\"%a-b[REDACTED:jwt]\"",
        "\"<a b[REDACTED:jwt]\"",
        "\"{a[REDACTED:jwt]\"",
        "12345678",
        "null",
        "[\"abcdefgh\"]",
        "{\"a\":\"abcdefgh\"}",
    ]
    .into_iter()
    .enumerate()
    {
        let line = format!(r#"{{"password":{value}}}"#);
        let outcome = stable(&line, &options(&Custom::none()));
        assert!(outcome.transcript.as_str() == line, "case {case}");
        assert_eq!(outcome.found, [], "case {case}");
    }
    // What is no secret by its name is still searched.
    let line = format!(
        r#"{{"password":"$(echo {})","token":"[REDACTED:jwt] {}"}}"#,
        token(),
        token()
    );
    let outcome = stable(line, &options(&Custom::none()));
    let expected = r#"{"password":"$(echo [REDACTED:github-token])","token":"[REDACTED:jwt] [REDACTED:github-token]"}"#;
    assert!(outcome.transcript.as_str() == expected);
    // The value belongs to the last of its keys only.
    let line = r#"{"password":{"note":"abc"},"note":["abc"],"x":"abc"}"#;
    assert!(redact(line).transcript.as_str() == line);
    // A marker cuts the value, and the backslashes before it are not part of it.
    for (value, output) in [
        (
            "abc[REDACTED:jwt]def",
            "[REDACTED:assignment][REDACTED:jwt]def",
        ),
        ("a b [REDACTED:jwt]", "[REDACTED:assignment][REDACTED:jwt]"),
        (
            r"ab\\\\[REDACTED:jwt]",
            r"[REDACTED:assignment]\\\\[REDACTED:jwt]",
        ),
        ("ab[REDACTED:jwt", "[REDACTED:assignment]"),
    ] {
        let line = format!(r#"{{"password":"{value}"}}"#);
        let outcome = stable(line, &options(&Custom::none()));
        assert!(outcome.transcript.as_str() == format!(r#"{{"password":"{output}"}}"#));
    }
}

// REQ-REDACT-002: DETECTORS section 3, "In JSON structure", an environment entry.
#[test]
fn a_value_beside_the_name_of_a_secret_is_redacted() {
    let marker = r#""[REDACTED:assignment]""#;
    for (case, (line, output)) in [
        (
            r#"{"name":"DB_PASSWORD","value":"abc","x":"abc"}"#,
            format!(r#"{{"name":"DB_PASSWORD","value":{marker},"x":"abc"}}"#),
        ),
        (
            r#"{"value":"abc","name":"token"}"#,
            format!(r#"{{"value":{marker},"name":"token"}}"#),
        ),
        (
            r#"[{"env":[{"name":"API_KEY","value":"abc"},{"name":"b","value":"c"}]}]"#,
            format!(
                r#"[{{"env":[{{"name":"API_KEY","value":{marker}}},{{"name":"b","value":"c"}}]}}]"#
            ),
        ),
        (
            r#"{"name":"token","value":"abc[REDACTED:jwt]d"}"#,
            r#"{"name":"token","value":"[REDACTED:assignment][REDACTED:jwt]d"}"#.to_string(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let outcome = stable(line, &options(&Custom::none()));
        assert!(outcome.transcript.as_str() == output, "case {case}");
        let expected = [found("assignment", 1, 3)];
        assert_eq!(outcome.found, expected, "case {case}");
    }
    for (case, line) in [
        r#"{"name":"DB_HOST","value":"abc"}"#,
        r#"{"name":"my token","value":"abc"}"#,
        r#"{"name":["token"],"value":"abc"}"#,
        r#"{"Name":"token","value":"abc"}"#,
        r#"{"name":"token","Value":"abc"}"#,
        r#"{"name":"token","value":12345678}"#,
        r#"{"name":"token","value":["abc"]}"#,
        r#"{"name":"token","value":""}"#,
        r#"{"name":"token","value":"true"}"#,
        r#"{"name":"token","value":"$NAME"}"#,
        r#"{"name":"token","value":"[REDACTED:jwt]abc"}"#,
        r#"{"name":"token","value":"tr[REDACTED:jwt]"}"#,
        r#"{"name":"[REDACTED:jwt]token","value":"abc"}"#,
        r#"{"name":"token","x":{"value":"abc"}}"#,
        r#"[{"name":"token"},{"value":"abc"}]"#,
    ]
    .into_iter()
    .enumerate()
    {
        let outcome = stable(line, &options(&Custom::none()));
        assert!(outcome.transcript.as_str() == line, "case {case}");
    }
}

// REQ-REDACT-002: DETECTORS section 3, "In JSON structure", a header.
#[test]
fn a_member_with_the_name_of_the_header_loses_its_credential() {
    let marker = "[REDACTED:authorization]";
    let names = [
        "authorization",
        "Authorization",
        "Proxy-AUTHORIZATION",
        "-authorization",
    ];
    for (n, key) in names.into_iter().enumerate() {
        for (case, (value, output, bytes)) in [
            ("Bearer abc", format!("Bearer {marker}"), 3),
            ("abc", marker.to_string(), 3),
            ("Basic a b", format!("Basic {marker}"), 3),
            (r#"Bearer a\"\n'b "#, format!("Bearer {marker}"), 6),
            (r"a\nb c", marker.to_string(), 5),
            ("null", marker.to_string(), 4),
            ("Bearer ${A:-b}", format!("Bearer {marker}"), 7),
            (
                "Bearer ab[REDACTED:jwt]c",
                format!("Bearer {marker}[REDACTED:jwt]c"),
                2,
            ),
            (
                r"Bearer a\\[REDACTED:jwt]",
                format!(r"Bearer {marker}\\[REDACTED:jwt]"),
                1,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let line = format!(r#"{{"{key}":"{value}","x":"Bearer abc"}}"#);
            let outcome = stable(line, &options(&Custom::none()));
            let expected = format!(r#"{{"{key}":"{output}","x":"Bearer abc"}}"#);
            assert!(
                outcome.transcript.as_str() == expected,
                "name {n}, case {case}"
            );
            let expected = [found("authorization", 1, bytes)];
            assert_eq!(outcome.found, expected, "name {n}, case {case}");
        }
        for (case, value) in [
            r#""""#,
            "1234",
            r#"["Bearer abc"]"#,
            r#""Bearer $TOKEN""#,
            r#""{{ token }}""#,
            r#""[REDACTED:jwt]abc""#,
            r#""Bearer [REDACTED:jwt]abc""#,
            r#""Bearer[REDACTED:jwt]""#,
            r#""Bearer \\[REDACTED:jwt]""#,
            r#""Bearer $a-b[REDACTED:jwt]""#,
            r#""Bearer %a-b[REDACTED:jwt]""#,
            r#""Bearer <a b[REDACTED:jwt]""#,
            r#""Bearer {a[REDACTED:jwt]""#,
        ]
        .into_iter()
        .enumerate()
        {
            let line = format!(r#"{{"{key}":{value}}}"#);
            let outcome = stable(&line, &options(&Custom::none()));
            assert!(outcome.transcript.as_str() == line, "name {n}, case {case}");
        }
    }
    let others = [
        "authorizations",
        "xauthorization",
        "x_authorization",
        "authorizatio",
        "[REDACTED:jwt]authorization",
    ];
    for (n, key) in others.into_iter().enumerate() {
        let line = format!(r#"{{"{key}":"Bearer abc"}}"#);
        assert!(redact(&line).transcript.as_str() == line, "other name {n}");
    }
}

// REQ-REDACT-002: DETECTORS section 1, the earlier row on a tie.
#[test]
fn a_whole_value_that_another_kind_covers_has_the_kind_of_the_earlier_row() {
    let custom = literals(&["wxyz"]);
    let line = format!(r#"{{"token":"{}","password":"wxyz"}}"#, token());
    let outcome = stable(line, &options(&custom));
    let expected = [found("github-token", 1, 40), found("assignment", 1, 4)];
    assert_eq!(outcome.found, expected);
}

// REQ-REDACT-004: every text unit is searched (ARCHITECTURE section 6).
#[test]
fn a_secret_is_found_wherever_it_stands() {
    let token = token();
    let nested = |depth: usize, inner: String| {
        format!("{}{inner}{}", "[".repeat(depth - 1), "]".repeat(depth - 1))
    };
    let cases = [
        ("a key", format!(r#"{{"{token}":1}}"#)),
        ("depth 1", format!(r#""{token}""#)),
        ("depth 5", nested(5, format!(r#"{{"a":"{token}"}}"#))),
        ("depth 60", nested(60, format!(r#""{token}""#))),
        ("an array element", format!(r#"["a",["b"],"{token}"]"#)),
        ("a later member", format!(r#"{{"a":{{}},"b":"{token}"}}"#)),
        ("text", format!("not JSON: {token}")),
        (
            "beyond the depth limit",
            nested(70, format!(r#""{token}""#)),
        ),
        ("after an escaped line break", format!(r#""a\n{token}""#)),
        ("the same as text", format!(r#"["a\n{token}""#)),
        ("escaped itself", format!(r#""\u0067{}""#, &token[1..])),
        (
            "after bytes that are no text",
            format!("\u{1}\u{0} {token}"),
        ),
    ];
    for (place, line) in cases {
        for (input, number) in [
            (line.clone(), 1),
            (format!("{line}\n"), 1),
            (format!("{{}}\n\nx\n{line}\r\n{{}}\n"), 4),
            (format!("{{}}\n{line}"), 2),
        ] {
            let outcome = stable(&input, &options(&Custom::none()));
            assert_eq!(
                outcome.found,
                [found("github-token", number, 40)],
                "{place}"
            );
            assert_eq!(outcome.transcript.count(), 1, "{place}");
            assert!(
                !outcome.transcript.as_str().contains(&token[4..]),
                "{place}"
            );
            assert_eq!(outcome.lines, input.lines().count() as u64);
            assert_eq!(
                outcome.transcript.as_str().ends_with('\n'),
                input.ends_with('\n')
            );
        }
    }
    // Text that was a marker before is not a finding.
    let input = "{\"a\" : \"[REDACTED:jwt]\"}\n[REDACTED:jwt]\n";
    let outcome = stable(input, &options(&Custom::none()));
    assert_eq!(outcome.found, []);
    let expected = "{\"a\":\"[REDACTED:jwt]\"}\n[REDACTED:jwt]\n";
    assert!(outcome.transcript.as_str() == expected);
}

// REQ-REDACT-003
#[test]
fn literals_are_found_in_keys_values_and_text() {
    let custom = literals(&["wxyz", "yzab", "a\"b\nc"]);
    let input = "{\"my wxyz\":\"wxyzab\",\"a\":\"a\\\"b\\u000ac\"}\nwxyz\n";
    let outcome = stable(input, &options(&custom));
    let expected = "{\"my [REDACTED:literal]\":\"[REDACTED:literal]\",\"a\":\"[REDACTED:literal]\"}\n[REDACTED:literal]\n";
    assert!(outcome.transcript.as_str() == expected);
    let expected = [
        found("literal", 1, 4),
        found("literal", 1, 6),
        found("literal", 1, 5),
        found("literal", 2, 4),
    ];
    assert_eq!(outcome.found, expected);
}

// REQ-REDACT-004: lines are split at LF, and nothing but secrets changes in text.
#[test]
fn lines_keep_their_ends() {
    for (case, (input, output, lines)) in [
        ("", "", 0),
        ("\n", "\n", 1),
        ("\n\n", "\n\n", 2),
        ("a", "a", 1),
        ("a\r\nb\r\n", "a\r\nb\r\n", 2),
        (" \t\r\n", " \t\r\n", 1),
        ("a\rb", "a\rb", 1),
        ("{ }\n[ ]", "{}\n[]", 2),
        // Around a JSON value, CR is whitespace like any other (FORMATS section 5).
        (" [1 , 2]\r\n", "[1,2]\n", 1),
        ("[1] [2]\r\n", "[1] [2]\r\n", 1),
        ("\u{feff}{ }\n", "\u{feff}{ }\n", 1),
    ]
    .into_iter()
    .enumerate()
    {
        let outcome = stable(input, &options(&Custom::none()));
        assert!(outcome.transcript.as_str() == output, "case {case}");
        assert_eq!(outcome.lines, lines, "case {case}");
        assert_eq!(outcome.found, [], "case {case}");
    }
}

// REQ-REDACT-004, REQ-NFR-008: any bytes give text.
#[test]
fn strange_input_is_taken() {
    let none = Custom::none();
    let options = options(&none);
    let outcome = stable(b"a\xff\xfeb \xe2\x82\n\0\0\n\xc3", &options);
    let expected = "a\u{fffd}\u{fffd}b \u{fffd}\n\0\0\n\u{fffd}";
    assert!(outcome.transcript.as_str() == expected);
    // The replacement can turn a line into JSON, which is then stored as such.
    let outcome = stable(b"{ \"password\" : \"\xff\" }", &options);
    assert!(outcome.transcript.as_str() == r#"{"password":"[REDACTED:assignment]"}"#);
    assert_eq!(outcome.found, [found("assignment", 1, 3)]);
    // 1 MiB without a line feed.
    let long = "x \u{0}é".repeat(200_000);
    assert!(stable(&long, &options).transcript.as_str() == long);
    // Deeper than the reader goes: text, with its spaces.
    let deep = format!("{} {}", "[".repeat(65), "]".repeat(65));
    assert!(stable(&deep, &options).transcript.as_str() == deep);
    let deepest = format!("{} {}", "[".repeat(64), "]".repeat(64));
    let expected = "[".repeat(64) + &"]".repeat(64);
    assert!(stable(deepest, &options).transcript.as_str() == expected);
}

/// A string with `literals(&["a\u{1}bc"])` in it: no JSON until a marker takes the control character away.
const NOT_YET_JSON: &str = "\"a\u{1}bc\"";

// REQ-REDACT-004, REQ-NFR-008: FORMATS section 5. A line of more than 64 levels is text, whatever limit is passed.
#[test]
fn no_limit_of_a_caller_makes_a_deeper_line_json() {
    let custom = literals(&["a\u{1}bc"]);
    let options = Options {
        line: Limits {
            max_depth: usize::MAX,
            ..LIMITS
        },
        ..options(&custom)
    };
    // The scalar is one level deeper than the arrays. JSON loses its spaces, and text keeps them. The second line
    // is JSON only when it is read for the second time.
    for (value, stored) in [("0", "0"), (NOT_YET_JSON, "\"[REDACTED:literal]\"")] {
        for (arrays, space) in [(63, ""), (64, " "), (65, " ")] {
            let line = |value: &str, space: &str| {
                let [open, close] = ["[", "]"].map(|bracket| bracket.repeat(arrays));
                format!("{open}{space}{value}{space}{close}")
            };
            let outcome = stable(line(value, " "), &options);
            assert!(
                outcome.transcript.as_str() == line(stored, space),
                "{arrays}"
            );
        }
    }
}

// REQ-REDACT-004, REQ-NFR-008: the same with so many levels that dropping the value would overflow this stack.
#[test]
fn hostile_nesting_is_redacted_as_text_on_a_small_stack() {
    let redact_all = || {
        let custom = literals(&["a\u{1}bc"]);
        let options = Options {
            line: Limits {
                max_depth: usize::MAX,
                ..LIMITS
            },
            ..options(&custom)
        };
        for (value, stored) in [("0", "0"), (NOT_YET_JSON, "\"[REDACTED:literal]\"")] {
            for end in ["", "x"] {
                let [open, close] = ["[", "]"].map(|bracket| bracket.repeat(100_000));
                let input = format!("{open} {value}{close}{end}");
                let outcome = redact_transcript(input.as_bytes(), &options).unwrap();
                let expected = format!("{open} {stored}{close}{end}");
                assert!(outcome.transcript.as_str() == expected);
            }
        }
    };
    let small = std::thread::Builder::new().stack_size(256 * 1024);
    small.spawn(redact_all).unwrap().join().unwrap();
}

// REQ-STORE-005
#[test]
fn a_transcript_over_the_limit_is_refused_whole() {
    let custom = literals(&["wxyz"]);
    let run = |input: &str, max_bytes: usize| {
        let options = Options {
            max_bytes,
            ..options(&custom)
        };
        redact_transcript(input.as_bytes(), &options).map(|outcome| outcome.transcript.count())
    };
    assert_eq!(run("0123456789", 10), Ok(0));
    assert_eq!(run("0123456789a", 10), Err(RedactionError::InputTooLarge));
    assert_eq!(run("", 0), Ok(0));
    // The marker takes 18 bytes.
    for (input, len) in [("wxyz", 18), ("wxyz\n", 19), ("a\n\"wxyz\"\n", 23)] {
        assert_eq!(run(input, len), Ok(1), "{len}");
        assert_eq!(run(input, len - 1), Err(RedactionError::OutputTooLarge));
    }
}

// REQ-REDACT-004: everything that is stored can be read back.
#[test]
fn a_json_line_that_markers_make_too_long_is_refused() {
    let custom = literals(&["wxyz"]);
    let options = |max_bytes: usize| Options {
        custom: &custom,
        max_bytes: 1000,
        line: Limits {
            max_bytes,
            ..LIMITS
        },
    };
    let input = "{}\nwxyz wxyz wxyz wxyz\n{\"a\":\"wxyz\"}\n";
    let stored = "{\"a\":\"[REDACTED:literal]\"}";
    let outcome = stable(input, &options(stored.len()));
    assert_eq!(outcome.found.len(), 5);
    assert!(
        outcome
            .transcript
            .as_str()
            .ends_with(&format!("\n{stored}\n"))
    );
    for max_bytes in [12, stored.len() - 1] {
        let refused = redact_transcript(input.as_bytes(), &options(max_bytes));
        assert_eq!(refused.err(), Some(RedactionError::LineTooLong { line: 3 }));
    }
    // One byte less, and the line is text from the start.
    let outcome = stable(input, &options(11));
    assert!(
        outcome
            .transcript
            .as_str()
            .ends_with(&format!("\n{stored}\n"))
    );
}

// REQ-REDACT-004: a line that becomes JSON when its secrets are replaced is stored as JSON.
#[test]
fn a_line_that_becomes_json_is_stored_as_json() {
    let secret = format!("gh{}_{}", "p", "a1B2".repeat(14));
    assert_eq!(secret.len(), 60);
    let none = Custom::none();
    let mut line = format!(r#"{{"a" : "{secret}", "password": "\u0061", "b":""#);
    line.push_str(&"x".repeat(210 - 2 - line.len()));
    line.push_str("\"}");
    assert_eq!(line.len(), 210);
    let options = Options {
        custom: &none,
        max_bytes: 1000,
        line: Limits {
            max_bytes: 200,
            ..LIMITS
        },
    };
    let outcome = stable(format!("{line}\n"), &options);
    let expected = [found("github-token", 1, 60), found("assignment", 1, 6)];
    assert_eq!(outcome.found, expected);
    let output = outcome.transcript.as_str().trim_end();
    assert!(output.starts_with(
        r#"{"a":"[REDACTED:github-token]","password":"[REDACTED:assignment]","b":"x"#
    ));
    assert!(write(&parse(output.as_bytes(), options.line).unwrap()) == output);

    // It becomes JSON, and the text rules did not see what the rules for JSON see.
    let custom = literals(&["\"\t\t\""]);
    let options = self::options(&custom);
    let outcome = stable(
        "{ \"pass\\u0077ord\":\"\\u0061 b\" , \"x\":\"\"\t\t\"\"}",
        &options,
    );
    let output = r#"{"password":"[REDACTED:assignment]","x":"[REDACTED:literal]"}"#;
    assert!(outcome.transcript.as_str() == output);
    let expected = [found("literal", 1, 4), found("assignment", 1, 3)];
    assert_eq!(outcome.found, expected);
}

// REQ-REDACT-004: a known limit that DETECTORS section 6 states, not a wish. A line over the reader's limit is searched
// as text first. When that takes the name of an environment entry, the JSON rules no longer see a name in it, and the
// value stays.
#[test]
fn known_limit_a_replaced_name_no_longer_gives_its_value_away() {
    let name = format!("{}_PASSWORD", "A".repeat(60));
    let filler = "b".repeat(60);
    let custom = literals(&[&name, &filler]);
    let line = |name: &str, value: &str, note: &str| {
        format!(r#"{{"name":"{name}","value":"{value}","note":"{note}"}}"#)
    };
    let store = |input: &str, max_bytes: usize| {
        let options = Options {
            line: Limits {
                max_bytes,
                ..LIMITS
            },
            ..options(&custom)
        };
        stable(input, &options).transcript
    };
    let (literal, value) = ("[REDACTED:literal]", "[REDACTED:assignment]");

    let input = line(&name, "abc", "");
    let kept = store(&input, input.len() - 1);
    assert!(kept.as_str() == line(literal, "abc", ""));
    // One byte more, and the line is JSON from the start.
    let gone = store(&input, input.len());
    assert!(gone.as_str() == line(literal, value, ""));
    // The limit is about the name alone: when another literal is replaced in the text, the value goes.
    let input = line("DB_PASSWORD", "abc", &filler);
    let gone = store(&input, input.len() - 1);
    assert!(gone.as_str() == line("DB_PASSWORD", value, literal));
}

// REQ-REDACT-004: DETECTORS section 1, replacing one secret never makes another match.
#[test]
fn markers_do_not_uncover_matches() {
    let custom = literals(&["wxyz", "q[REDACTED"]);
    let options = options(&custom);
    let access = format!("AK{}{}", "IA", "A1B2".repeat(4));
    let marker = "[REDACTED:literal]";
    for (case, (input, output)) in [
        ("qwxyz".to_string(), format!("q{marker}")),
        ("q[REDACTED:jwt]".to_string(), "q[REDACTED:jwt]".to_string()),
        ("q[REDACTED".to_string(), marker.to_string()),
        // No left boundary: not before, because of the letter, and not after, because of the marker.
        (format!("wxyz{access}"), format!("{marker}{access}")),
        (format!("{marker}{access}"), format!("{marker}{access}")),
        (
            format!("wxyz {access}"),
            format!("{marker} [REDACTED:aws-access-key]"),
        ),
        (
            "password=ab[REDACTED:jwt]".to_string(),
            "password=[REDACTED:assignment][REDACTED:jwt]".to_string(),
        ),
        (
            "password=abwxyzcd".to_string(),
            "password=[REDACTED:assignment]".to_string(),
        ),
        (
            "password=wxyz".to_string(),
            "password=[REDACTED:assignment]".to_string(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let outcome = stable(&input, &options);
        assert!(outcome.transcript.as_str() == output, "case {case}");
        let in_json = stable(format!("[\"{input}\"]"), &options);
        let expected = format!("[\"{output}\"]");
        assert!(in_json.transcript.as_str() == expected, "case {case}");
        let text = redact_text(&input, &custom).unwrap();
        assert!(text.as_str() == output, "case {case}");
    }
}

// REQ-REDACT-004: a literal that swallows a part of an opening or of a closing quote (DETECTORS section 1, the two
// families of docs/plan/reviews/detectors-v2.md), for every number of backslashes and every such literal.
#[test]
fn a_literal_can_swallow_a_quote() {
    let mut cases = 0;
    for quote in ['"', '\'', '`'] {
        for n in 0..=7 {
            let quote = format!("{}{quote}", "\\".repeat(n));
            for (name, value) in [
                ("token=", "abcdefg"),
                ("token: ", "true"),
                ("x token=", "$NAME"),
                ("token=", "<a b>"),
                ("--token ", "${A}"),
                ("authorization=", "abcdefg"),
                ("authorization: ", "Bearer abc"),
                ("authorization: ", "Bearer $NAME"),
            ] {
                let text = format!("{name}{quote}{value}{quote}xyz");
                let opening = name.len()..name.len() + quote.len();
                let closing = text.len() - 3 - quote.len()..text.len() - 3;
                for start in 0..text.len() - 3 {
                    // Those that end one byte before the quote are here too: the marker then touches it.
                    for end in start + 4..=text.len().min(start + 10) {
                        let touches = |place: &std::ops::Range<usize>| {
                            start <= place.end && place.start <= end
                        };
                        if !touches(&opening) && !touches(&closing) {
                            continue;
                        }
                        let custom = literals(&[&text[start..end]]);
                        let once = redact_text(&text, &custom).unwrap();
                        let twice = redact_text(once.as_str(), &custom).unwrap();
                        assert!(once.as_bytes() == twice.as_bytes(), "{n}");
                        assert_eq!(twice.count(), 0, "{n} {start} {end}");
                        cases += 1;
                    }
                }
            }
        }
    }
    assert!(cases > 10_000, "{cases}");
    // The inputs of that review, with what the first pass gives.
    for (input, literal, output) in [
        (r#"token=\"abcd"#, r#""abc"#, r"token=\[REDACTED:literal]"),
        (
            r#"authorization=\"abcd"#,
            r#""abc"#,
            r"authorization=\[REDACTED:literal]",
        ),
        (
            r#"token=\\\\"abcd"#,
            r#"\\\""#,
            r"token=\[REDACTED:literal]",
        ),
        (
            r#"token=\"true\"xyz"#,
            r#""xyz"#,
            r#"token=\"true\[REDACTED:literal]"#,
        ),
    ] {
        let custom = literals(&[literal]);
        let once = redact_text(input, &custom).unwrap();
        assert!(once.as_str() == output);
        assert!(redact_text(output, &custom).unwrap().as_str() == output);
    }
}

/// Tries every literal of `lens` bytes that shares a byte with `place` in `text`, and gives their number.
fn every_literal_is_stable(
    text: &str,
    place: std::ops::Range<usize>,
    lens: std::ops::RangeInclusive<usize>,
) -> usize {
    let mut cases = 0;
    for start in (place.start + 1).saturating_sub(*lens.end())..place.end {
        for end in lens.clone().map(|len| start + len) {
            if end <= place.start || end > text.len() {
                continue;
            }
            let custom = literals(&[&text[start..end]]);
            let once = redact_text(text, &custom).unwrap();
            let twice = redact_text(once.as_str(), &custom).unwrap();
            assert!(once.as_bytes() == twice.as_bytes(), "{start} {end}");
            assert_eq!(twice.count(), 0, "{start} {end}");
            cases += 1;
        }
    }
    cases
}

// REQ-REDACT-002, REQ-REDACT-004: a line ends before the first CR or LF, so no CR is left in a value whose line break
// a literal takes (DETECTORS section 1).
#[test]
fn a_literal_can_swallow_a_line_break() {
    let none = Custom::none();
    let kept = [
        "",
        "true",
        "FALSE",
        "null",
        "none",
        "nil",
        "undefined",
        "required",
        "optional",
        "string",
        "await",
        "new",
        "$NAME",
        "%NAME%",
        "<a b>",
        "$(a b",
        "{{ a",
        "${NAME}",
        "${NAME:-}",
    ];
    let mut cases = 0;
    for quote in ['"', '\'', '`'] {
        for n in 0..=7 {
            let before = format!("token={}{quote}", "\\".repeat(n));
            for line_break in ["\r\n", "\r", "\n", "\r\r\n"] {
                for (case, value) in kept.into_iter().enumerate() {
                    let text = format!("{before}{value}{line_break}abcd");
                    assert_eq!(redact_text(&text, &none).unwrap().count(), 0, "case {case}");
                    let start = before.len() + value.len();
                    let place = start..start + line_break.len();
                    // A literal that starts in the line break leaves the value alone.
                    for at in place.clone() {
                        let custom = literals(&[&text[at..]]);
                        let once = redact_text(&text, &custom).unwrap();
                        assert!(once.as_str() == format!("{}[REDACTED:literal]", &text[..at]));
                    }
                    cases += every_literal_is_stable(&text, place, 4..=7);
                }
                let text = format!("{before}abc{line_break}abcd");
                let expected = format!("{before}[REDACTED:assignment]{line_break}abcd");
                assert!(redact_text(&text, &none).unwrap().as_str() == expected);
                let start = before.len() + 3;
                cases += every_literal_is_stable(&text, start..start + line_break.len(), 4..=7);
            }
        }
    }
    assert!(cases > 10_000, "{cases}");
    // A line of text keeps its CR.
    for (line, output) in [
        ("password=\"abc\r\n", "password=\"[REDACTED:assignment]\r\n"),
        ("password=\"true\r\n", "password=\"true\r\n"),
    ] {
        assert!(stable(line, &options(&none)).transcript.as_str() == output);
    }
}

// REQ-REDACT-002, REQ-REDACT-004: a literal takes the start of the line, and a value to the end of the word becomes an
// unquoted one (DETECTORS section 3).
#[test]
fn a_literal_can_swallow_the_start_of_a_line() {
    let none = Custom::none();
    let marker = "[REDACTED:jwt]";
    let mut cases = 0;
    // What a value starts with, and whether it is left alone when a stopper follows and later a marker.
    for (case, (value, is_kept)) in [
        ("$", false),
        ("%", false),
        ("<", true),
        ("{", false),
        ("$1", false),
        ("%A", false),
        ("{a", false),
        ("$A", true),
        ("%A%", true),
        ("$(", true),
        ("{{", true),
        ("${", true),
        ("${A", true),
        ("${A:-", true),
        ("${A:-b", false),
    ]
    .into_iter()
    .enumerate()
    {
        for stopper in ["\"", "'", "`", ";", ",", "&", ")", "}", "]", "<", ">"] {
            for start in ["a b\nexport ", "a b\n ", "a b\r\n\texport \t", "\n\n   "] {
                let line_break = start.rfind('\n').unwrap();
                let place = line_break..line_break + 1;
                let before = format!("{start}TOKEN=");
                for rest in ["", "xy"] {
                    let text = format!("{before}{value}{stopper}{rest}{marker}");
                    let expected = if is_kept {
                        text.clone()
                    } else {
                        format!("{before}[REDACTED:assignment]{marker}")
                    };
                    let once = redact_text(&text, &none).unwrap();
                    assert!(once.as_str() == expected, "case {case} before {stopper}");
                    cases += every_literal_is_stable(&text, place.clone(), 4..=12);
                    // Without the marker.
                    let text = format!("{before}{value}{stopper}{rest}\n");
                    cases += every_literal_is_stable(&text, place.clone(), 4..=12);
                }
            }
        }
    }
    assert!(cases > 10_000, "{cases}");
}

// REQ-REDACT-001
#[test]
fn a_text_is_one_unit() {
    let block = format!(
        "-----BEGIN {0} KEY-----\nabc\n-----END {0} KEY-----",
        "PRIVATE"
    );
    let text = format!("a\n{block}\n{{\"password\": \"hunter2\"}}\r\n");
    let redacted = redact_text(&text, &Custom::none()).unwrap();
    let expected = "a\n[REDACTED:private-key]\n{\"password\": \"[REDACTED:assignment]\"}\r\n";
    assert!(redacted.as_str() == expected);
    assert_eq!(redacted.count(), 2);
    assert!(
        redact_text("", &Custom::none())
            .unwrap()
            .as_str()
            .is_empty()
    );
}

// REQ-NFR-006
#[test]
fn errors_say_what_to_do() {
    for (error, text) in [
        (RedactionError::InputTooLarge, "register.maxTranscriptBytes"),
        (
            RedactionError::OutputTooLarge,
            "register.maxTranscriptBytes",
        ),
        (RedactionError::LineTooLong { line: 7 }, "line 7"),
        (RedactionError::Internal("jwt"), "(jwt)"),
    ] {
        assert!(error.to_string().contains(text), "{error}");
    }
}
