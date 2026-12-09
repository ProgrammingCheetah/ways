//! The last message of a run (D14): the last non-empty line of the run folder's
//! `report.md`, then `errors.log`, then `output`. The one reader of those files for a run's last
//! line; its callers (the Bookkeeper's runs) call it.

use std::path::Path;

use crate::adapters::runner::{ERRORS_FILE, REPORT_FILE};

/// The file of a run folder that holds its output, the last place the message is looked for.
pub const OUTPUT_FILE: &str = "output";

/// The run's last message: the last non-empty line (trimmed) of the first of `report.md`,
/// `errors.log` and `output` in `run_dir` that has one; none when none does.
pub fn last_message(run_dir: &Path) -> Option<String> {
    [REPORT_FILE, ERRORS_FILE, OUTPUT_FILE]
        .iter()
        .find_map(|file| {
            let text = std::fs::read_to_string(run_dir.join(file)).ok()?;
            text.lines()
                .map(str::trim)
                .rfind(|line| !line.is_empty())
                .map(str::to_owned)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_with(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        for (name, text) in files {
            std::fs::write(dir.path().join(name), text).expect("file");
        }
        dir
    }

    #[test]
    fn last_message_prefers_report_then_errors_then_output() {
        let all = dir_with(&[
            (REPORT_FILE, "a\nfrom report\n\n"),
            (ERRORS_FILE, "from errors\n"),
            (OUTPUT_FILE, "from output\n"),
        ]);
        assert_eq!(last_message(all.path()).as_deref(), Some("from report"));
        let blank_report = dir_with(&[
            (REPORT_FILE, " \n\n"),
            (ERRORS_FILE, "x\nfrom errors\n"),
            (OUTPUT_FILE, "from output\n"),
        ]);
        assert_eq!(
            last_message(blank_report.path()).as_deref(),
            Some("from errors")
        );
        let only_output = dir_with(&[(OUTPUT_FILE, "from output\n")]);
        assert_eq!(
            last_message(only_output.path()).as_deref(),
            Some("from output")
        );
        assert_eq!(last_message(dir_with(&[]).path()), None);
    }
}
