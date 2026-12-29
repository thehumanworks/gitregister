//! The release number in records and the build identification shown to a person.

/// The package version in JSON, exports and the rules of a capture.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The text used by both the version command and the check of the other executable in doctor.
pub fn label() -> String {
    of(option_env!("GITREGISTER_REV"))
}

fn of(revision: Option<&str>) -> String {
    match revision {
        Some(id) if !id.is_empty() => format!("gitregister {VERSION} ({id})"),
        _ => format!("gitregister {VERSION}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-INST-005, REQ-TOOL-002, REQ-TOOL-003. A source archive needs no Git metadata.
    #[test]
    fn only_a_known_revision_is_shown() {
        let name = format!("gitregister {}", env!("CARGO_PKG_VERSION"));
        assert_eq!(of(None), name);
        assert_eq!(of(Some("")), name);
        assert_eq!(of(Some("345a678")), format!("{name} (345a678)"));
    }
}
