//! A pull request's text from templates (0.6.1 D17): `[forge] pr_title` and `pr_body` over
//! `{title}`, `{body}`, `{task}`, `{epic}` and `{version}`. The defaults are today's text,
//! `{title} (#{task})` and `Refs #{task}.` before the body; in isolated mode they are `{title}`
//! and `{body}`, so local numbers never reach the team. `zaf forge open --task` renders them;
//! with no task (the release pull request) it renders nothing and sends the title and body as
//! given (ruling #1645).
//!
//! The interface (ruling #1542):
//! `pub fn render_pr(forge: &ForgeSection, isolated: bool, fields: &PrFields) -> (String, String)`
//! over
//! `pub struct PrFields { pub title: String, pub body: String, pub task: TicketId, pub epic: TicketId, pub version: String }`

use crate::domain::TicketId;
use crate::manifest::{ForgeSection, PrPiece, PrTemplate};

/// The title's default outside isolated mode: today's text.
pub const DEFAULT_TITLE: &str = "{title} (#{task})";
/// The body's default outside isolated mode: today's reference, then the body given.
pub const DEFAULT_BODY: &str = "Refs #{task}.\n\n{body}";
/// The title's default in isolated mode: no local number reaches the team.
pub const ISOLATED_TITLE: &str = "{title}";
/// The body's default in isolated mode.
pub const ISOLATED_BODY: &str = "{body}";

/// What a pull request's templates are filled with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrFields {
    /// The title as `slice-pr` hands it.
    pub title: String,
    /// The body as `slice-pr` hands it.
    pub body: String,
    /// The task the pull request is for.
    pub task: TicketId,
    /// The task's epic.
    pub epic: TicketId,
    /// The release the branch builds toward.
    pub version: String,
}

/// The templates `forge` renders in a mode (`isolated` or not): its own, else the mode's
/// defaults; the title's, then the body's.
fn templates(forge: &ForgeSection, isolated: bool) -> (PrTemplate, PrTemplate) {
    let (title, body) = if isolated {
        (ISOLATED_TITLE, ISOLATED_BODY)
    } else {
        (DEFAULT_TITLE, DEFAULT_BODY)
    };
    (
        forge
            .pr_title
            .clone()
            .unwrap_or_else(|| PrTemplate::from(title)),
        forge
            .pr_body
            .clone()
            .unwrap_or_else(|| PrTemplate::from(body)),
    )
}

/// The pull request's title and body: `forge`'s templates, or the defaults of the mode
/// (`isolated` or not), filled with `fields`, each with its trailing blanks cut so an empty body
/// leaves no blank lines.
pub fn render_pr(forge: &ForgeSection, isolated: bool, fields: &PrFields) -> (String, String) {
    let (title, body) = templates(forge, isolated);
    (fill(&title, fields), fill(&body, fields))
}

/// `template` with each placeholder replaced by its field, in one pass, so a `{task}` inside the
/// given title stays as written.
fn fill(template: &PrTemplate, fields: &PrFields) -> String {
    let mut text = String::new();
    for piece in template.pieces() {
        match piece {
            PrPiece::Text(part) => text.push_str(part),
            PrPiece::Name("title") => text.push_str(&fields.title),
            PrPiece::Name("body") => text.push_str(&fields.body),
            PrPiece::Name("task") => text.push_str(&fields.task.get().to_string()),
            PrPiece::Name("epic") => text.push_str(&fields.epic.get().to_string()),
            PrPiece::Name("version") => text.push_str(&fields.version),
            // The manifest refuses any other name when it loads.
            PrPiece::Name(other) => text.push_str(&format!("{{{other}}}")),
        }
    }
    text.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forge(templates: &str) -> ForgeSection {
        let text = format!("kind = \"github\"\nrepo = \"example/b\"\n{templates}");
        toml::from_str(&text).expect("a forge section")
    }

    fn fields() -> PrFields {
        PrFields {
            title: "Export the list".to_owned(),
            body: String::new(),
            task: TicketId::from(2),
            epic: TicketId::from(1),
            version: "0.9".to_owned(),
        }
    }

    #[test]
    fn defaults_are_todays_text() {
        let (title, body) = render_pr(&forge(""), false, &fields());
        assert_eq!(title, "Export the list (#2)");
        assert_eq!(body, "Refs #2.");
        let mut with_body = fields();
        with_body.body = "The why.".to_owned();
        let (_, body) = render_pr(&forge(""), false, &with_body);
        assert_eq!(body, "Refs #2.\n\nThe why.");
    }

    #[test]
    fn isolated_defaults_name_no_number() {
        let mut given = fields();
        given.body = "The why.".to_owned();
        let (title, body) = render_pr(&forge(""), true, &given);
        assert_eq!(
            (title.as_str(), body.as_str()),
            ("Export the list", "The why.")
        );
    }

    #[test]
    fn templates_fill_every_name_once() {
        let forge = forge(
            "pr_title = \"{version}/{epic}: {title} [{task}]\"\npr_body = \"{body}JIRA-7\"\n",
        );
        let mut given = fields();
        given.title = "Keep {task} as written".to_owned();
        let (title, body) = render_pr(&forge, true, &given);
        assert_eq!(title, "0.9/1: Keep {task} as written [2]");
        assert_eq!(body, "JIRA-7");
    }
}
