//! What a transcript does not say about itself.

/// What is known of a transcript from outside its bytes, for a format that does not state it. It has no `Debug`, because a
/// path is private.
#[derive(Clone, Copy, Default)]
pub struct Known<'a> {
    /// The agent's own ID of the session.
    pub session: Option<&'a str>,
    /// Where the file lies. It says which session it is of when `session` does not, and which program wrote it.
    pub path: Option<&'a str>,
    /// The directory that the session worked in. One that is not absolute counts as none.
    pub directory: Option<&'a str>,
}
