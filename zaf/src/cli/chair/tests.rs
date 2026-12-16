use std::path::PathBuf;

use super::{Bare, bare, nowhere};
use crate::cli::screen::{Environment, Screen};

#[test]
fn bare_zaf_follows_d1_in_each_of_its_cases() {
    let project = PathBuf::from("/srv/ways");

    assert_eq!(
        bare(false, Some(project.clone())),
        Bare::Usage,
        "no terminal"
    );
    assert_eq!(
        bare(true, Some(project.clone())),
        Bare::Open(project),
        "in a project"
    );
}

#[test]
fn zaf_outside_a_project_says_how_to_make_one() {
    assert_eq!(bare(true, None), Bare::Nowhere, "no chair opens");
    let plain = Screen::from_environment(Environment {
        stdout_is_terminal: false,
        no_color: None,
        term: None,
    });
    let said = nowhere(&plain);
    assert!(said.contains("no zaf project"), "{said}");
    assert!(said.contains("zaf setup makes one"), "{said}");
}

#[test]
fn nowhere_says_what_makes_a_project_and_what_lists_the_verbs() {
    let plain = Screen::from_environment(Environment {
        stdout_is_terminal: false,
        no_color: None,
        term: None,
    });

    assert_eq!(
        nowhere(&plain),
        "This folder has no zaf project.\nzaf setup makes one.\nzaf help lists the verbs.\n"
    );
}
