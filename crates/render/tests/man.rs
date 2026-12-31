//! REQ-INST-005. Data from the command table is always text to the roff reader.

use register_render::man::escape;

// REQ-INST-005
#[test]
fn roff_cannot_turn_an_argument_into_a_macro() {
    let cases = [
        (".so /etc/passwd", r"\&.so /etc/passwd"),
        ("'br", r"\&'br"),
        (r"\fI", r"\efI"),
        ("--with-hyphen", r"\-\-with\-hyphen"),
        ("git register", "git register"),
        ("", ""),
    ];
    for (text, expected) in cases {
        assert_eq!(escape(text), expected, "{text:?}");
    }
    let attack = escape("\r\n.so\tfile\0\u{0085}x\u{001b}y");
    assert!(!attack.chars().any(char::is_control));
    assert!(!attack.trim_start().starts_with('.'));
}
