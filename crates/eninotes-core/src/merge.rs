//! How the server settles a pushed change against what it already holds (SRS 6.1, 6.4).

use crate::note::MAX_TITLE_CHARS;

/// What the server does with a field group when the change arrives out of date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Text: the version that arrived first stays and the later one becomes a copy.
    Copy,
    /// Placement, flags, names and colours: the last change to arrive wins.
    LastArrival,
}

/// The revision stored for the group, and the device that wrote it.
/// For lifecycle, see [`decide_lifecycle`], which takes every group of the row.
#[derive(Clone, Copy, Debug)]
pub struct Stored<'a> {
    pub rev: i64,
    pub device: &'a str,
}

/// A pushed change to one field group.
#[derive(Clone, Copy, Debug)]
pub struct Change<'a> {
    /// The revision of the row when the device started the edit.
    pub base_rev: i64,
    pub device: &'a str,
    /// Whether the change deletes the row.
    pub deletes: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Write the group as sent.
    Apply,
    /// Write it although the group had moved on (the push outcome is `merged`).
    Overwrite,
    /// Leave the group alone and keep what was sent as a conflict copy.
    Copy,
    /// Leave the group alone and drop the change.
    Skip,
}

/// Settles a pushed change to one field group other than lifecycle, which
/// [`decide_lifecycle`] settles. `change.deletes` is not read here.
pub fn decide(rule: Rule, stored: Stored<'_>, change: Change<'_>) -> Verdict {
    // Nothing happened to the group since the device saw it, or the device
    // itself is the one that moved it on.
    if stored.rev <= change.base_rev || stored.device == change.device {
        return Verdict::Apply;
    }
    match rule {
        Rule::Copy => Verdict::Copy,
        Rule::LastArrival => Verdict::Overwrite,
    }
}

/// Lifecycle: an edit wins over a delete. A delete loses when any group of the
/// row was last written by another device after `base_rev`. Groups this device
/// wrote last do not count, even where it overwrote, by last arrival, an edit
/// it never saw: that edit was already superseded and does not save the row.
/// A restore always applies.
pub fn decide_lifecycle(groups: &[Stored<'_>], change: Change<'_>) -> Verdict {
    let unseen = groups
        .iter()
        .any(|group| group.rev > change.base_rev && group.device != change.device);
    if unseen && change.deletes {
        Verdict::Skip
    } else {
        Verdict::Apply
    }
}

/// `<title> (conflicto, <device>, <date>)`, with the title cut so that it all
/// fits in a note title.
pub fn conflict_title(title: &str, device_name: &str, date: &str) -> String {
    let suffix = format!(" (conflicto, {device_name}, {date})");
    let room = MAX_TITLE_CHARS.saturating_sub(suffix.chars().count());
    let kept: String = title.chars().take(room).collect();
    format!("{kept}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "device-a";
    const OTHER: &str = "device-b";

    fn stored(rev: i64, device: &str) -> Stored<'_> {
        Stored { rev, device }
    }

    fn change(base_rev: i64, device: &str, deletes: bool) -> Change<'_> {
        Change {
            base_rev,
            device,
            deletes,
        }
    }

    #[test]
    fn accepts_a_change_based_on_the_current_revision() {
        for rule in [Rule::Copy, Rule::LastArrival] {
            assert_eq!(
                decide(rule, stored(5, OTHER), change(5, ME, false)),
                Verdict::Apply,
                "{rule:?}"
            );
            assert_eq!(
                decide(rule, stored(5, OTHER), change(9, ME, false)),
                Verdict::Apply,
                "{rule:?}"
            );
        }
        assert_eq!(
            decide_lifecycle(&[stored(5, OTHER)], change(5, ME, false)),
            Verdict::Apply
        );
        assert_eq!(
            decide_lifecycle(&[stored(5, OTHER)], change(9, ME, true)),
            Verdict::Apply
        );
    }

    #[test]
    fn accepts_a_stale_change_from_the_same_device() {
        // The device edited the group again before it learned its own earlier revision.
        for rule in [Rule::Copy, Rule::LastArrival] {
            assert_eq!(
                decide(rule, stored(7, ME), change(5, ME, true)),
                Verdict::Apply,
                "{rule:?}"
            );
        }
        assert_eq!(
            decide_lifecycle(&[stored(7, ME)], change(5, ME, true)),
            Verdict::Apply
        );
    }

    #[test]
    fn stale_content_makes_a_conflict_copy() {
        assert_eq!(
            decide(Rule::Copy, stored(7, OTHER), change(5, ME, false)),
            Verdict::Copy
        );
    }

    #[test]
    fn last_arrival_wins_for_placement_and_flags() {
        assert_eq!(
            decide(Rule::LastArrival, stored(7, OTHER), change(5, ME, false)),
            Verdict::Overwrite
        );
    }

    #[test]
    fn edit_wins_over_delete() {
        // Someone else edited the note after this device last saw it: the delete loses.
        assert_eq!(
            decide_lifecycle(&[stored(7, OTHER)], change(5, ME, true)),
            Verdict::Skip
        );
        // Restoring is never the losing side.
        assert_eq!(
            decide_lifecycle(&[stored(7, OTHER)], change(5, ME, false)),
            Verdict::Apply
        );
    }

    #[test]
    fn a_delete_loses_to_an_unseen_edit_even_after_its_own_later_writes() {
        let groups = [
            stored(7, OTHER),
            stored(8, ME),
            stored(2, ME),
            stored(2, ME),
        ];
        assert_eq!(
            decide_lifecycle(&groups, change(5, ME, true)),
            Verdict::Skip
        );
    }

    #[test]
    fn a_delete_applies_after_this_device_overwrote_an_unseen_edit() {
        // OTHER moved the note at 3; ME overwrote that move by last arrival at 4.
        // OTHER's edit was already superseded, so it does not save the row.
        let groups = [stored(2, ME), stored(4, ME), stored(2, ME), stored(2, ME)];
        assert_eq!(
            decide_lifecycle(&groups, change(2, ME, true)),
            Verdict::Apply
        );
    }

    #[test]
    fn a_delete_applies_when_only_this_device_moved_the_row_on() {
        let groups = [
            stored(7, ME),
            stored(2, OTHER),
            stored(2, OTHER),
            stored(2, OTHER),
        ];
        assert_eq!(
            decide_lifecycle(&groups, change(5, ME, true)),
            Verdict::Apply
        );
    }

    #[test]
    fn a_delete_based_on_the_current_revision_applies() {
        assert_eq!(
            decide_lifecycle(&[stored(5, OTHER)], change(5, ME, true)),
            Verdict::Apply
        );
    }

    #[test]
    fn restoring_always_applies() {
        assert_eq!(
            decide_lifecycle(&[stored(7, OTHER)], change(5, ME, false)),
            Verdict::Apply
        );
    }

    #[test]
    fn conflict_title_stays_within_200_characters() {
        let short = conflict_title("Shopping", "Study PC", "2026-12-06");
        assert_eq!(short, "Shopping (conflicto, Study PC, 2026-12-06)");

        let long = conflict_title(&"ñ".repeat(300), &"d".repeat(100), "2026-12-06");
        assert_eq!(long.chars().count(), 200);
        assert!(long.ends_with(&format!(" (conflicto, {}, 2026-12-06)", "d".repeat(100))));
        assert!(long.starts_with('ñ'));
    }
}
