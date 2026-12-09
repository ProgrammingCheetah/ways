use super::*;

const PAGE: &str = "# Page\n\n## The principles\n\n### 1. One reason to change (single responsibility)\n\ntext\n\n### 2. Extend, do not modify (open/closed)\n\n### 9. Not until it is needed (YAGNI): the brake on all of the above\n\n```\n### 3. Not a heading\n```\n\n### Plain heading\n";

fn names(list: &[&str]) -> Vec<PrincipleName> {
    list.iter().map(|name| PrincipleName::from(*name)).collect()
}

#[test]
fn pretty_review_reads_the_pages_principles() {
    assert_eq!(
        principles(PAGE),
        names(&[
            "One reason to change",
            "Extend, do not modify",
            "Not until it is needed (YAGNI): the brake on all of the above",
            "Plain heading",
        ])
    );
}

#[test]
fn pretty_review_refuses_a_finding_with_no_principle() {
    let tags = names(&["One reason to change"]);
    let refused = |text: &str| parse_review(text, &tags).expect_err(text);
    assert_eq!(refused("- [Made up] a.rs:3: x — fixed").len(), 1);
    assert!(refused("- [Made up] a.rs:3: x — fixed")[0].contains("not a principle"));
    assert_eq!(refused("- a.rs:3: x — fixed").len(), 1);
    assert_eq!(refused("- [] a.rs:3: x — fixed").len(), 1);
    assert_eq!(refused("- [One reason to change] a.rs:3: x").len(), 1);
    assert_eq!(refused("- [One reason to change] a.rs: x — fixed").len(), 1);
    assert_eq!(
        refused("- [One reason to change] a.rs:3: x — asked 4").len(),
        1
    );
    assert!(refused("").len() == 1);
}

#[test]
fn a_review_reads_its_findings_or_none() {
    let tags = names(&["One reason to change"]);
    let text = "- [One reason to change] src/a.rs:3: does two things — fixed\n\n- [One reason to change] b.rs:9: more — asked #12\n";
    let review = parse_review(text, &tags).expect("parses");
    assert_eq!(review.findings.len(), 2);
    assert_eq!(review.findings[0].place, "src/a.rs:3");
    assert_eq!(review.findings[0].settled, Settled::Fixed);
    assert_eq!(
        review.findings[1].settled,
        Settled::Asked(TicketId::from(12))
    );
    assert_eq!(
        parse_review("No finding.\n", &tags),
        Ok(PrettyReview::default())
    );
}

#[test]
fn a_fast_review_takes_the_fast_tag_alone() {
    let page = names(&["One reason to change"]);
    let tags = ReviewPhase::Fast.tags(&page);
    let line = "- [fast] a.rs:1: 10ms to 4ms — fixed";
    assert_eq!(parse_review(line, &tags).expect("fast").findings.len(), 1);
    assert!(parse_review("- [One reason to change] a.rs:1: x — fixed", &tags).is_err());
    assert!(parse_review(line, &ReviewPhase::Pretty.tags(&page)).is_err());
}

#[test]
fn a_mark_counts_only_from_a_trusted_login() {
    let zaf = Login::from("zaf");
    let other = Login::from("someone");
    let comment = review_comment(ReviewPhase::Pretty, "No finding.");
    assert!(comment.starts_with("<!-- zaf:review pretty -->\n"));
    let trusted = [zaf.clone()];
    assert_eq!(
        read_review(&comment, Some(&zaf), &trusted),
        Some((ReviewPhase::Pretty, "No finding.\n"))
    );
    assert_eq!(read_review(&comment, Some(&other), &trusted), None);
    assert_eq!(read_review(&comment, None, &trusted), None);
}
