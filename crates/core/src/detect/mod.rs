//! Secret detection: hand-written scanners for the grammars of `docs/spec/DETECTORS.md`.
//!
//! Every detector reads the unit alone and does not know what the others find. One pass over the text finds the places
//! that they look at (`places`), so a text costs about the same however many detectors there are. `unit` cuts the text at
//! its markers, which is how redacting twice gives the same as redacting once: a marker is never read, and it ends what
//! is read. A value that ends that way is cut; `value` has the exceptions for those.

mod assignment;
mod authorization;
mod aws;
mod custom;
mod places;
mod private_key;
mod tokens;
mod unit;
mod url;
mod value;

#[cfg(test)]
mod tests;

pub use assignment::is_secret_name;
pub use custom::{Custom, CustomError};

use unit::Unit;

/// A secret in a text: the bytes from `start` up to `end`. It never holds the text itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finding {
    pub start: usize,
    pub end: usize,
    pub kind: &'static str,
}

const PRIVATE_KEY: &str = "private-key";
const GITHUB_TOKEN: &str = "github-token";
const GITLAB_TOKEN: &str = "gitlab-token";
const ANTHROPIC_KEY: &str = "anthropic-key";
const OPENAI_KEY: &str = "openai-key";
const STRIPE_KEY: &str = "stripe-key";
const AWS_ACCESS_KEY: &str = "aws-access-key";
const AWS_SECRET_KEY: &str = "aws-secret-key";
const SLACK_TOKEN: &str = "slack-token";
const GOOGLE_API_KEY: &str = "google-api-key";
const JWT: &str = "jwt";
const AUTHORIZATION: &str = "authorization";
const URL_PASSWORD: &str = "url-password";
const ASSIGNMENT: &str = "assignment";
const NPM_TOKEN: &str = "npm-token";
const PYPI_TOKEN: &str = "pypi-token";
const HUGGINGFACE_TOKEN: &str = "huggingface-token";
const LITERAL: &str = "literal";
const ENV: &str = "env";

/// Every kind a marker can carry, in the row order of DETECTORS.md, then "literal", "env".
pub const KINDS: &[&str] = &[
    PRIVATE_KEY,
    GITHUB_TOKEN,
    GITLAB_TOKEN,
    ANTHROPIC_KEY,
    OPENAI_KEY,
    STRIPE_KEY,
    AWS_ACCESS_KEY,
    AWS_SECRET_KEY,
    SLACK_TOKEN,
    GOOGLE_API_KEY,
    JWT,
    AUTHORIZATION,
    URL_PASSWORD,
    ASSIGNMENT,
    NPM_TOKEN,
    PYPI_TOKEN,
    HUGGINGFACE_TOKEN,
    LITERAL,
    ENV,
];

/// The detectors that need nothing but the text.
const DETECTORS: &[fn(&Unit) -> Vec<Finding>] = &[
    private_key::find,
    tokens::find,
    tokens::find_jwt,
    tokens::find_google,
    aws::find,
    authorization::find,
    url::find,
    assignment::find,
];

/// What the place of a string in a JSON object says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    /// Nothing.
    Plain,
    /// It is the value of a name that says it is secret.
    Secret,
    /// It is an `Authorization` header.
    Authorization,
}

impl Role {
    /// The role of a member with this key.
    pub(crate) fn of(key: &str) -> Role {
        if is_secret_name(key) {
            Role::Secret
        } else if authorization::is_name(key) {
            Role::Authorization
        } else {
            Role::Plain
        }
    }
}

/// The findings in one text unit, in the order of `KINDS` and for each kind in the order found.
///
/// That order decides which kind a marker names when two findings cover the same bytes. Findings of different kinds
/// are not merged, and those of the built-in kinds not at all.
///
/// The findings of the kinds `literal` and `env` together cover every occurrence of a searched text, and no byte
/// outside one (DETECTORS section 4). They need not tell each occurrence by itself:
/// - Of two searched texts that end at the same place the longer one is told, and it gives the finding its kind. Of
///   two equal ones that is `literal`.
/// - Occurrences that overlap or touch may be told as one finding, which has the kind of the first of them.
pub fn scan(text: &str, custom: &Custom) -> Vec<Finding> {
    scan_member(text, custom, Role::Plain)
}

/// The findings of `scan`, and the one that the role of the text adds.
pub(crate) fn scan_member(text: &str, custom: &Custom, role: Role) -> Vec<Finding> {
    let unit = Unit::new(text);
    let by_role = match role {
        Role::Plain => None,
        Role::Secret => assignment::find_in_member(&unit),
        Role::Authorization => authorization::find_in_member(&unit),
    };
    let mut found = custom.find(&unit);
    found.extend(by_role);
    if !unit.is_plain() {
        found.extend(DETECTORS.iter().flat_map(|find| find(&unit)));
    }
    // Each kind comes from one detector, so the order in which the detectors ran leaves no trace.
    found.sort_by_key(|finding| KINDS.iter().position(|kind| *kind == finding.kind));
    found
}
