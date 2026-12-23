//! Invented secrets of every kind in `docs/spec/DETECTORS.md` §2. They are put together when a test runs, so that no
//! source file holds a text of a secret's shape.

/// A secret and a text it stands in.
#[derive(Clone, Debug)]
pub struct Fake {
    /// The kind that the marker names.
    pub kind: &'static str,
    /// What must not be stored or printed. It has only letters, digits, `-`, `_` and `.`, so it looks the same
    /// in a JSON string and outside.
    pub secret: String,
    /// A line of text that holds it the way the detector's grammar asks for.
    pub shown: String,
}

const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const CAPITALS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// `count` characters that depend on `seed` alone.
pub fn letters(seed: u64, count: usize) -> String {
    pick(LETTERS, seed, count)
}

fn pick(alphabet: &str, seed: u64, count: usize) -> String {
    let alphabet: Vec<char> = alphabet.chars().collect();
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..count)
        .map(|_| {
            // xorshift64
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            alphabet[((state >> 33) % alphabet.len() as u64) as usize]
        })
        .collect()
}

/// One secret of each built-in kind. Another `seed` gives other secrets.
pub fn secrets(seed: u64) -> Vec<Fake> {
    let id = |n: u64| seed * 100 + n;
    // A token that is found by its prefix alone, wherever it stands.
    let token = |kind: &'static str, prefix: [&str; 2], n: u64, count: usize| {
        let secret = format!("{}{}{}", prefix[0], prefix[1], letters(id(n), count));
        Fake {
            kind,
            shown: format!("it answered {secret} and went on"),
            secret,
        }
    };
    let access_key = format!("{}{}{}", "AK", "IA", pick(CAPITALS, id(7), 16));
    let body = letters(id(1), 64);
    let label = ["RSA PRIVATE", "KEY"].join(" ");
    let jwt = format!(
        "{0}{1}.{0}{2}.{3}",
        ["ey", "J"].concat(),
        letters(id(11), 20),
        letters(id(12), 40),
        letters(id(13), 43)
    );
    let credential = letters(id(14), 30);
    let password = letters(id(15), 18);
    let assigned = letters(id(16), 22);
    let aws_secret = letters(id(8), 40);
    vec![
        Fake {
            kind: "private-key",
            shown: format!("-----BEGIN {label}-----\n{body}\n{body}\n-----END {label}-----"),
            secret: body,
        },
        token("github-token", ["gh", "p_"], 2, 36),
        token("github-token", ["github", "_pat_"], 20, 60),
        token("gitlab-token", ["gl", "pat-"], 3, 24),
        token("anthropic-key", ["sk-", "ant-"], 4, 60),
        token("openai-key", ["sk-", "proj-"], 5, 48),
        token("stripe-key", ["sk_", "live_"], 6, 24),
        Fake {
            kind: "aws-access-key",
            shown: format!("the key {access_key} is in use"),
            secret: access_key.clone(),
        },
        Fake {
            kind: "aws-secret-key",
            shown: format!("the pair {access_key} {aws_secret} is in use"),
            secret: aws_secret,
        },
        token("slack-token", ["xo", "xb-"], 9, 40),
        token("google-api-key", ["AI", "za"], 10, 35),
        Fake {
            kind: "jwt",
            shown: format!("it answered {jwt} and went on"),
            secret: jwt,
        },
        Fake {
            kind: "authorization",
            shown: format!("Authorization: Bearer {credential}"),
            secret: credential,
        },
        Fake {
            kind: "url-password",
            shown: format!("clone https://ada:{password}@git.example.com/x.git now"),
            secret: password,
        },
        Fake {
            kind: "assignment",
            shown: format!("DB_PASSWORD={assigned}"),
            secret: assigned,
        },
        token("npm-token", ["np", "m_"], 17, 36),
        token("pypi-token", ["py", "pi-"], 18, 80),
        token("huggingface-token", ["h", "f_"], 19, 34),
    ]
}
