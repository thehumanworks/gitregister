//! The agent program of a session, as identifiers without free text (FORMATS section 3.3).

use register_kernel::canonical::Value;
use register_kernel::names;

use super::RecordError;
use super::fields::{Fields, text, to_object, to_text};

/// The most bytes in a field of a provider.
const MAX_FIELD_BYTES: usize = 64;

/// The agent program that ran a session, by what it says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    kind: String,
    agent: Option<String>,
    client: Option<String>,
    model: Option<String>,
    version: Option<String>,
}

impl Provider {
    /// The provider, if `kind` is a provider name and each field is an identifier (see `clean`).
    pub fn new(
        kind: &str,
        agent: Option<&str>,
        client: Option<&str>,
        model: Option<&str>,
        version: Option<&str>,
    ) -> Result<Provider, RecordError> {
        if !names::is_provider(kind) {
            return Err(RecordError::BadValue("kind"));
        }
        let field = |name, value: Option<&str>| match value {
            Some(text) if !is_provider_field(text) => Err(RecordError::BadValue(name)),
            _ => Ok(value.map(str::to_string)),
        };
        Ok(Provider {
            kind: kind.to_string(),
            agent: field("agent", agent)?,
            client: field("client", client)?,
            model: field("model", model)?,
            version: field("version", version)?,
        })
    }

    /// `text` as a provider field: each character that a field cannot hold becomes `-`. `None` when the
    /// result is empty, too long, or does not start with a letter or digit.
    pub fn clean(text: &str) -> Option<String> {
        let field: String = text
            .chars()
            .map(|c| if is_field_char(c) { c } else { '-' })
            .collect();
        is_provider_field(&field).then_some(field)
    }

    /// The provider of the session key.
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// The name of the agent program.
    pub fn agent(&self) -> Option<&str> {
        self.agent.as_deref()
    }

    /// The client that the agent program ran in.
    pub fn client(&self) -> Option<&str> {
        self.client.as_deref()
    }

    /// The model.
    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    /// The version of the agent program.
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    /// The provider that the fields of the object describe.
    pub(super) fn read(fields: Fields<'_>) -> Result<Provider, RecordError> {
        let fields = fields.only(&["agent", "client", "kind", "model", "version"])?;
        Provider::new(
            fields.required("kind", text)?,
            fields.optional("agent", text)?,
            fields.optional("client", text)?,
            fields.optional("model", text)?,
            fields.optional("version", text)?,
        )
    }

    /// The canonical value of the object.
    pub(super) fn to_value(&self) -> Value {
        to_object([
            ("kind", Some(to_text(&self.kind))),
            ("agent", self.agent().map(to_text)),
            ("client", self.client().map(to_text)),
            ("model", self.model().map(to_text)),
            ("version", self.version().map(to_text)),
        ])
    }
}

/// True for `[A-Za-z0-9._:@+-]`.
fn is_field_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '@' | '+' | '-')
}

/// True for `[A-Za-z0-9][A-Za-z0-9._:@+-]{0,63}`.
fn is_provider_field(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_alphanumeric())
        && text.len() <= MAX_FIELD_BYTES
        && text.chars().all(is_field_char)
}
