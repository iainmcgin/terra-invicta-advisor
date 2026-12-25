//! Which of the things that were written down still happened, after saves were loaded.
//!
//! Each load ends what the sessions before it told: what they dated later than the save is
//! from a future that was given up.

use chrono::NaiveDate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fate {
    Kept,
    /// It was written on the day of a load, before it, and so perhaps after the save.
    Doubtful,
    Gone,
}

/// The sessions in order, each with the last day that it left to those before it.
#[derive(Clone, Debug, Default)]
pub(super) struct Timeline(Vec<(String, Option<NaiveDate>)>);

impl Timeline {
    /// Starts `session`, if it is not the last one already.
    pub fn enter(&mut self, session: &str) {
        if self.0.last().is_none_or(|(last, _)| last != session) {
            self.0.push((session.to_string(), None));
        }
    }

    /// Notes that a load at the start of `session` ended what the others wrote after `last`.
    pub fn cut(&mut self, session: &str, last: NaiveDate) {
        self.enter(session);
        if let Some((_, cut)) = self.0.last_mut() {
            *cut = Some(cut.map_or(last, |cut| cut.min(last)));
        }
    }

    pub fn fate(&self, session: &str, date: NaiveDate) -> Fate {
        let known = self.0.iter().rposition(|(name, _)| name == session);
        // A session that is not known here ended before the last load at the latest.
        let after = known.map_or(self.0.len().saturating_sub(1), |i| i + 1);
        let cuts = self.0[after..].iter().filter_map(|(_, cut)| *cut);
        match cuts.min() {
            Some(cut) if cut < date => Fate::Gone,
            Some(cut) if cut == date => Fate::Doubtful,
            _ => Fate::Kept,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, 3, day).unwrap()
    }

    #[test]
    fn each_load_ends_what_was_later_and_leaves_its_own_day_in_doubt() {
        let mut timeline = Timeline::default();
        timeline.enter("a");
        assert_eq!(timeline.fate("a", day(30)), Fate::Kept);
        timeline.cut("b", day(10));
        assert_eq!(timeline.fate("a", day(9)), Fate::Kept);
        assert_eq!(timeline.fate("a", day(10)), Fate::Doubtful);
        assert_eq!(timeline.fate("a", day(11)), Fate::Gone);
        assert_eq!(timeline.fate("b", day(11)), Fate::Kept);
        // The first save again, later: what was given up stays so.
        timeline.cut("c", day(20));
        assert_eq!(timeline.fate("a", day(11)), Fate::Gone);
        assert_eq!(timeline.fate("b", day(21)), Fate::Gone);
        assert_eq!(timeline.fate("not known", day(15)), Fate::Kept);
        assert_eq!(timeline.fate("not known", day(21)), Fate::Gone);
        // The lower of two limits of one load.
        timeline.cut("c", day(5));
        assert_eq!(timeline.fate("b", day(6)), Fate::Gone);
    }
}
