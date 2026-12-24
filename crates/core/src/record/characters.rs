//! The two classes of characters that a title and a prompt are derived by (FORMATS section 4).
//!
//! The lists are part of the format. The functions of `char` follow the Unicode version of the toolchain, and a change
//! there would give the same capture another snapshot ID.

/// True for the control characters of the format.
pub(super) fn is_control(c: char) -> bool {
    matches!(c, '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}')
}

/// True for the whitespace of the format.
pub(super) fn is_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{d}'
            | '\u{20}'
            | '\u{85}'
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}
