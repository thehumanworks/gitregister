//! Generated texts of the shapes that the detectors look at: whole secrets, secrets that lack a byte or have one too many,
//! and what stands around them in prose, code, logs, headers, env files and JSON that was escaped once or twice.

use super::Rng;

/// What a token starts with, the characters that it goes on with, and how many of them its grammar asks for.
const TOKENS: &[(&str, &str, usize, usize)] = &[
    ("ghp_", ALNUM, 36, 255),
    ("gho_", ALNUM, 36, 255),
    ("ghu_", ALNUM, 36, 255),
    ("ghs_", ALNUM, 36, 255),
    ("ghr_", ALNUM, 36, 255),
    ("github_pat_", WORD, 22, 255),
    ("glpat-", DOTTED, 20, 300),
    ("gldt-", DOTTED, 20, 300),
    ("glrt-", DOTTED, 20, 300),
    ("glcbt-", DOTTED, 20, 300),
    ("glptt-", DOTTED, 20, 300),
    ("glft-", DOTTED, 20, 300),
    ("glsoat-", DOTTED, 20, 300),
    ("sk-ant-", URL_SAFE, 20, 300),
    ("sk-", URL_SAFE, 20, 300),
    ("sk_live_", ALNUM, 16, 250),
    ("rk_live_", ALNUM, 16, 250),
    ("AKIA", UPPER, 16, 16),
    ("ASIA", UPPER, 16, 16),
    ("xoxa-", URL_SAFE, 10, 250),
    ("xoxb-", URL_SAFE, 10, 250),
    ("xoxe-", URL_SAFE, 10, 250),
    ("xoxo-", URL_SAFE, 10, 250),
    ("xoxp-", URL_SAFE, 10, 250),
    ("xoxr-", URL_SAFE, 10, 250),
    ("xoxs-", URL_SAFE, 10, 250),
    ("AIza", URL_SAFE, 35, 35),
    ("npm_", ALNUM, 36, 100),
    ("pypi-", URL_SAFE, 50, 2000),
    ("hf_", ALNUM, 30, 100),
    ("", BASE64, 40, 40),
];
const ALNUM: &str = "abcXYZ019";
const WORD: &str = "abcXYZ019_";
const DOTTED: &str = "abcXYZ019_-.";
const URL_SAFE: &str = "abcXYZ019_-";
const UPPER: &str = "ABCXYZ019";
const BASE64: &str = "abcXYZ019+/";

/// What a name ends in, and what looks like it.
const NAMES: &[&str] = &[
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "PASSPHRASE",
    "_PASS",
    "-PWD",
    "PASS",
    "PWD",
    "API_KEY",
    "ACCESS-KEY",
    "PRIVATEKEY",
    "SECRET_KEY",
    "SIGNING_KEY",
    "ENCRYPTION_KEY",
    "AUTHKEY",
    "MASTER_KEY",
    "KEY",
    "API__KEY",
    "TOKENS",
    "ssword",
    "authorization",
    "proxy-authorization",
    "authorizations",
    "xauthorization",
];
const SEPARATORS: &[&str] = &["=", ":", "==", "===", ":=", "=>", "::", " ", "", "=:", ";"];
const QUOTES: &[&str] = &["", "", "\"", "'", "`", "\\\"", "\\'", "\\\\\\\"", "\\\\`"];
const VALUES: &[&str] = &[
    "hunter2hunter2",
    "abc",
    "abcdef",
    "$NAME",
    "${NAME}",
    "${NAME:-abc}",
    "%NAME%",
    "<yours>",
    "$(cmd a)",
    "{{ x }}",
    "None",
    "tr",
    "required",
    "",
    "a;b,c",
    "é€",
    "Bearer abc.def",
    "Basic $TOKEN",
    "Bearer ",
    "a b c",
];
const MARKERS: &[&str] = &[
    "[REDACTED:jwt]",
    "[REDACTED:assignment]",
    "[REDACTED:literal]",
    "[REDACTED:other]",
    "[REDACTED:",
];
const BETWEEN: &[&str] = &[
    "\n",
    "\r\n",
    "\r",
    "\\n",
    "\\\\n",
    "\\t",
    "\\u000a",
    "\\u00zz",
    " ",
    "  ",
    "\t",
    "\u{b}",
    ".",
    ",",
    ";",
    "-",
    "--",
    "_",
    "/",
    "@",
    ":",
    "=",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    "<",
    ">",
    "\"",
    "'",
    "`",
    "\\",
    "$",
    "%",
    "é",
    "😀",
    "\0",
    "a",
    "Z",
    "7",
    "the ",
    "export ",
    "-----",
    "\nexport ",
    " \n \t",
];

/// A text of about `size` pieces.
pub fn text(rng: &mut Rng, size: usize) -> String {
    let mut text = String::new();
    for _ in 0..size {
        piece(rng, &mut text);
    }
    // One character is lost, doubled or written in the other case.
    if rng.below(3) == 0 && !text.is_empty() {
        let at = rng.below(text.chars().count());
        let how = rng.below(3);
        let change = |(place, c): (usize, char)| match (place == at, how) {
            (false, _) => vec![c],
            (true, 0) => Vec::new(),
            (true, 1) => vec![c, c],
            (true, _) if c.is_ascii_lowercase() => vec![c.to_ascii_uppercase()],
            (true, _) => vec![c.to_ascii_lowercase()],
        };
        text = text.chars().enumerate().flat_map(change).collect();
    }
    text
}

fn piece(rng: &mut Rng, text: &mut String) {
    match rng.below(16) {
        0..=2 => token(rng, text),
        3..=5 => assignment(rng, text),
        6 => jwt(rng, text),
        7 => {
            text.push_str(rng.pick(&["https", "s3", "a", "1a", "git+ssh", "h"]));
            text.push_str(rng.pick(&["://", "://", ":/", ":///"]));
            text.push_str(rng.pick(&["", "user", "us er", "é", "a:b"]));
            text.push_str(rng.pick(&[":", ":", "", "::"]));
            text.push_str(rng.pick(&["pass", "", "p/q", "ghp_", "TOKEN=x"]));
            text.push_str(rng.pick(&["@", "@", " ", "", "/"]));
        }
        8 => {
            text.push_str(rng.pick(&["-----", "-----", "----", "\\n-----"]));
            text.push_str(rng.pick(&["BEGIN ", "BEGIN ", "END ", "BEGIN"]));
            text.push_str(rng.pick(&["RSA ", "", "PGP ", "a "]));
            text.push_str(rng.pick(&["PRIVATE KEY", "PRIVATE KEY BLOCK", "PUBLIC KEY"]));
            text.push_str(rng.pick(&["-----", "-----", "----"]));
        }
        9 => text.push_str(rng.pick(MARKERS)),
        10 => aws(rng, text),
        _ => text.push_str(rng.pick(BETWEEN)),
    }
}

fn run(rng: &mut Rng, of: &str, len: usize, text: &mut String) {
    text.extend((0..len).map(|_| char::from(*rng.pick(of.as_bytes()))));
}

fn token(rng: &mut Rng, text: &mut String) {
    let (start, class, least, most) = *rng.pick(TOKENS);
    text.push_str(start);
    let len = match rng.below(8) {
        0 => least - 1,
        1 => least,
        2 => least + 1,
        3 if rng.below(8) == 0 => most + rng.below(3) - 1,
        4 => rng.below(8),
        _ => least + rng.below(12),
    };
    run(rng, class, len, text);
}

/// An access key, and a secret key at the start, at the end or in the middle of the bytes where it is looked for.
fn aws(rng: &mut Rng, text: &mut String) {
    text.push_str(rng.pick(&[" ", "", "\n", "x"]));
    text.push_str(rng.pick(&["AKIA", "ASIA"]));
    run(rng, UPPER, 16, text);
    let between = *rng.pick(&[1, 2, 100, 199, 200, 201]);
    text.push_str(&rng.pick(&[" ", ".", "a "]).repeat(between)[..between]);
    let len = *rng.pick(&[39, 40, 40, 40, 41]);
    run(rng, BASE64, len, text);
    text.push_str(rng.pick(&["", " ", "=", "\""]));
}

fn jwt(rng: &mut Rng, text: &mut String) {
    for (start, least, most) in [("eyJ", 8, 1024), ("eyJ", 8, 8192), ("", 10, 1024)] {
        text.push_str(start);
        let len = match rng.below(64) {
            0 => most + rng.below(3) - 1,
            1..4 => least - 1,
            _ => least + rng.below(9),
        };
        run(rng, URL_SAFE, len, text);
        if !start.is_empty() && rng.below(32) > 0 {
            text.push('.');
        }
    }
}

fn assignment(rng: &mut Rng, text: &mut String) {
    let before = [
        "",
        "",
        "\n",
        "\nexport ",
        "export ",
        "--",
        "-",
        "MY_",
        "x.",
        "\\n",
        "é",
        "\n \t",
    ];
    text.push_str(rng.pick(&before));
    let name = *rng.pick(NAMES);
    match rng.below(3) {
        0 => text.push_str(name),
        1 => text.push_str(&name.to_lowercase()),
        _ => {
            for (at, c) in name.chars().enumerate() {
                text.push(if at == 0 { c } else { c.to_ascii_lowercase() });
            }
        }
    }
    text.push_str(rng.pick(QUOTES));
    blanks(rng, text);
    text.push_str(rng.pick(SEPARATORS));
    blanks(rng, text);
    let quote = *rng.pick(QUOTES);
    text.push_str(quote);
    text.push_str(rng.pick(VALUES));
    if rng.below(4) > 0 {
        text.push_str(quote);
    }
}

fn blanks(rng: &mut Rng, text: &mut String) {
    let count = *rng.pick(&[0, 0, 0, 1, 1, 2, 8, 9]);
    text.extend((0..count).map(|at| if at % 3 == 2 { '\t' } else { ' ' }));
}
