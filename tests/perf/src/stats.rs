//! What a row of times says.

use std::time::Duration;

/// The time that `percent` of a hundred runs do not exceed: the smallest measured time for which that is true. None
/// without a run.
pub fn percentile(times: &[Duration], percent: usize) -> Option<Duration> {
    let mut times = times.to_vec();
    times.sort_unstable();
    let rank = (times.len() * percent.min(100)).div_ceil(100).max(1);
    times.get(rank - 1).copied()
}

/// A time in milliseconds, with as many digits as say something.
pub fn milliseconds(time: Duration) -> String {
    let ms = time.as_secs_f64() * 1000.0;
    if ms < 100.0 {
        format!("{ms:.1}")
    } else {
        format!("{ms:.0}")
    }
}

/// Whether what a machine says of its load allows to call a run quiet.
pub fn is_quiet(loads: &[f64]) -> bool {
    !loads.is_empty() && loads.iter().all(|load| *load <= QUIET)
}

/// The largest load average, over one minute, of a quiet machine.
pub const QUIET: f64 = 2.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn times(ms: &[u64]) -> Vec<Duration> {
        ms.iter().map(|ms| Duration::from_millis(*ms)).collect()
    }

    // The 95th percentile is a time that was measured, and at least 95 of 100 runs were not slower.
    #[test]
    fn a_percentile_is_the_smallest_time_that_so_many_runs_keep() {
        let row: Vec<u64> = (1..=200).rev().collect();
        for (percent, expected) in [(0, 1), (1, 2), (50, 100), (95, 190), (100, 200), (101, 200)] {
            let expected = Some(Duration::from_millis(expected));
            assert_eq!(percentile(&times(&row), percent), expected, "{percent}");
        }
        for length in 1..60u64 {
            let row = times(&(0..length).map(|n| n * 7919 % 61).collect::<Vec<_>>());
            for percent in 1..=100 {
                let found = percentile(&row, percent).unwrap();
                let keep = |limit: Duration, strict: bool| {
                    let kept = row
                        .iter()
                        .filter(|t| **t < limit || !strict && **t == limit);
                    kept.count() * 100 >= percent * row.len()
                };
                assert!(row.contains(&found));
                assert!(keep(found, false), "{length} {percent}: too small");
                assert!(!keep(found, true), "{length} {percent}: too large");
            }
        }
    }

    #[test]
    fn the_percentiles_of_few_runs() {
        assert_eq!(percentile(&[], 95), None);
        assert_eq!(percentile(&times(&[7]), 0), Some(Duration::from_millis(7)));
        assert_eq!(percentile(&times(&[7]), 95), Some(Duration::from_millis(7)));
        assert_eq!(
            percentile(&times(&[9, 7, 8]), 50),
            Some(Duration::from_millis(8))
        );
        assert_eq!(
            percentile(&times(&[9, 7, 8]), 95),
            Some(Duration::from_millis(9))
        );
    }

    #[test]
    fn times_are_written_in_milliseconds() {
        let written = |us| milliseconds(Duration::from_micros(us));
        assert_eq!(written(0), "0.0");
        assert_eq!(written(4_449), "4.4");
        assert_eq!(written(99_940), "99.9");
        assert_eq!(written(100_000), "100");
        assert_eq!(written(61_234_567), "61235");
    }

    #[test]
    fn a_machine_whose_load_is_above_two_or_unknown_is_not_quiet() {
        assert!(is_quiet(&[0.0, 2.0]));
        assert!(!is_quiet(&[0.0, 2.01]));
        assert!(!is_quiet(&[2.01, 0.0]));
        assert!(!is_quiet(&[f64::NAN]));
        assert!(!is_quiet(&[]));
    }
}
