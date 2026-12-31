//! The style sheet, the only thing that a page loads.

use register_kernel::sha256::hex_digest;
use register_render::html::viewer::STYLE;

use super::*;

/// The relative luminance of `#rrggbb` (WCAG 2.2).
fn luminance(colour: &str) -> f64 {
    let part = |at: usize| {
        let value = u8::from_str_radix(&colour[at..at + 2], 16).unwrap();
        let value = f64::from(value) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(1) + 0.7152 * part(3) + 0.0722 * part(5)
}

// REQ-SERVE-003: only the licence comment and the four known payloads may contain URL-like text.
#[test]
fn the_style_sheet_loads_nothing() {
    let (notice, css) = STYLE
        .strip_prefix("/*\n")
        .unwrap()
        .split_once("*/\n")
        .unwrap();
    assert_eq!(
        hex_digest(notice.as_bytes()),
        "bba8d69e3fbf0e34fad00bd8c9ff2b4faf660212c634b01053940d740746a3f6"
    );
    // Digests of the single-line base64 encodings of the released WOFF2 files.
    let mut pieces = css.split("url(\"data:font/woff2;base64,");
    let mut rules = pieces.next().unwrap().to_string();
    for digest in [
        "125eac85a48d48b4d25949ce762b2854d531dc9319f9ef1397e2d0f5526547af",
        "10296b8d1f3b2ee2abdc069346d657ad111cf666b59d392c12a8156b6d11b74c",
        "b13b42e6c2c52746a13805ba8f155a1ab074138524d520c6d4018b4e3af26a4b",
        "f53e0cc4ee465af9902d3b8291d716dd3a46ea5724b08f3961bf4d5110a366d3",
    ] {
        let (data, rest) = pieces.next().unwrap().split_once("\")").unwrap();
        assert_eq!(hex_digest(data.as_bytes()), digest);
        rules.push_str(rest);
    }
    assert!(pieces.next().is_none());
    let rules = rules.to_ascii_lowercase();
    for forbidden in ["url(", "@import", "<", "http", "expression", "//", "data:"] {
        assert!(!rules.contains(forbidden), "{forbidden}");
    }
    let page = session(&prompts(&["x"]), "");
    assert_eq!(page.matches("<link ").count(), 1);
    assert!(page.contains("<link rel=\"stylesheet\" href=\"../../-/assets/viewer.css\">\n"));
    assert!(!page.contains("<style"));
}

// REQ-SERVE-001: keyboard focus remains visible in both palettes.
#[test]
fn keyboard_focus_has_a_contrasting_outline() {
    let focus = STYLE.split_once(":focus-visible {").unwrap().1;
    let focus = focus.split_once('}').unwrap().0;
    assert!(focus.contains("outline: 3px solid var(--accent)"));
    assert!(focus.contains("outline-offset: 2px"));
}

// REQ-SERVE-001: every text can be read in the light and in the dark setting (WCAG AA: 4.5 to 1), the marks too.
#[test]
fn the_colours_have_enough_contrast() {
    let (light, dark) = STYLE
        .split_once("@media (prefers-color-scheme: dark)")
        .unwrap();
    for (setting, colours) in [("light", light), ("dark", dark)] {
        let colour = |name: &str| {
            let start = colours.find(&format!("--{name}: #")).unwrap() + name.len() + 4;
            luminance(&colours[start..start + 7])
        };
        for (text, background) in [
            ("text", "page"),
            ("text", "prompt"),
            ("text", "code"),
            ("text", "mark"),
            ("text", "active"),
            ("muted", "page"),
            ("muted", "prompt"),
            ("muted", "code"),
            ("accent", "page"),
            ("accent", "prompt"),
            ("good", "page"),
            ("good", "prompt"),
            ("bad", "page"),
            ("bad", "prompt"),
        ] {
            let (a, b) = (colour(text), colour(background));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(
                ratio >= 4.5,
                "{setting}: {text} on {background} is {ratio:.2}"
            );
        }
    }
}
