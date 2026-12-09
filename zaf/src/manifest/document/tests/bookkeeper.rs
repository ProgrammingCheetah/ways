//! `[bookkeeper]` (release 0.6.2, D22): its defaults, the refusal that keeps O4's bound, and
//! the role's pack default (0.6.3 D53).

use std::num::NonZeroU32;
use std::time::Duration;

use super::{MINIMAL, load, with};
use crate::domain::{Profile, RepoPath, RoleName, StartAt};
use crate::manifest::{BookkeeperSection, Effort, ModelName};

const ROLE: &str =
    "[roles.bookkeeper]\nmodel = \"fable\"\neffort = \"high\"\nprofile = \"build\"\nturns = 80\n";

fn start_at(count: u32) -> StartAt {
    StartAt::from(NonZeroU32::new(count).expect("a positive count"))
}

#[test]
fn bookkeeper_section_parses_with_its_defaults() {
    let defaults = BookkeeperSection {
        enabled: false,
        start_at: start_at(10),
        quiet: Duration::from_secs(120),
        longest_wait: Duration::from_secs(20 * 60),
        timeout: Duration::from_secs(20 * 60),
        notes: Vec::new(),
    };
    let absent = load(MINIMAL).expect("a manifest with no [bookkeeper] loads");
    assert_eq!(absent.bookkeeper, defaults);
    let empty = load(&with("[bookkeeper]\n")).expect("an empty [bookkeeper] loads");
    assert_eq!(empty.bookkeeper, defaults);

    let set = load(&with(&format!(
        "[bookkeeper]\nenabled = true\nstart_at = 4\nquiet_seconds = 30\n\
         longest_wait_minutes = 45\ntimeout_minutes = 15\nnotes = [\"zaf/memory\", \"docs/a.md\"]\n\
         {ROLE}"
    )))
    .expect("a set [bookkeeper] with its role loads");
    assert_eq!(
        set.bookkeeper,
        BookkeeperSection {
            enabled: true,
            start_at: start_at(4),
            quiet: Duration::from_secs(30),
            longest_wait: Duration::from_secs(45 * 60),
            timeout: Duration::from_secs(15 * 60),
            notes: vec![RepoPath::from("zaf/memory"), RepoPath::from("docs/a.md")],
        }
    );

    let error = load(&with("[bookkeeper]\nstart_at = 0\n"))
        .expect_err("a start_at of 0 is refused")
        .to_string();
    assert!(error.contains("`start_at` must be at least 1"), "{error}");
    let error = load(&with("[bookkeeper]\nbatch = 3\n"))
        .expect_err("an unknown key is refused")
        .to_string();
    assert!(error.contains("batch"), "{error}");
}

#[test]
fn manifest_refuses_a_run_limit_over_the_longest_wait() {
    let error = load(&with("[bookkeeper]\ntimeout_minutes = 21\n"))
        .expect_err("a run limit over the default longest wait is refused")
        .to_string();
    assert!(
        error.contains("[bookkeeper] `timeout_minutes` (21)"),
        "{error}"
    );
    assert!(error.contains("`longest_wait_minutes` (20)"), "{error}");
    assert!(error.contains("O4's bound"), "{error}");

    let error = load(&with(
        "[bookkeeper]\nlongest_wait_minutes = 10\ntimeout_minutes = 11\n",
    ))
    .expect_err("a run limit over a set longest wait is refused")
    .to_string();
    assert!(error.contains("`timeout_minutes` (11)"), "{error}");

    let error = load(&with("[bookkeeper]\ntimeout_minutes = 0\n"))
        .expect_err("a run limit of 0 is refused")
        .to_string();
    assert!(
        error.contains("`timeout_minutes` must be at least 1"),
        "{error}"
    );

    let equal = load(&with(
        "[bookkeeper]\nlongest_wait_minutes = 10\ntimeout_minutes = 10\n",
    ))
    .expect("a run limit equal to the longest wait loads");
    assert_eq!(equal.bookkeeper.timeout, Duration::from_secs(600));
}

#[test]
fn bookkeeper_role_has_a_pack_default() {
    let role = RoleName::from("bookkeeper");
    let manifest = load(MINIMAL).expect("loads");
    let default = &manifest.roles[&role];
    assert_eq!(default.model, ModelName::from("fable"));
    assert_eq!(default.effort, Effort::Xhigh);
    assert_eq!(default.profile, Profile::Build);
    assert_eq!(default.turns, 200);

    let written = load(&with(ROLE)).expect("a written role loads");
    assert_eq!(written.roles[&role].effort, Effort::High);
    assert_eq!(written.roles[&role].turns, 80);
}

#[test]
fn bookkeeper_on_without_a_role_section_loads() {
    let manifest = load(&with("[bookkeeper]\nenabled = true\n")).expect("loads with no role");
    assert!(manifest.bookkeeper.enabled);
    assert!(manifest.roles.contains_key(&RoleName::from("bookkeeper")));
}
