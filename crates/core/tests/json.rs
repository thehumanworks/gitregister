//! The behaviour of `register_core::json`, by example.

use register_core::json::{Json, JsonError, Limits, parse, write, write_string};

const LIMITS: Limits = Limits::TRANSCRIPT_LINE;

fn read(text: &str) -> Json {
    parse(text.as_bytes(), LIMITS).unwrap_or_else(|error| panic!("{text:?}: {error}"))
}

fn string(text: &str) -> Json {
    Json::String(text.to_string())
}

fn number(text: &str) -> Json {
    Json::Number(text.to_string())
}

fn array(items: &[Json]) -> Json {
    Json::Array(items.to_vec())
}

fn object(members: &[(&str, Json)]) -> Json {
    Json::Object(
        members
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect(),
    )
}

fn nested(depth: usize) -> String {
    "[".repeat(depth) + &"]".repeat(depth)
}

// REQ-NFR-008
#[test]
fn accepted_inputs_give_the_expected_values() {
    let accepted = [
        ("null", Json::Null),
        ("true", Json::Bool(true)),
        ("false", Json::Bool(false)),
        (" \t\r\n null \t\r\n", Json::Null),
        // Numbers keep their text.
        ("0", number("0")),
        ("-0", number("-0")),
        ("7", number("7")),
        ("-120", number("-120")),
        ("1.5", number("1.5")),
        ("1.0", number("1.0")),
        ("0.00", number("0.00")),
        ("1e10", number("1e10")),
        ("1E+2", number("1E+2")),
        ("0e0", number("0e0")),
        ("1e007", number("1e007")),
        ("-1.50e-3", number("-1.50e-3")),
        ("1e999999", number("1e999999")),
        (
            "123456789012345678901234567890",
            number("123456789012345678901234567890"),
        ),
        // Strings.
        (r#""""#, string("")),
        (r#""plain text""#, string("plain text")),
        (r#""\"""#, string("\"")),
        (r#""\\""#, string("\\")),
        (r#""\/""#, string("/")),
        (r#""/""#, string("/")),
        (r#""\b""#, string("\u{8}")),
        (r#""\f""#, string("\u{c}")),
        (r#""\n""#, string("\n")),
        (r#""\r""#, string("\r")),
        (r#""\t""#, string("\t")),
        (r#""\\n""#, string("\\n")),
        (r#""a\nb\tc""#, string("a\nb\tc")),
        (r#""\u0041""#, string("A")),
        (r#""\u00e9\u00E9""#, string("éé")),
        (r#""\uabCD""#, string("\u{abcd}")),
        (r#""\u0000""#, string("\0")),
        (r#""\u001f""#, string("\u{1f}")),
        (r#""\u00411""#, string("A1")),
        (r#""\ud7ff\ue000""#, string("\u{d7ff}\u{e000}")),
        (r#""\uffff""#, string("\u{ffff}")),
        (r#""\ud83d\ude00""#, string("\u{1f600}")),
        (r#""\uD83D\uDE00""#, string("\u{1f600}")),
        (r#""\ud800\udc00""#, string("\u{10000}")),
        (r#""\udbff\udfff""#, string("\u{10ffff}")),
        (r#""x\ud83d\ude00y""#, string("x\u{1f600}y")),
        ("\"é😀\u{2028}\u{7f}\"", string("é😀\u{2028}\u{7f}")),
        ("\"\u{feff}\"", string("\u{feff}")),
        (r#""// [1,] {""#, string("// [1,] {")),
        // Containers.
        ("[]", array(&[])),
        ("[ \n]", array(&[])),
        ("{}", object(&[])),
        ("{\t}", object(&[])),
        ("[1]", array(&[number("1")])),
        ("[[],{}]", array(&[array(&[]), object(&[])])),
        (
            " [ 1 , \"a\" , null ] ",
            array(&[number("1"), string("a"), Json::Null]),
        ),
        ("[[1],2]", array(&[array(&[number("1")]), number("2")])),
        (
            " { \"a\" : 1 , \"b\" : [ true ] } ",
            object(&[("a", number("1")), ("b", array(&[Json::Bool(true)]))]),
        ),
        (r#"{"":{}}"#, object(&[("", object(&[]))])),
        (r#"{"\u0061\n":0}"#, object(&[("a\n", number("0"))])),
        (
            r#"{"a":{"b":{}},"c":1}"#,
            object(&[("a", object(&[("b", object(&[]))])), ("c", number("1"))]),
        ),
    ];
    assert!(accepted.len() >= 40);
    for (text, expected) in accepted {
        assert_eq!(parse(text.as_bytes(), LIMITS), Ok(expected), "{text:?}");
    }
}

// REQ-NFR-008
#[test]
fn rejected_inputs_give_the_problem_and_its_offset() {
    use JsonError::*;
    let rejected: &[(&[u8], JsonError)] = &[
        // No value, or not all of it.
        (b"", UnexpectedEnd(0)),
        (b" \t\r\n", UnexpectedEnd(4)),
        (b"[", UnexpectedEnd(1)),
        (b"[1", UnexpectedEnd(2)),
        (b"[1,", UnexpectedEnd(3)),
        (b"[[]", UnexpectedEnd(3)),
        (b"{", UnexpectedEnd(1)),
        (b"{\"a\"", UnexpectedEnd(4)),
        (b"{\"a\":", UnexpectedEnd(5)),
        (b"{\"a\":1", UnexpectedEnd(6)),
        (b"{\"a\":1,", UnexpectedEnd(7)),
        (b"\"", UnexpectedEnd(1)),
        (b"\"abc", UnexpectedEnd(4)),
        (b"\"abc\\", UnexpectedEnd(5)),
        (b"\"abc\\\"", UnexpectedEnd(6)),
        (b"-", UnexpectedEnd(1)),
        (b"1.", UnexpectedEnd(2)),
        (b"1e", UnexpectedEnd(2)),
        (b"1e+", UnexpectedEnd(3)),
        // Numbers.
        (b"01", TrailingData(1)),
        (b"-01", TrailingData(2)),
        (b"[00]", ExpectedCommaOrEnd(2)),
        (b"+1", ExpectedValue(0)),
        (b".5", ExpectedValue(0)),
        (b"-.5", InvalidNumber(1)),
        (b"--1", InvalidNumber(1)),
        (b"- 1", InvalidNumber(1)),
        (b"[1.]", InvalidNumber(3)),
        (b"1.e3", InvalidNumber(2)),
        (b"[1e]", InvalidNumber(3)),
        (b"[1e-]", InvalidNumber(4)),
        (b"1e+-2", InvalidNumber(3)),
        (b"1e2.5", TrailingData(3)),
        (b"1.2.3", TrailingData(3)),
        (b"0x10", TrailingData(1)),
        (b"1_000", TrailingData(1)),
        (b"1f", TrailingData(1)),
        (b"NaN", ExpectedValue(0)),
        (b"Infinity", ExpectedValue(0)),
        (b"-Infinity", InvalidNumber(1)),
        ("１".as_bytes(), ExpectedValue(0)),
        // Names of other languages, and misspelt ones.
        (b"nul", ExpectedValue(0)),
        (b"nulll", TrailingData(4)),
        (b"True", ExpectedValue(0)),
        (b"undefined", ExpectedValue(0)),
        // Containers.
        (b"[1,]", ExpectedValue(3)),
        (b"[,1]", ExpectedValue(1)),
        (b"[1,,2]", ExpectedValue(3)),
        (b"[1 2]", ExpectedCommaOrEnd(3)),
        (b"[1}", ExpectedCommaOrEnd(2)),
        (b"[1:2]", ExpectedCommaOrEnd(2)),
        (b"]", ExpectedValue(0)),
        (b"}", ExpectedValue(0)),
        (b"{\"a\":1,}", ExpectedKey(7)),
        (b"{,}", ExpectedKey(1)),
        (b"{a:1}", ExpectedKey(1)),
        (b"{1:1}", ExpectedKey(1)),
        (b"{\"a\" 1}", ExpectedColon(5)),
        (b"{\"a\"}", ExpectedColon(4)),
        (b"{\"a\",1}", ExpectedColon(4)),
        (b"{\"a\":}", ExpectedValue(5)),
        (b"{\"a\"::1}", ExpectedValue(5)),
        (b"{\"a\":1 \"b\":2}", ExpectedCommaOrEnd(7)),
        (b"{\"a\":1]", ExpectedCommaOrEnd(6)),
        // Strings.
        (b"'a'", ExpectedValue(0)),
        (b"{'a':1}", ExpectedKey(1)),
        (b"\"a\nb\"", ControlCharacter(2)),
        (b"\"a\tb\"", ControlCharacter(2)),
        (b"\"\0\"", ControlCharacter(1)),
        (b"\"\x1f\"", ControlCharacter(1)),
        (b"\"a\\x41\"", InvalidEscape(2)),
        (b"\"\\'\"", InvalidEscape(1)),
        (b"\"\\N\"", InvalidEscape(1)),
        (b"\"\\\n\"", InvalidEscape(1)),
        ("\"\\é\"".as_bytes(), InvalidEscape(1)),
        (b"\"\\u12\"", InvalidEscape(1)),
        (b"\"\\u12", InvalidEscape(1)),
        (b"\"\\u12g4\"", InvalidEscape(1)),
        (b"\"\\u+123\"", InvalidEscape(1)),
        (b"\"\\U0041\"", InvalidEscape(1)),
        ("\"\\u004é\"".as_bytes(), InvalidEscape(1)),
        (b"\"a\\ud83d\"", LoneSurrogate(2)),
        (b"\"\\ud83dx\"", LoneSurrogate(1)),
        (b"\"\\ud83d\\n\"", LoneSurrogate(1)),
        (b"\"\\ud83d\\u0041\"", LoneSurrogate(1)),
        (b"\"\\ud83d\\ud83d\"", LoneSurrogate(1)),
        (b"\"\\ude00\"", LoneSurrogate(1)),
        (b"\"\\ude00\\ud83d\"", LoneSurrogate(1)),
        (b"\"\\ud83d\\u00\"", InvalidEscape(7)),
        // Bytes that are not UTF-8, or that JSON does not know as whitespace.
        (b"\"\xff\"", InvalidUtf8(1)),
        (b"\"a\x80\"", InvalidUtf8(2)),
        (b"\"\xc3\"", InvalidUtf8(1)),
        (b"\"\xe2\x82\"", InvalidUtf8(1)),
        (b"\"\xc0\xaf\"", InvalidUtf8(1)),
        (b"\"\xe0\x80\xaf\"", InvalidUtf8(1)),
        (b"\"\xf0\x80\x80\xaf\"", InvalidUtf8(1)),
        (b"\"\xed\xa0\xbd\"", InvalidUtf8(1)),
        (b"\"\xf4\x90\x80\x80\"", InvalidUtf8(1)),
        (b"1 \xff", InvalidUtf8(2)),
        (b"\xef\xbb\xbf1", ByteOrderMark(0)),
        (b"\xff\xfe1\0", InvalidUtf8(0)),
        (b"1\0", TrailingData(1)),
        (b"\x0b1", ExpectedValue(0)),
        ("\u{a0}1".as_bytes(), ExpectedValue(0)),
        // Comments, and more than one value.
        (b"// a\n1", ExpectedValue(0)),
        (b"[1/* a */]", ExpectedCommaOrEnd(2)),
        (b"1 # a", TrailingData(2)),
        (b"1 2", TrailingData(2)),
        (b"{}{}", TrailingData(2)),
        (b"{}\n{}", TrailingData(3)),
        (b"[]]", TrailingData(2)),
        (b"null,", TrailingData(4)),
    ];
    assert!(rejected.len() >= 60);
    for (bytes, expected) in rejected {
        let text = String::from_utf8_lossy(bytes);
        assert_eq!(parse(bytes, LIMITS), Err(expected.clone()), "{text:?}");
    }
}

// REQ-NFR-008: each ASCII character after a backslash, as a raw string character and as whitespace.
#[test]
fn every_ascii_character_is_taken_only_where_the_grammar_allows_it() {
    for byte in 0..0x80u8 {
        let c = char::from(byte);
        let escaped = parse(format!("\"\\{c}\"").as_bytes(), LIMITS);
        match c {
            '"' | '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't' => assert!(escaped.is_ok(), "{c:?}"),
            _ => assert_eq!(escaped, Err(JsonError::InvalidEscape(1)), "{c:?}"),
        }
        let raw = parse(format!("\"{c}_\"").as_bytes(), LIMITS);
        assert_eq!(
            raw.is_ok(),
            !matches!(c, '\0'..='\x1f' | '"' | '\\'),
            "{c:?}"
        );
        let around = parse(format!("{c}[{c}]{c}").as_bytes(), LIMITS);
        assert_eq!(
            around.is_ok(),
            matches!(c, ' ' | '\t' | '\n' | '\r'),
            "{c:?}"
        );
    }
}

// REQ-REDACT-004 (same structure): order and duplicate keys survive.
#[test]
fn members_keep_their_order_and_duplicates() {
    let text = r#"{"b":1,"a":2,"b":3}"#;
    let value = read(text);
    let members = [("b", number("1")), ("a", number("2")), ("b", number("3"))];
    assert_eq!(value, object(&members));
    assert_eq!(value.get("b"), Some(&number("1")));
    assert_eq!(write(&value), text);
}

// REQ-REDACT-004 (same structure): numbers survive as written.
#[test]
fn numbers_keep_their_text_and_convert_only_when_plain() {
    let text = "[1.0,1e3,-0,10000000000000000000000,42,-7]";
    let value = read(text);
    assert_eq!(write(&value), text);
    let items = value.as_array().unwrap();
    let unsigned: Vec<_> = items.iter().map(Json::as_u64).collect();
    let signed: Vec<_> = items.iter().map(Json::as_i64).collect();
    assert_eq!(unsigned, [None, None, None, None, Some(42), None]);
    assert_eq!(signed, [None, None, Some(0), None, Some(42), Some(-7)]);
}

// REQ-NFR-008
#[test]
fn integers_convert_up_to_the_ends_of_their_range() {
    assert_eq!(read("18446744073709551615").as_u64(), Some(u64::MAX));
    assert_eq!(read("18446744073709551616").as_u64(), None);
    assert_eq!(read("9223372036854775807").as_i64(), Some(i64::MAX));
    assert_eq!(read("9223372036854775808").as_i64(), None);
    assert_eq!(read("-9223372036854775808").as_i64(), Some(i64::MIN));
    assert_eq!(read("-9223372036854775809").as_i64(), None);
}

// REQ-NFR-008
#[test]
fn accessors_answer_only_for_their_own_kind() {
    let values = ["null", "true", "1", r#""1""#, "[1]", r#"{"1":1}"#].map(read);
    let kinds = |has: fn(&Json) -> bool| values.each_ref().map(has);
    let only = |index: usize| std::array::from_fn(|other| other == index);
    assert_eq!(kinds(|value| value.as_bool() == Some(true)), only(1));
    assert_eq!(kinds(|value| value.as_u64() == Some(1)), only(2));
    assert_eq!(kinds(|value| value.as_i64() == Some(1)), only(2));
    assert_eq!(kinds(|value| value.as_str() == Some("1")), only(3));
    assert_eq!(kinds(|value| value.as_array().is_some()), only(4));
    assert_eq!(kinds(|value| value.as_object().is_some()), only(5));
    assert_eq!(kinds(|value| value.get("1").is_some()), only(5));
    assert_eq!(read("false").as_bool(), Some(false));
    assert_eq!(read(r#"{"a":1}"#).get("b"), None);
}

// REQ-NFR-008
#[test]
fn nesting_stops_at_the_limit() {
    assert!(parse(nested(64).as_bytes(), LIMITS).is_ok());
    assert_eq!(
        parse(nested(65).as_bytes(), LIMITS),
        Err(JsonError::TooDeep(64))
    );
    // A scalar has a depth too: one more than its container's.
    let around = |depth: usize| "{\"a\":".repeat(depth) + "1" + &"}".repeat(depth);
    assert!(parse(around(63).as_bytes(), LIMITS).is_ok());
    assert_eq!(
        parse(around(64).as_bytes(), LIMITS),
        Err(JsonError::TooDeep(5 * 64))
    );
    // Containers next to each other are not nested.
    let wide = format!("[{}1]", "[[]],".repeat(1000));
    let three = Limits {
        max_depth: 3,
        ..LIMITS
    };
    assert!(parse(wide.as_bytes(), three).is_ok());
    assert!(
        parse(
            b"1",
            Limits {
                max_depth: 1,
                ..LIMITS
            }
        )
        .is_ok()
    );
    assert_eq!(
        parse(
            b"1",
            Limits {
                max_depth: 0,
                ..LIMITS
            }
        ),
        Err(JsonError::TooDeep(0))
    );
}

// REQ-NFR-008
#[test]
fn hostile_nesting_is_refused_without_reading_on() {
    for open in ["[", "{\"\":", "[{\"\":"] {
        let text = open.repeat(100_000);
        assert!(matches!(parse(text.as_bytes(), LIMITS), Err(JsonError::TooDeep(at)) if at < 400));
    }
}

// REQ-NFR-008: FORMATS section 5. Dropping a value recurses, so no caller can ask for a deeper one.
#[test]
fn no_limit_of_a_caller_allows_more_than_64_levels() {
    for max_depth in [65, 1_000, usize::MAX] {
        let limits = Limits {
            max_depth,
            ..LIMITS
        };
        let deepest = parse(nested(64).as_bytes(), limits).unwrap();
        assert_eq!(write(&deepest), nested(64));
        assert_eq!(
            parse(nested(65).as_bytes(), limits),
            Err(JsonError::TooDeep(64))
        );
        let around = |depth: usize| "{\"a\":".repeat(depth) + "1" + &"}".repeat(depth);
        assert!(parse(around(63).as_bytes(), limits).is_ok());
        assert_eq!(
            parse(around(64).as_bytes(), limits),
            Err(JsonError::TooDeep(5 * 64))
        );
    }
}

// REQ-NFR-008: the same with so many levels that dropping the value would overflow this stack.
#[test]
fn hostile_nesting_is_refused_on_a_small_stack_whatever_limit_is_passed() {
    let refuse_all = || {
        let limits = Limits {
            max_depth: usize::MAX,
            ..LIMITS
        };
        for (open, close) in [("[", "]"), ("{\"\":", "}"), ("[{\"\":", "}]")] {
            for value in ["", "0"] {
                for end in [close, ""] {
                    for trailing in ["", "x"] {
                        let [open, end] = [open, end].map(|piece| piece.repeat(100_000));
                        let text = open + value + &end + trailing;
                        let refused = parse(text.as_bytes(), limits);
                        assert!(matches!(refused, Err(JsonError::TooDeep(at)) if at < 400));
                    }
                }
            }
        }
    };
    let small = std::thread::Builder::new().stack_size(256 * 1024);
    small.spawn(refuse_all).unwrap().join().unwrap();
}

// REQ-NFR-008
#[test]
fn input_longer_than_the_limit_is_refused() {
    assert_eq!(
        LIMITS,
        Limits {
            max_bytes: 8_388_608,
            max_depth: 64
        }
    );
    let line = |len: usize| format!("\"{}\"", "a".repeat(len - 2));
    assert!(parse(line(LIMITS.max_bytes).as_bytes(), LIMITS).is_ok());
    let refused = parse(line(LIMITS.max_bytes + 1).as_bytes(), LIMITS);
    assert_eq!(refused, Err(JsonError::TooLong(LIMITS.max_bytes)));
    // The length comes first: nothing of a long input is looked at, and whitespace counts.
    let four = Limits {
        max_bytes: 4,
        ..LIMITS
    };
    assert!(parse(b"null", four).is_ok());
    assert_eq!(parse(b"null ", four), Err(JsonError::TooLong(4)));
    assert_eq!(
        parse(b"\xff\xff\xff\xff\xff", four),
        Err(JsonError::TooLong(4))
    );
}

// REQ-NFR-008
#[test]
fn errors_say_what_and_where_but_show_no_input() {
    let error = parse(br#"{"password":"hunter2" "x"}"#, LIMITS).unwrap_err();
    assert_eq!(
        error.to_string(),
        "invalid JSON: expected a comma or the closing bracket (byte offset 22)"
    );
    assert_eq!(format!("{error:?}"), "ExpectedCommaOrEnd(22)");
    let error = parse(b"\"\xff\"", LIMITS).unwrap_err();
    assert_eq!(error.to_string(), "invalid JSON: not UTF-8 (byte offset 1)");
}

// REQ-REDACT-004 (valid JSON): the escaping of FORMATS section 5.
#[test]
fn strings_are_written_with_the_fewest_escapes() {
    let mut out = String::from("x");
    write_string("a\"b\\c/\u{7f}\u{80}é\u{2028}😀", &mut out);
    assert_eq!(out, "x\"a\\\"b\\\\c/\u{7f}\u{80}é\u{2028}😀\"");
    for byte in 0..0x20u8 {
        let mut out = String::new();
        write_string(&char::from(byte).to_string(), &mut out);
        let escape = match byte {
            0x08 => "\\b".to_string(),
            0x0c => "\\f".to_string(),
            b'\n' => "\\n".to_string(),
            b'\r' => "\\r".to_string(),
            b'\t' => "\\t".to_string(),
            _ => format!("\\u{byte:04x}"),
        };
        assert_eq!(out, format!("\"{escape}\""));
    }
    let mut out = String::new();
    write_string("", &mut out);
    assert_eq!(out, "\"\"");
}

// REQ-REDACT-004 (same structure): compact form, whatever the layout was.
#[test]
fn values_are_written_without_whitespace() {
    let text = " { \"a\" : [ 1 , [ ] , { } , [ [ 2 ] , 3 ] ] , \"\\u000A\\/\" : { \"b\" : null } , \"c\" : [ true , false ] } ";
    let written = r#"{"a":[1,[],{},[[2],3]],"\n/":{"b":null},"c":[true,false]}"#;
    assert_eq!(write(&read(text)), written);
    assert_eq!(write(&read(written)), written);
}

// REQ-NFR-008
#[test]
fn the_deepest_value_is_written_back() {
    let text = nested(64);
    assert_eq!(write(&read(&text)), text);
}

// REQ-NFR-008: the examples of FORMATS section 5.1.
#[test]
fn generic_transcript_lines_can_be_read() {
    let header = read(
        r#"{"gitregister":"transcript","v":1,"provider":"my-agent","session":"run_42","agent":"My Agent","model":"m-1","client":"cli","version":"0.3","cwd":"/work/project"}"#,
    );
    assert_eq!(header.get("gitregister"), Some(&string("transcript")));
    assert_eq!(header.get("v").and_then(Json::as_u64), Some(1));
    assert_eq!(header.get("session"), Some(&string("run_42")));
    assert_eq!(header.get("kind"), None);

    let entries = [
        (
            r#"{"kind":"prompt","at":"2026-09-29T17:38:18Z","text":"Pick up issue 1."}"#,
            "prompt",
            None,
        ),
        (
            r#"{"kind":"tool","at":"2026-09-29T17:38:23Z","end":"2026-09-29T17:38:24Z","tool":{"name":"Bash","args":{"command":"git commit -m x"},"result":"[main 3f78685] x","status":"success"},"shell":true,"cwd":"/work/project"}"#,
            "tool",
            Some("Bash"),
        ),
        (
            r#"{"kind":"tool","at":"2026-09-29T17:38:30Z","tool":{"name":"Edit","args":{"path":"src/a.rs"},"status":"success"},"files":["/work/project/src/a.rs"]}"#,
            "tool",
            Some("Edit"),
        ),
        (
            r#"{"kind":"response","at":"2026-09-29T17:39:12Z","text":"Done.","tokens":1200}"#,
            "response",
            None,
        ),
    ];
    for (line, kind, tool) in entries {
        let entry = read(line);
        assert_eq!(entry.get("kind").and_then(Json::as_str), Some(kind));
        let name = entry.get("tool").and_then(|tool| tool.get("name"));
        assert_eq!(name.and_then(Json::as_str), tool);
        assert_eq!(write(&entry), line);
    }
}

// REQ-NFR-004, REQ-REDACT-004: find the same line ends even in malformed UTF-8.
#[test]
fn transcript_lines_keep_every_byte_through_the_line_feed() {
    for first in 0..65 {
        for second in 0..65 {
            let mut bytes = vec![0xff; first];
            bytes.extend_from_slice(b"\r\n\n");
            bytes.extend(vec![0x80; second]);
            bytes.push(b'\n');
            bytes.extend_from_slice(&b"last"[..second % 5]);
            let expected = bytes.split_inclusive(|byte| *byte == b'\n');
            assert!(register_core::json::lines(&bytes).eq(expected));
        }
    }
    assert!(register_core::json::lines(b"").next().is_none());
}

// REQ-REDACT-004, REQ-NFR-008: every possible position of a special byte,
// including just after a multi-byte code point or an escape.
#[test]
fn long_strings_stop_at_the_first_quote_escape_or_control_byte() {
    for n in 0..65 {
        let prefix = "é😀".repeat(n / 6) + &"a".repeat(n % 6);
        let padding = "x".repeat(32);
        for byte in 0..=127u8 {
            let ch = char::from(byte);
            let raw = format!("\"\\t{prefix}{ch}n{padding}\"");
            let at = 3 + prefix.len();
            let expected = match ch {
                '\0'..='\x1f' => Err(JsonError::ControlCharacter(at)),
                '"' => Err(JsonError::TrailingData(at + 1)),
                '\\' => Ok(string(&format!("\t{prefix}\n{padding}"))),
                _ => Ok(string(&format!("\t{prefix}{ch}n{padding}"))),
            };
            assert_eq!(parse(raw.as_bytes(), LIMITS), expected, "{n} {byte}");
        }
    }
}
