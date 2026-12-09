//! What Fast's pack (`zaf brief --phase fast`, 0.6.3 D64) adds to today's pack: Fast's one brief
//! asset (`assets/spawn/fast-brief.md`), as `## Fast`. Fast reads the workspace as Pretty left
//! it, so the pack carries no diff of its own.

/// Fast's brief: one measure first, behaviour unchanged, and where to write the review.
pub const FAST_BRIEF: &str = include_str!("../../../assets/spawn/fast-brief.md");

/// The `## Fast` section.
pub(super) fn section() -> String {
    format!("## Fast\n\n{}\n\n", FAST_BRIEF.trim_end())
}
