//! The known name that a mistyped one probably means.

/// Longer than any name here. A longer text is no typing error, and is not worth comparing.
const LONGEST: usize = 32;

/// The name that is closest to `given`, or none when all are far from it. Of two that are equally close the first wins.
pub fn nearest<'n>(given: &str, names: impl IntoIterator<Item = &'n str>) -> Option<&'n str> {
    let given: Vec<char> = given.to_lowercase().chars().take(LONGEST + 1).collect();
    if given.len() > LONGEST {
        return None;
    }
    let close = |name: &'n str| {
        let known: Vec<char> = name.to_lowercase().chars().collect();
        // The start of a name, as somebody types who expects that it is enough.
        if given.len() > 1 && known.starts_with(&given) {
            return Some((0, name));
        }
        let distance = distance(&given, &known);
        let is_close = distance == 0 || (distance <= 2 && 2 * distance < given.len());
        is_close.then_some((distance, name))
    };
    let best = names
        .into_iter()
        .filter_map(close)
        .min_by_key(|(distance, _)| *distance);
    best.map(|(_, name)| name)
}

/// How many letters have to be added, removed, replaced or exchanged with their neighbour to get from `a` to `b`.
fn distance(a: &[char], b: &[char]) -> usize {
    // Row `i` holds the distances from the first `i` letters of `a` to every start of `b`.
    let mut rows: Vec<Vec<usize>> = vec![(0..=b.len()).collect()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let differs = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1)
                .min(row[j - 1] + 1)
                .min(rows[i - 1][j - 1] + differs);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            row.push(best);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-INST-005
    #[test]
    fn a_typing_error_finds_the_name_and_another_word_does_not() {
        let names = ["init", "status", "doctor", "--json", "-C"];
        let cases = [
            ("statsu", Some("status")),
            ("satus", Some("status")),
            ("sttsu", Some("status")),
            ("statuses", Some("status")),
            ("status", Some("status")),
            ("STATUS", Some("status")),
            ("doc", Some("doctor")),
            ("st", Some("status")),
            ("s", None),
            ("inti", Some("init")),
            ("int", Some("init")),
            ("it", None),
            ("xnxt", None),
            ("doktors", Some("doctor")),
            ("dktorss", None),
            ("--jsn", Some("--json")),
            ("-c", Some("-C")),
            ("-x", None),
            ("show", None),
            ("", None),
        ];
        for (given, expected) in cases {
            assert_eq!(nearest(given, names), expected, "{given}");
        }
    }

    // REQ-INST-005
    #[test]
    fn the_closest_name_wins_and_then_the_first() {
        assert_eq!(nearest("linkss", ["lints", "links"]), Some("links"));
        assert_eq!(nearest("abcd", ["abce", "abcf"]), Some("abce"));
        assert_eq!(nearest("statxx", ["status", "statxy"]), Some("statxy"));
    }

    // REQ-NFR-008: an argument can be as long as the system allows.
    #[test]
    fn a_long_text_is_not_compared() {
        let long = "x".repeat(LONGEST);
        assert_eq!(nearest(&long, [long.as_str()]), Some(long.as_str()));
        let longer = "x".repeat(LONGEST + 1);
        assert_eq!(nearest(&longer, [longer.as_str()]), None);
        assert_eq!(nearest(&"y".repeat(1_000_000), ["init"]), None);
    }

    // REQ-INST-005
    #[test]
    fn the_distance_counts_single_changes() {
        let of = |a: &str, b: &str| {
            let letters = |text: &str| text.chars().collect::<Vec<_>>();
            distance(&letters(a), &letters(b))
        };
        let cases = [
            ("", "", 0),
            ("", "abc", 3),
            ("abc", "", 3),
            ("abc", "abc", 0),
            ("abc", "abd", 1),
            ("abc", "ab", 1),
            ("ab", "abc", 1),
            ("abc", "acb", 1),
            ("bac", "abc", 1),
            ("ca", "abc", 3),
            ("kitten", "sitting", 3),
            ("aabb", "bbaa", 3),
        ];
        for (a, b, expected) in cases {
            assert_eq!(of(a, b), expected, "{a} {b}");
        }
    }
}
