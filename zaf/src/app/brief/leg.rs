//! What a leg's pack (`zaf brief --phase write`, D46) adds to today's pack: the leg's one brief
//! asset (`assets/spawn/leg-brief.md`), as `## Leg`.

/// A leg's brief: one ticket at a time, and when to stop.
pub const LEG_BRIEF: &str = include_str!("../../../assets/spawn/leg-brief.md");

/// The `## Leg` section.
pub(super) fn section() -> String {
    format!("## Leg\n\n{}\n\n", LEG_BRIEF.trim_end())
}
