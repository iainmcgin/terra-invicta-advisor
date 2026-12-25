//! What every tool that shows lines of the game's log agrees on.

/// The note where lines of the log are given without their reports.
pub(crate) const REPORTS: &str = "`search_log` has the whole log, with reports. Lines shown here \
    are the same ones.";

/// Returns whether the text is only the line with which each phase opens.
pub(crate) fn says_nothing(text: &str) -> bool {
    text.ends_with("Assign Councilors to missions.")
}
