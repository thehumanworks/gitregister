//! Rows 2 to 6, 9 to 11 and 15 to 17: tokens that a fixed prefix gives away.

use super::unit::{Gap, Memo, Unit};
use super::{
    ANTHROPIC_KEY, Finding, GITHUB_TOKEN, GITLAB_TOKEN, GOOGLE_API_KEY, HUGGINGFACE_TOKEN, JWT,
    NPM_TOKEN, OPENAI_KEY, PYPI_TOKEN, SLACK_TOKEN, STRIPE_KEY,
};

/// One of `prefixes`, then `min` to `max` bytes of `class`.
pub(super) struct Token {
    kind: &'static str,
    pub(super) prefixes: &'static [&'static str],
    class: fn(u8) -> bool,
    min: usize,
    max: usize,
}

/// The first bytes of all prefixes.
const FIRST: &[u8] = b"gsrxnph";

pub(super) const TOKENS: [Token; 10] = [
    Token {
        kind: GITHUB_TOKEN,
        prefixes: &["ghp_", "gho_", "ghu_", "ghs_", "ghr_"],
        class: is_alnum,
        min: 36,
        max: 255,
    },
    Token {
        kind: GITHUB_TOKEN,
        prefixes: &["github_pat_"],
        class: |byte| is_alnum(byte) || byte == b'_',
        min: 22,
        max: 255,
    },
    Token {
        kind: GITLAB_TOKEN,
        prefixes: &[
            "glpat-", "gldt-", "glrt-", "glcbt-", "glptt-", "glft-", "glsoat-",
        ],
        class: |byte| is_url_safe(byte) || byte == b'.',
        min: 20,
        max: 300,
    },
    Token {
        kind: ANTHROPIC_KEY,
        prefixes: &["sk-ant-"],
        class: is_url_safe,
        min: 20,
        max: 300,
    },
    Token {
        kind: OPENAI_KEY,
        prefixes: &["sk-"],
        class: is_url_safe,
        min: 20,
        max: 300,
    },
    Token {
        kind: STRIPE_KEY,
        prefixes: &["sk_live_", "rk_live_"],
        class: is_alnum,
        min: 16,
        max: 250,
    },
    Token {
        kind: SLACK_TOKEN,
        prefixes: &[
            "xoxa-", "xoxb-", "xoxe-", "xoxo-", "xoxp-", "xoxr-", "xoxs-",
        ],
        class: |byte| is_alnum(byte) || byte == b'-',
        min: 10,
        max: 250,
    },
    Token {
        kind: NPM_TOKEN,
        prefixes: &["npm_"],
        class: is_alnum,
        min: 36,
        max: 100,
    },
    Token {
        kind: PYPI_TOKEN,
        prefixes: &["pypi-"],
        class: is_url_safe,
        min: 50,
        max: 2000,
    },
    Token {
        kind: HUGGINGFACE_TOKEN,
        prefixes: &["hf_"],
        class: is_alnum,
        min: 30,
        max: 100,
    },
];

fn is_alnum(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

fn is_url_safe(byte: u8) -> bool {
    is_alnum(byte) || byte == b'_' || byte == b'-'
}

impl Token {
    /// The end of the token that starts at `at`. `run` remembers where a run of its class ends.
    fn end(&self, gap: &Gap, at: usize, run: &mut Memo) -> Option<usize> {
        let body = self
            .prefixes
            .iter()
            .find_map(|prefix| gap.skip(at, prefix))?;
        let end = run
            .get(body, |at| gap.find(at, |byte| !(self.class)(byte)))
            .min(body.saturating_add(self.max));
        let mut token = gap.bytes().get(body..end)?;
        // Only GitLab's class has the full stop, which more often ends a sentence than a token.
        while let [rest @ .., b'.'] = token {
            token = rest;
        }
        (token.len() >= self.min).then(|| body.saturating_add(token.len()))
    }
}

pub(super) fn find(unit: &Unit) -> Vec<Finding> {
    let mut found = Vec::new();
    for gap in unit.gaps() {
        let mut tokens = TOKENS.map(|token| (token, Memo::new()));
        for at in gap.openings(FIRST) {
            // The first kind that matches is the only one: every Anthropic key has the shape of an OpenAI key.
            let mut ends = tokens
                .iter_mut()
                .filter_map(|(token, run)| Some((token.end(gap, at, run)?, token.kind)));
            if let Some((end, kind)) = ends.next() {
                found.push(gap.finding(at, end, kind));
            }
        }
    }
    found
}

/// Finds `eyJ….eyJ….…`, the first two parts being JSON objects in Base64.
pub(super) fn find_jwt(unit: &Unit) -> Vec<Finding> {
    let mut found = Vec::new();
    for gap in unit.gaps() {
        let mut head = Memo::new();
        let mut body = Memo::new();
        let mut tail = Memo::new();
        for at in gap.openings(b"e") {
            let signature =
                part(gap, &mut head, at, 1024).and_then(|at| part(gap, &mut body, at, 8192));
            let Some(signature) = signature else {
                continue;
            };
            let end = tail
                .get(signature, |at| gap.find(at, |byte| !is_url_safe(byte)))
                .min(signature.saturating_add(1024));
            if end.saturating_sub(signature) >= 10 {
                found.push(gap.finding(at, end, JWT));
            }
        }
    }
    found
}

/// The place after `eyJ`, 8 to `max` bytes and a full stop.
fn part(gap: &Gap, run: &mut Memo, at: usize, max: usize) -> Option<usize> {
    let start = gap.skip(at, "eyJ")?;
    let end = run.get(start, |at| gap.find(at, |byte| !is_url_safe(byte)));
    let len = end.saturating_sub(start);
    gap.skip(end, ".").filter(|_| (8..=max).contains(&len))
}

/// Finds `AIza` and 35 bytes, and no more.
pub(super) fn find_google(unit: &Unit) -> Vec<Finding> {
    let mut found = Vec::new();
    for gap in unit.gaps() {
        for at in gap.openings(b"A") {
            let Some(body) = gap.skip(at, "AIza") else {
                continue;
            };
            let end = gap.run(body, 35, is_url_safe);
            if end.saturating_sub(body) == 35 && !gap.continues(end, is_url_safe) {
                found.push(gap.finding(at, end, GOOGLE_API_KEY));
            }
        }
    }
    found
}
