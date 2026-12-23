//! Properties of redaction over generated transcripts. A failure shows its seed and never the input, which holds
//! made-up secrets.

mod support;

use std::cell::Cell;
use std::fmt;

use register_core::detect::{Custom, Finding, KINDS, is_secret_name, scan};
use register_core::json::{Json, Limits, parse, write, write_string};
use register_core::redaction::{Options, RedactionError, redact_text, redact_transcript};
use register_kernel::redact::{Assembler, replace};
use support::{Rng, check};

/// Literals whose ends touch what the detectors look at: boundaries, quotes, brackets, `@` and separators.
const LITERALS: &[&str] = &[
    "wxyz",
    "q[REDACTED",
    "]abc",
    "-dash-",
    "_host",
    "XKEY9",
    "}brace",
    "li\nne",
    "quo\"te",
    "0000",
    "abab",
    "a: b",
    "://u",
    "PRIVATE",
    "\\nlit",
    "é€é",
    " \t \t",
    "   \"",
    "\" x ",
    "\"\"\"\"",
    "\\\\\\\\",
    "\\\\\\\"",
    "\\\"tr",
    "\nTOK",
    "\r\n\r\n",
    "\n\n\n\n",
    "=\"tr",
    "= \"a",
    ": Be",
    "::::",
    "====",
    "=>  ",
    "true",
    "alse",
    "ull ",
    "Bear",
    "arer ",
    "rer $",
    "PASS",
    "ssword=",
    "SWORD",
    "ken=",
    "KEY\": \"",
    "zation=",
    "u:p@",
    ":p@h",
    "@h/x",
    "$NAM",
    "${A:",
    ":-abc",
    "{{ x",
    " x }}",
    "<you",
    "ken>",
    "%NAM",
    "ME%.",
    "-----END",
    "KEY-----",
    "--to",
];
const ENV: &[&str] = &["ENVVALUE", "wxyz12", "token=", "@@@@"];

/// Pieces of secrets and of what stands around them.
const PIECES: &[&str] = &[
    "\n",
    "\r\n",
    "::",
    ":=",
    "=>",
    "==",
    "===",
    "\\\\\"",
    "\\\\\\'",
    "\\u000a",
    "nul",
    "--token ",
    "\nexport TOKEN=",
    "DB_PASS=",
    "npm_",
    "pypi-",
    "hf_",
    "        ",
    "a",
    "Z",
    "9",
    "-",
    "_",
    ".",
    "=",
    ":",
    "/",
    "+",
    "@",
    "@h",
    "[",
    "]",
    "{",
    "}",
    "(",
    ")",
    "<",
    ">",
    "$",
    "${",
    "${A:-",
    "$(",
    "{{",
    "%",
    "%A%",
    "\"",
    "'",
    "`",
    ";",
    ",",
    "&",
    " ",
    "  ",
    "\t",
    "\r",
    "\\",
    "\\n",
    "\\\"",
    "é",
    "\u{a0}",
    "[REDACTED:",
    "true",
    "password",
    "password=",
    "token: ",
    "\"api_key\": \"",
    "x_secret='",
    "Authorization: ",
    "authorization=",
    "Bearer ",
    "https://",
    "https://u:",
    "ab://u:p@",
    "://",
    "sk-",
    "gl\u{70}at-",
    "AKIA",
    "AIza",
    "eyJ",
    "xoxb-",
    "ghp_",
    "github_pat_",
    "-----",
    "-----BEGIN ",
];

/// Something that must not appear in a failure message.
struct Hidden<T>(T);

impl<T> fmt::Debug for Hidden<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(not shown: it holds made-up secrets; the seed makes it again)")
    }
}

fn custom() -> Custom {
    let owned = |list: &[&str]| list.iter().map(|text| text.to_string()).collect::<Vec<_>>();
    Custom::new(&owned(LITERALS), &owned(ENV)).unwrap()
}

fn chars(rng: &mut Rng, alphabet: &str, len: usize) -> String {
    let alphabet: Vec<char> = alphabet.chars().collect();
    (0..len).map(|_| *rng.pick(&alphabet)).collect()
}

const ALNUM: &str = "abcxyzABCXYZ0129";
const URL_SAFE: &str = "abcxyzABCXYZ0129_-";

/// A secret of the kind, with what makes it one, such as the name before a value.
fn secret(rng: &mut Rng, kind: &str) -> String {
    let extra = rng.below(4);
    let mut body = |alphabet: &str, len: usize| chars(rng, alphabet, len);
    match kind {
        "private-key" => {
            let line = |word: &str| format!("-----{word} RSA PRIVATE{}KEY-----", " ");
            format!("{}{}{}", line("BEGIN"), body(ALNUM, 20), line("END"))
        }
        "github-token" => format!("gh{}_{}", "s", body(ALNUM, 36 + extra)),
        "gitlab-token" => format!("gl{}-{}", "pat", body("abcXYZ01_-.", 19 + extra) + "a"),
        "anthropic-key" => format!("sk-{}-{}", "ant", body(URL_SAFE, 20 + extra)),
        "openai-key" => format!("sk{}{}", "-", body(URL_SAFE, 20 + extra)),
        "stripe-key" => format!("rk_{}_{}", "live", body(ALNUM, 16 + extra)),
        "aws-access-key" => format!("AS{}{}", "IA", body("ABCXYZ0129", 16)),
        "aws-secret-key" => {
            let id = body("ABCXYZ0129", 16);
            format!("AK{}{id} {}", "IA", body("abcXYZ019/+", 40))
        }
        "slack-token" => format!("xox{}-{}", "p", body("abcXYZ019-", 10 + extra)),
        "google-api-key" => format!("AI{}{}", "za", body(URL_SAFE, 35)),
        "jwt" => {
            let [head, claims, signature] = [8, 9, 10].map(|len| body(URL_SAFE, len + extra));
            format!("ey{0}{head}.ey{0}{claims}.{signature}", "J")
        }
        "authorization" => format!("Authorization: Bearer {}", body(ALNUM, 1 + extra)),
        "url-password" => format!("https://user:{}@host", body(ALNUM, 1 + extra)),
        "assignment" => format!("DB_PASSWORD={}", body(ALNUM, 1 + extra)),
        "npm-token" => format!("np{}_{}", "m", body(ALNUM, 36 + extra)),
        "pypi-token" => format!("py{}-{}", "pi", body(URL_SAFE, 50 + extra)),
        "huggingface-token" => format!("h{}_{}", "f", body(ALNUM, 30 + extra)),
        "literal" => rng.pick::<&str>(LITERALS).to_string(),
        _ => rng.pick::<&str>(ENV).to_string(),
    }
}

const NAMES: &[&str] = &[
    "password",
    "DB_PASS",
    "x.api-key",
    "SECRETKEY",
    "token",
    "authorization",
    "Proxy-Authorization",
];

const SEPARATORS: &[&str] = &[
    "=", ":", "=", ":", "==", "===", ":=", "=>", "", "::", "= =", "@",
];

/// Values that say no secret, those that look like them and are, and parts of them.
const VALUES: &[&str] = &[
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
    "news",
    "tru",
    "$NAME",
    "$1a",
    "$NAME-b",
    "$",
    "%NAME%",
    "%NAME",
    "%A%b%",
    "<your token>",
    "<x>",
    "<x>y",
    "$(cat x)",
    "$(cat \"x\"; token=a)",
    "{{ x }}",
    "{x",
    "${NAME}",
    "${NAME:-}",
    "${NAME:-abc}",
    "${NAME=b c}",
    "${{ x }}",
    "${NAME",
    "a",
    "fivef",
    "sixsix",
    "a b",
    "a'b",
    "-x",
    "\\",
    "a\\",
];

/// A quote with up to seven backslashes, sometimes eight, or nothing.
fn quote(rng: &mut Rng) -> String {
    let backslashes = match rng.below(3) {
        0 => 0,
        1 => 1,
        _ => rng.below(9),
    };
    let quote = rng.pick(&["\"", "'", "`", "\"", ""]);
    match *quote {
        "" => String::new(),
        quote => "\\".repeat(backslashes) + quote,
    }
}

fn blanks(rng: &mut Rng) -> String {
    let len = *rng.pick(&[0, 0, 0, 1, 1, 2, 7, 8, 9]);
    chars(rng, " \t", len)
}

/// A name with a value in one of the forms of DETECTORS section 3 or row 12, or almost in one of them.
fn assignment(rng: &mut Rng) -> String {
    let start = [
        "",
        "",
        "\n",
        "\n  ",
        "\r\n",
        "export ",
        "\nexport\t",
        "--",
        "-",
        " ",
        "x ",
        "{",
        "\\n",
        ",",
    ];
    let mut text = rng.pick(&start).to_string();
    text.push_str(rng.pick::<&str>(NAMES));
    // A quote around a name or a value is mostly the same on both sides.
    let around = quote(rng);
    if rng.below(3) == 0 {
        text.push_str(&around);
    }
    text.push_str(&blanks(rng));
    text.push_str(rng.pick::<&str>(SEPARATORS));
    text.push_str(&blanks(rng));
    let around = if rng.below(4) == 0 {
        quote(rng)
    } else {
        around
    };
    text.push_str(&around);
    if rng.below(3) == 0 {
        text.push_str(rng.pick::<&str>(&["Bearer ", "Basic  ", "Bearer", "a-b "]));
    }
    match rng.below(6) {
        0 => {
            let kind = *rng.pick(KINDS);
            text.push_str(&secret(rng, kind));
        }
        1 => {
            let len = 1 + rng.below(9);
            text.push_str(&chars(rng, "abXY09!#*.\\", len));
        }
        _ => text.push_str(rng.pick::<&str>(VALUES)),
    }
    match rng.below(8) {
        0..=4 => text.push_str(&around),
        5 => text.push_str(&quote(rng)),
        _ => {}
    }
    text.push_str(rng.pick::<&str>(&["", " ", ",", ";", "\n", "\r\n", "\r", "xyz1", ")", ">"]));
    text
}

/// A value that a line break ends, or that begins with its line, with something in front of the marker behind it.
fn line_value(rng: &mut Rng) -> String {
    let mut part = |choices: &[&'static str]| *rng.pick(choices);
    if part(&["break", "start"]) == "break" {
        [
            part(&["token", "DB_PASS", "x.api-key"]),
            part(&["=", ": ", " = "]),
            part(&["\"", "'", "`", "\\\"", "\\\\'"]),
            part(&["", "true", "None", "new", "$NAME", "abc"]),
            part(&["\r\n", "\r\n", "\r"]),
            part(&["abcd", "x\r\n", "token=", "\"\r\n"]),
        ]
        .concat()
    } else {
        let start = [
            part(&["a b", "x", ""]),
            part(&["\n", "\r\n"]),
            part(&["export ", "  ", "\texport\t"]),
            part(&["token", "DB_PASS", "x.api-key"]),
            "=",
            part(&["$", "%", "<", "{", "$A", "${", "%A%", "{{"]),
            part(&["\"", "'", ";", ",", "}", ")", "<", ""]),
            part(&["", "xy"]),
        ];
        start.concat() + &marker(rng)
    }
}

fn url(rng: &mut Rng) -> String {
    let mut part = |choices: &[&'static str]| *rng.pick(choices);
    [
        part(&["https", "ab", "a", "x+y.z-1", "https"]),
        part(&["://", "://", "://", ":/"]),
        part(&["user", "", "u'v", "u v", "user"]),
        part(&[":", ":", ":", "", "::"]),
        part(&["hunter2", "p", "", "a:b", "a/b", "a b", "\\"]),
        part(&["@", "@", "@", "@@", ""]),
        part(&["host", "", " ", "/", "[::1]"]),
    ]
    .concat()
}

fn key_block(rng: &mut Rng) -> String {
    let mut part = |choices: &[&'static str]| *rng.pick(choices);
    let label = part(&["", "RSA ", "PGP ", "rsa "]);
    let block = part(&["", "", " BLOCK"]);
    let end_label = part(&["", "RSA "]);
    [
        &format!("-----BEGIN {label}PRIVATE{}KEY{block}-----", " "),
        part(&["\n", "\\n", "\r\n", ""]),
        part(&["abc+/=", "Proc-Type: 4,ENCRYPTED\n\nabc", "a.b", "a\\"]),
        part(&["\n", "\\n", " (", ""]),
        &match rng.below(3) {
            0 => String::new(),
            _ => format!("-----END {end_label}PRIVATE{}KEY-----", " "),
        },
    ]
    .concat()
}

/// Text in which secrets of every kind, parts of them, markers and separators follow each other in any order.
fn text(rng: &mut Rng, size: usize) -> String {
    let mut text = String::new();
    for _ in 0..rng.below(size + 1) {
        match rng.below(18) {
            0..=2 => {
                let kind = *rng.pick(KINDS);
                text.push_str(&secret(rng, kind));
            }
            3 => {
                // Cut off somewhere.
                let kind = *rng.pick(KINDS);
                let whole = secret(rng, kind);
                let end = whole.floor_char_boundary(rng.below(whole.len() + 1));
                text.push_str(&whole[..end]);
            }
            4 => text.push_str(rng.pick::<&str>(LITERALS)),
            5 => text.push_str(&marker(rng)),
            6 => {
                let len = rng.below(45);
                text.push_str(&chars(rng, ALNUM, len));
            }
            7..=9 => text.push_str(rng.pick::<&str>(PIECES)),
            10..=13 => text.push_str(&disturbed(rng, assignment)),
            14 => text.push_str(&disturbed(rng, url)),
            15 | 16 => text.push_str(&disturbed(rng, line_value)),
            _ => text.push_str(&disturbed(rng, key_block)),
        }
    }
    text
}

fn marker(rng: &mut Rng) -> String {
    format!("[REDACTED:{}]", rng.pick(KINDS))
}

/// What `generate` gives, often with a marker or something else in it, or in place of a part of it.
fn disturbed(rng: &mut Rng, generate: fn(&mut Rng) -> String) -> String {
    let mut text = generate(rng);
    for _ in 0..rng.below(3) {
        let start = text.floor_char_boundary(rng.below(text.len() + 1));
        let end = start + *rng.pick(&[0, 0, 0, 1, 2, 4]);
        let end = text.floor_char_boundary(end.min(text.len())).max(start);
        let new = match rng.below(4) {
            0 => rng.pick::<&str>(PIECES).to_string(),
            _ => marker(rng),
        };
        text.replace_range(start..end, &new);
    }
    text
}

/// Whether the case is one of the two that version 2 of the grammar got wrong: a literal takes the LF of a CRLF after
/// an open quote and nothing or a word; or it takes the start of the line of a value that is reported only because
/// the unquoted value there would be.
fn line_families(text: &str, custom: &Custom) -> [bool; 2] {
    let found = scan(text, custom);
    let is_custom = |finding: &&Finding| matches!(finding.kind, "literal" | "env");
    let takes_the_break = |finding: &Finding| {
        let Some(line) = text[..finding.start].strip_suffix('\r') else {
            return false;
        };
        let line = line.rsplit('\n').next().unwrap();
        let word = line.rsplit(['"', '\'', '`']).next().unwrap();
        let name = line[..line.len() - word.len()].trim_end_matches(['"', '\'', '`', '\\', ' ']);
        text[finding.start..].starts_with('\n')
            && word.len() < line.len()
            && ["", "true", "none", "new"].contains(&word.to_ascii_lowercase().as_str())
            && name.ends_with(['=', ':'])
    };
    let loses_its_line = |value: &Finding| {
        let line = text[..value.start].rfind('\n');
        text[value.start..].starts_with(['$', '%', '<', '{'])
            && text[value.end..].starts_with("[REDACTED:")
            && line.is_some_and(|line| {
                let mut custom = found.iter().filter(is_custom);
                custom.any(|finding| (finding.start..finding.end).contains(&line))
            })
    };
    let mut values = found.iter().filter(|finding| finding.kind == "assignment");
    [
        found.iter().filter(is_custom).any(takes_the_break),
        values.any(loses_its_line),
    ]
}

/// A few things to search for: most are parts of `text`, so that they begin and end anywhere in it.
fn literals_of(rng: &mut Rng, text: &str) -> Custom {
    let mut lists = [Vec::new(), Vec::new()];
    for _ in 0..rng.below(5) {
        let literal = if text.is_empty() || rng.below(4) == 0 {
            rng.pick::<&str>(LITERALS).to_string()
        } else {
            // Often at a line break, which ends some values and starts others.
            let breaks: Vec<usize> = text.match_indices('\n').map(|(at, _)| at).collect();
            let start = match rng.below(3) {
                0 if !breaks.is_empty() => rng.pick(&breaks).saturating_sub(rng.below(4)),
                _ => rng.below(text.len()),
            };
            let start = text.floor_char_boundary(start);
            let end = start + 4 + rng.below(10);
            text[start..text.ceil_char_boundary(end.min(text.len()))].to_string()
        };
        // Those that are too short or that a marker holds are refused.
        if Custom::new(std::slice::from_ref(&literal), &[]).is_ok() {
            lists[rng.below(2)].push(literal);
        }
    }
    let [literals, env] = lists;
    Custom::new(&literals, &env).unwrap()
}

fn json(rng: &mut Rng, size: usize, depth: usize) -> Json {
    let kinds = if depth == 0 { 2 } else { 6 };
    match rng.below(kinds) {
        0 => rng
            .pick(&[Json::Null, Json::Bool(true), Json::Number("-1.50e3".into())])
            .clone(),
        1 => Json::String(text(rng, size)),
        2 => Json::String(match rng.below(3) {
            0 => rng.pick::<&str>(VALUES).to_string(),
            1 => format!("Bearer {}", rng.pick(VALUES)),
            _ => disturbed(rng, |rng| rng.pick::<&str>(VALUES).to_string()),
        }),
        3 => Json::Array(
            (0..rng.below(4))
                .map(|_| json(rng, size, depth - 1))
                .collect(),
        ),
        _ => {
            let member = |rng: &mut Rng| {
                let key = match rng.below(9) {
                    0 => "password".to_string(),
                    1 => "Api_Key".to_string(),
                    2 => "note".to_string(),
                    3 => "Authorization".to_string(),
                    4 | 5 => "value".to_string(),
                    6 => {
                        let name = rng.pick::<&str>(NAMES).to_string();
                        return ("name".to_string(), Json::String(name));
                    }
                    _ => text(rng, size.min(3)),
                };
                (key, json(rng, size, depth - 1))
            };
            Json::Object((0..rng.below(4)).map(|_| member(rng)).collect())
        }
    }
}

/// Some way to write `text` as a JSON string.
fn loose_string(rng: &mut Rng, text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        let short = match c {
            '\u{8}' => 'b',
            '\u{c}' => 'f',
            '\n' => 'n',
            '\r' => 'r',
            '\t' => 't',
            '"' | '\\' | '/' => c,
            _ => ' ',
        };
        let must_escape = c < ' ' || c == '"' || c == '\\';
        match rng.below(8) {
            0..=5 if !must_escape => out.push(c),
            6 | 7 => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    out.push_str(&match rng.below(2) {
                        0 => format!("\\u{unit:04x}"),
                        _ => format!("\\u{unit:04X}"),
                    });
                }
            }
            _ => {
                if short == ' ' && must_escape {
                    out.push_str(&format!("\\u{:04x}", c as u32));
                } else if short == ' ' {
                    out.push(c);
                } else {
                    out.push('\\');
                    out.push(short);
                }
            }
        }
    }
    out.push('"');
}

/// Some way to write `value` as JSON on one line.
fn loose(rng: &mut Rng, value: &Json, out: &mut String) {
    let space =
        |rng: &mut Rng, out: &mut String| out.push_str(rng.pick(&["", "", " ", "\t", "  \r"]));
    space(rng, out);
    match value {
        Json::String(text) => loose_string(rng, text, out),
        Json::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                out.push_str(if index > 0 { "," } else { "" });
                loose(rng, item, out);
            }
            out.push(']');
        }
        Json::Object(members) => {
            out.push('{');
            for (index, (key, item)) in members.iter().enumerate() {
                out.push_str(if index > 0 { "," } else { "" });
                space(rng, out);
                loose_string(rng, key, out);
                space(rng, out);
                out.push(':');
                loose(rng, item, out);
            }
            out.push('}');
        }
        other => out.push_str(&write(other)),
    }
    space(rng, out);
}

/// Lines of JSON, of text and of JSON that is damaged or cut off.
fn transcript(rng: &mut Rng, size: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..1 + rng.below(6) {
        let mut line = String::new();
        if rng.below(3) == 0 {
            line = text(rng, size).replace('\n', " ");
        } else {
            let items = (0..1 + rng.below(3)).map(|_| json(rng, size, 3)).collect();
            let value = Json::Array(items);
            match rng.below(2) {
                0 => loose(rng, &value, &mut line),
                _ => line = write(&value),
            }
        }
        let mut line = line.into_bytes();
        if rng.below(4) == 0 && !line.is_empty() {
            let at = rng.below(line.len());
            match rng.below(3) {
                0 => line.truncate(at),
                1 => line[at] = 0xff,
                _ => line.insert(at, b'\t'),
            }
        }
        out.extend(line);
        out.extend(*rng.pick(&[b"\n".as_slice(), b"\n", b"\r\n"]));
    }
    if rng.below(3) == 0 {
        out.pop();
    }
    out
}

fn hidden<T>(generate: impl Fn(&mut Rng, usize) -> T) -> impl Fn(&mut Rng, usize) -> Hidden<T> {
    move |rng, size| Hidden(generate(rng, size))
}

// REQ-REDACT-004: one text, where the rules of DETECTORS section 1 do their work.
#[test]
fn redacting_a_text_twice_changes_nothing() {
    let fixed = custom();
    let none = Custom::none();
    let families = [Cell::new(0), Cell::new(0)];
    let generate = hidden(|rng, size| {
        let text = text(rng, size);
        let custom = literals_of(rng, &text);
        (text, custom)
    });
    check(60_000, 12, generate, |Hidden((text, custom))| {
        for (count, is_one) in families.iter().zip(line_families(text, custom)) {
            count.set(count.get() + u32::from(is_one));
        }
        [custom, &fixed, &none].into_iter().all(|custom| {
            let once = redact_text(text, custom).unwrap();
            let twice = redact_text(once.as_str(), custom).unwrap();
            twice.as_bytes() == once.as_bytes() && twice.count() == 0
        })
    });
    let families = families.map(|count| count.get());
    assert!(families.iter().all(|count| *count > 50), "{families:?}");
}

// REQ-REDACT-004: whole transcripts, also with a limit that turns lines into text and back into JSON.
#[test]
fn redacting_a_transcript_twice_changes_nothing() {
    let fixed = custom();
    let (stored, refused, secrets) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let generate = hidden(|rng, size| {
        let input = transcript(rng, size);
        // Often a limit close to the length of a line, so that markers move the line across it.
        let lines: Vec<&[u8]> = input.split(|byte| *byte == b'\n').collect();
        let max_bytes = match rng.below(2) {
            0 => 1 << 20,
            _ => rng.pick(&lines).len() + rng.below(12),
        };
        let custom = match rng.below(3) {
            0 => None,
            1 => Some(literals_of(rng, &String::from_utf8_lossy(&input))),
            _ => {
                // The strings of JSON as they are after decoding, or nearly.
                let decoded = String::from_utf8_lossy(&input);
                let decoded = decoded.replace("\\r", "\r").replace("\\n", "\n");
                Some(literals_of(rng, &decoded.replace("\\\"", "\"")))
            }
        };
        (input, max_bytes, custom)
    });
    check(12_000, 8, generate, |Hidden((input, max_bytes, custom))| {
        let options = Options {
            custom: custom.as_ref().unwrap_or(&fixed),
            max_bytes: 1 << 20,
            line: Limits {
                max_bytes: *max_bytes,
                max_depth: 64,
            },
        };
        let once = match redact_transcript(input, &options) {
            Ok(once) => once,
            Err(RedactionError::LineTooLong { line }) => {
                refused.set(refused.get() + 1);
                let lines = input.split_inclusive(|byte| *byte == b'\n').count() as u64;
                return *max_bytes < 1 << 20 && (1..=lines).contains(&line);
            }
            Err(_) => return false,
        };
        stored.set(stored.get() + 1);
        secrets.set(secrets.get() + once.found.len());
        let twice = redact_transcript(once.transcript.as_bytes(), &options).unwrap();
        twice.transcript.as_bytes() == once.transcript.as_bytes()
            && twice.found.is_empty()
            && twice.lines == once.lines
    });
    assert!(stored.get() > 8_000, "{} stored", stored.get());
    assert!(refused.get() > 100, "{} refused", refused.get());
    assert!(secrets.get() > 20_000, "{} secrets", secrets.get());
}

/// `text` without its markers. What stands on both sides of one can look like another, which is not removed.
fn without_markers(text: &str) -> String {
    let start = "[REDACTED:";
    let mut pieces = text.split(start);
    let mut out = pieces.next().unwrap().to_string();
    for piece in pieces {
        let mut kinds = KINDS.iter().map(|kind| format!("{kind}]"));
        match kinds.find_map(|kind| piece.strip_prefix(&kind)) {
            Some(rest) => out.push_str(rest),
            None => out.extend([start, piece]),
        }
    }
    out
}

// REQ-REDACT-004: in text, what is not found stays as it is.
#[test]
fn text_outside_the_findings_is_unchanged() {
    let custom = custom();
    let options = Options {
        custom: &custom,
        max_bytes: 1 << 20,
        line: Limits::TRANSCRIPT_LINE,
    };
    let generate = hidden(|rng, size| {
        // Without markers, and never JSON.
        let mut text = text(rng, size).replace('\n', "");
        while text.contains("[REDACTED") {
            text = text.replace("[REDACTED", "");
        }
        format!("text {text}")
    });
    check(10_000, 12, generate, |Hidden(line)| {
        let mut is_kept = vec![true; line.len()];
        for finding in scan(line, &custom) {
            is_kept[finding.start..finding.end].fill(false);
        }
        let kept = line.bytes().zip(&is_kept);
        let kept: Vec<u8> = kept
            .filter(|(_, kept)| **kept)
            .map(|(byte, _)| byte)
            .collect();
        let stretches = is_kept.split(|kept| *kept).filter(|run| !run.is_empty());
        let lengths: Vec<u64> = stretches.map(|run| run.len() as u64).collect();

        let outcome = redact_transcript(line.as_bytes(), &options).unwrap();
        let found: Vec<u64> = outcome.found.iter().map(|found| found.bytes).collect();
        without_markers(outcome.transcript.as_str()).into_bytes() == kept
            && found == lengths
            && outcome.transcript.count() as usize == found.len()
    });
}

/// True when `after` is `before` with some strings redacted and nothing else changed.
fn only_strings_with_findings_differ(
    before: &Json,
    after: &Json,
    by_key: bool,
    custom: &Custom,
) -> bool {
    let same = |before: &str, after: &str| before == after || !scan(before, custom).is_empty();
    match (before, after) {
        (Json::String(before), Json::String(after)) => {
            let markers = |text: &str| {
                let kinds = ["[REDACTED:assignment]", "[REDACTED:authorization]"];
                kinds
                    .map(|kind| text.matches(kind).count())
                    .iter()
                    .sum::<usize>()
            };
            let is_replaced = markers(after) > markers(before);
            same(before, after) || (by_key && is_replaced)
        }
        (Json::Array(before), Json::Array(after)) => {
            before.len() == after.len()
                && before
                    .iter()
                    .zip(after)
                    .all(|(a, b)| only_strings_with_findings_differ(a, b, false, custom))
        }
        (Json::Object(before), Json::Object(after)) => {
            let is_entry = before
                .iter()
                .any(|(name, value)| name == "name" && value.as_str().is_some_and(is_secret_name));
            before.len() == after.len()
                && before.iter().zip(after).all(|((name, a), (key, b))| {
                    let by_key = is_secret_name(name)
                        || name.to_ascii_lowercase().ends_with("authorization")
                        || (is_entry && name == "value");
                    same(name, key) && only_strings_with_findings_differ(a, b, by_key, custom)
                })
        }
        _ => before == after,
    }
}

// REQ-REDACT-004: in JSON, every string without a finding keeps its content, and everything else stays.
#[test]
fn json_outside_the_findings_is_unchanged() {
    let custom = custom();
    let options = Options {
        custom: &custom,
        max_bytes: 1 << 20,
        line: Limits::TRANSCRIPT_LINE,
    };
    let generate = hidden(|rng, size| {
        let value = json(rng, size, 4);
        let mut line = String::new();
        loose(rng, &value, &mut line);
        (value, line)
    });
    check(10_000, 6, generate, |Hidden((value, line))| {
        let outcome = redact_transcript(line.as_bytes(), &options).unwrap();
        let stored = outcome.transcript.as_str();
        let after = parse(stored.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        write(&after) == stored
            && only_strings_with_findings_differ(value, &after, false, &custom)
            && (!outcome.found.is_empty() || (write(value) == stored && stored.len() <= line.len()))
    });
}

/// JSON that holds no secret, with every sort of character.
fn harmless(rng: &mut Rng, depth: usize) -> Json {
    let text = |rng: &mut Rng| {
        let len = rng.below(8);
        chars(
            rng,
            "ab \"\\/\u{0}\u{8}\u{c}\n\r\t\u{1f}\u{7f}é€😀\u{2028}",
            len,
        )
    };
    match rng.below(if depth == 0 { 2 } else { 4 }) {
        0 => Json::Number("1E+2".into()),
        1 => Json::String(text(rng)),
        2 => Json::Array(
            (0..rng.below(4))
                .map(|_| harmless(rng, depth - 1))
                .collect(),
        ),
        _ => Json::Object(
            (0..rng.below(4))
                .map(|_| (text(rng), harmless(rng, depth - 1)))
                .collect(),
        ),
    }
}

// REQ-REDACT-004: FORMATS section 5, the stored form.
#[test]
fn a_line_without_a_finding_is_stored_in_its_shortest_form() {
    let none = Custom::none();
    let options = Options {
        custom: &none,
        max_bytes: 1 << 20,
        line: Limits::TRANSCRIPT_LINE,
    };
    let generate = |rng: &mut Rng, _| {
        let mut line = String::new();
        let value = harmless(rng, 3);
        loose(rng, &value, &mut line);
        line
    };
    check(10_000, 1, generate, |line| {
        let outcome = redact_transcript(line.as_bytes(), &options).unwrap();
        let stored = outcome.transcript.as_str();
        let value = parse(line.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        outcome.found.is_empty() && stored == write(&value) && stored.len() <= line.len()
    });
}

// REQ-REDACT-004: the kernel's writer of strings and that of `json` agree.
#[test]
fn both_writers_of_strings_give_the_same_bytes() {
    let text = |rng: &mut Rng, size: usize| -> String {
        let any = |rng: &mut Rng| match rng.below(3) {
            0 => char::from(rng.below(0x80) as u8),
            1 => char::from(rng.below(0x20) as u8),
            _ => char::from_u32(rng.below(0x11_0000) as u32).unwrap_or('"'),
        };
        (0..size).map(|_| any(rng)).collect()
    };
    check(10_000, 40, text, |text| {
        let mut out = Assembler::new(usize::MAX);
        out.json_string(&replace(text, &[]).unwrap()).unwrap();
        let mut written = String::new();
        write_string(text, &mut written);
        out.finish().as_str() == written
    });
}

// REQ-REDACT-002, REQ-REDACT-004: a secret between separators is found, whatever stands around it.
#[test]
fn a_planted_secret_never_gets_through() {
    let custom = custom();
    let options = Options {
        custom: &custom,
        max_bytes: 1 << 20,
        line: Limits::TRANSCRIPT_LINE,
    };
    let generate = hidden(|rng, size| {
        // The kinds that need nothing before them. A marker can stand on either side of the separators.
        let kind = *rng.pick(&[
            "github-token",
            "gitlab-token",
            "anthropic-key",
            "openai-key",
            "stripe-key",
            "aws-access-key",
            "slack-token",
            "google-api-key",
            "jwt",
            "npm-token",
            "pypi-token",
            "huggingface-token",
        ]);
        let secret = secret(rng, kind);
        let [before, after] = [text(rng, size), text(rng, size)];
        let separator = *rng.pick(&[" ", "\n", "\"", "'", "(", ",", "\\n"]);
        (
            secret.clone(),
            format!("{before}{separator}{secret} {after}"),
        )
    });
    check(10_000, 8, generate, |Hidden((secret, text))| {
        let line = write(&Json::Array(vec![Json::String(text.clone())]));
        let as_json = redact_transcript(line.as_bytes(), &options).unwrap();
        // The same line, cut off: it is searched as text.
        let as_text = redact_transcript(&line.as_bytes()[..line.len() - 1], &options).unwrap();
        [as_json, as_text].iter().all(|outcome| {
            !outcome.found.is_empty() && !outcome.transcript.as_str().contains(secret)
        })
    });
}

/// True when a marker after this beginning of a value leaves it as it is (DETECTORS section 1, Stable rule 2).
fn is_kept_before_a_marker(start: &str) -> bool {
    let words = "true false null none nil undefined required optional string await new";
    let is_word = words
        .split(' ')
        .any(|word| word.starts_with(&start.to_ascii_lowercase()));
    is_word || start.starts_with(['$', '%', '<', '{'])
}

// REQ-REDACT-002, REQ-REDACT-004: DETECTORS section 1, Stable rule 2. What stands before a marker in a value goes.
#[test]
fn a_marker_does_not_hide_the_value_before_it() {
    let none = Custom::none();
    let (gone, kept) = (Cell::new(0), Cell::new(0));
    let generate = hidden(|rng, _| {
        let start = match rng.below(4) {
            0 => {
                let value = *rng.pick(VALUES);
                let end = rng.below(value.len() + 1);
                value[..end].trim_end_matches(['\\', ' ']).to_string()
            }
            1 => {
                let first = *rng.pick(&["$", "%", "<", "{", "tr", "Ne", "x"]);
                first.to_string() + &chars(rng, "abXY09#*.", 3)
            }
            _ => {
                let len = 1 + rng.below(12);
                chars(rng, "abXY09!#*.é", len)
            }
        };
        let form = rng.below(7);
        // A backtick is no quote for a header.
        let quoted = quote(rng);
        let quoted = if form == 4 {
            quoted.replace('`', "'")
        } else {
            quoted
        };
        let (before, start, kind) = match form {
            0 => (format!("x token={quoted}"), start, "assignment"),
            1 => (format!("\nexport TOKEN={quoted}"), start, "assignment"),
            // Without a quote, a short value is no secret here.
            2 => ("token: ".into(), format!("{start}abcdef"), "assignment"),
            3 => ("--token  ".into(), format!("{start}abcdef"), "assignment"),
            4 => (
                format!("Authorization: {quoted}Bearer "),
                start,
                "authorization",
            ),
            5 => ("authorization=Basic ".to_string(), start, "authorization"),
            _ => {
                let line = format!("-----BEGIN PGP PRIVATE{}KEY BLOCK-----", " ");
                return (
                    String::new(),
                    format!(
                        "{line}\n{}",
                        start.replace(|c: char| !c.is_ascii_alphanumeric(), "")
                    ),
                    "private-key",
                    String::new(),
                );
            }
        };
        let backslashes = "\\".repeat(rng.below(5));
        (before, start, kind, backslashes)
    });
    check(
        10_000,
        1,
        generate,
        |Hidden((before, start, kind, backslashes))| {
            // What another rule would read further, or not at all, is not what this is about.
            let stops = [
                ' ', '"', '\'', '`', ';', ',', '&', ')', '}', ']', '<', '>', '\\',
            ];
            let is_quoted = before.ends_with(['"', '\'', '`']);
            if *kind != "private-key" && !is_quoted && start.contains(stops) {
                return true;
            }
            // `--token -x` is two flags.
            let is_flag = before.starts_with("--") && start.starts_with('-');
            if is_flag
                || start.is_empty()
                || start.contains(['"', '\'', '`'])
                || before.contains("\\\\\\\\\\\\\\\\")
            {
                return true;
            }
            let rest = "[REDACTED:literal] rest";
            let is_kept = match *kind {
                "private-key" => false,
                "authorization" => start.starts_with(['$', '%', '<', '{']),
                _ => is_kept_before_a_marker(start),
            };
            let counter = if is_kept { &kept } else { &gone };
            counter.set(counter.get() + 1);
            let text = format!("{before}{start}{backslashes}{rest}");
            let expected = if is_kept {
                text.clone()
            } else {
                format!("{before}[REDACTED:{kind}]{backslashes}{rest}")
            };
            redact_text(&text, &none).unwrap().as_str() == expected
        },
    );
    assert!(gone.get() > 4_000, "{} gone", gone.get());
    assert!(kept.get() > 500, "{} kept", kept.get());
}

// REQ-NFR-008: any bytes at all.
#[test]
fn no_input_makes_redaction_fail() {
    let custom = custom();
    let options = Options {
        custom: &custom,
        max_bytes: 1 << 20,
        line: Limits::TRANSCRIPT_LINE,
    };
    let bytes = |rng: &mut Rng, size: usize| -> Vec<u8> {
        let alphabet = b"\xff\xe2\x82\xac\0\n\r\"\\{}[]:, aA=@/-$";
        let any = |rng: &mut Rng| match rng.below(2) {
            0 => rng.next() as u8,
            _ => *rng.pick(alphabet),
        };
        (0..size).map(|_| any(rng)).collect()
    };
    check(10_000, 80, bytes, |bytes| {
        let once = redact_transcript(bytes, &options).unwrap();
        let twice = redact_transcript(once.transcript.as_bytes(), &options).unwrap();
        str::from_utf8(once.transcript.as_bytes()).is_ok()
            && twice.transcript.as_bytes() == once.transcript.as_bytes()
    });
}
