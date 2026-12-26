//! The style sheet, the only thing that a page loads.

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

// REQ-SERVE-003
#[test]
fn the_style_sheet_loads_nothing() {
    for forbidden in ["url(", "@import", "<", "http", "expression", "//"] {
        assert!(!STYLE.contains(forbidden), "{forbidden}");
    }
    let page = session(&prompts(&["x"]), "");
    assert_eq!(page.matches("<link ").count(), 1);
    assert!(page.contains("<link rel=\"stylesheet\" href=\"../../-/assets/viewer.css\">\n"));
    assert!(!page.contains("<style"));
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
            ("accent", "page"),
            ("accent", "prompt"),
            ("good", "page"),
            ("bad", "page"),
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
