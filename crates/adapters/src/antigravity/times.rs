//! When something happened whose own line has no time.

use super::order::{Order, Step};
use crate::line::Lines;
use crate::{Limits, Moment};

/// Finds the next time in a file.
///
/// It goes over the file once, however often it is asked, and only as far as somebody asks. A line that is an other line is
/// not asked for its time, because nothing of it is read.
#[derive(Clone)]
pub(super) struct Times<'a> {
    lines: Lines<'a>,
    order: Order,
    limits: Limits,
    /// The last time that was found, and its line.
    found: Option<(u64, Moment)>,
}

impl<'a> Times<'a> {
    pub fn new(lines: Lines<'a>, limits: Limits) -> Times<'a> {
        Times {
            lines,
            order: Order::default(),
            limits,
            found: None,
        }
    }

    /// The time of the first line after this one that has one. The numbers that it is asked for must not go down.
    pub fn after(&mut self, number: u64) -> Option<Moment> {
        loop {
            match self.found {
                Some((line, at)) if line > number => return Some(at),
                _ => {}
            }
            let line = self.lines.next()?;
            if line.number > self.limits.lines {
                return None;
            }
            if let Some(Step { at: Some(at), .. }) = self.order.read(&line, self.limits) {
                self.found = Some((line.number, at));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-CAPTURE-004: the time is that of a later line, also when the line itself has one.
    #[test]
    fn the_next_time_is_that_of_a_later_line() {
        let line = |index: u64, at: &str| {
            format!(r#"{{"step_index":{index},"type":"GENERIC","created_at":"{at}"}}"#) + "\n"
        };
        let [first, second] = ["1970-01-01T00:00:01Z", "1970-01-01T00:00:05Z"];
        let file = [line(1, first), line(2, second), line(3, "?")].concat();
        let mut times = Times::new(Lines::new(file.as_bytes()), Limits::TRANSCRIPT);
        let mut after = |number| times.after(number).map(Moment::seconds);
        assert_eq!(
            [0, 0, 1, 1, 2, 3].map(&mut after),
            [Some(1), Some(1), Some(5), Some(5), None, None]
        );
    }
}
