//! The forge contract as one suite over any forge (0.6.1 D5): what every backend behind
//! [`Forge`] does, checked the same way on each, as `board_contract.rs` checks every board.
//!
//! A forge's test builds a [`ForgeFixture`], the forge and its backend's own ways to arrange
//! what the port does not offer (a branch, a check), and calls [`forge_contract`]. Each check
//! makes its own branch and opens its own pull request on it, so the checks share nothing but
//! the base.

use std::thread;
use std::time::Duration;

use zaf::ports::{
    BranchName, CheckBucket, CheckState, CommitId, Forge, MergeOutcome, MergeStrategy,
    NewPullRequest, Opened, PortError, PrBody, PrRef, PrTitle,
};

/// One forge under the contract, with the backend's own ways to arrange what the port does not
/// offer:
///
/// - `forge` is the forge under test.
/// - `base` is the branch pull requests merge into.
/// - `new_head(name)` makes a branch off the base that changes one file, named from `name`, and
///   answers its name.
/// - `record_check(head, state)` makes the forge's check for that branch's head read as the
///   state; the latest record for a branch is where its check stands.
///
/// The shape is the interface as the ticket writes it (#1542), on one line so it reads as written.
#[allow(
    clippy::type_complexity,
    reason = "the fixture's shape is the interface as written (#1542)"
)]
#[rustfmt::skip]
pub struct ForgeFixture<F: Forge> { pub forge: F, pub base: BranchName, pub new_head: Box<dyn Fn(&str) -> BranchName>, pub record_check: Box<dyn Fn(&BranchName, CheckState)> }

/// How many times a merge the forge cannot make yet is tried, and the wait between two tries.
const MERGE_TRIES: u32 = 10;
const MERGE_WAIT: Duration = Duration::from_secs(2);

/// Runs every check of the contract on the fixture's forge.
pub fn forge_contract<F: Forge>(fixture: &ForgeFixture<F>) {
    a_pull_request_opens_once(fixture);
    a_new_pull_request_reads_its_head_and_its_one_file(fixture);
    checks_read_as_recorded(fixture);
    the_handoff_is_replaced_in_place(fixture);
    a_merge_is_pinned_to_the_head(fixture);
}

/// The request for a pull request of `head` into the base.
fn request<F: Forge>(fixture: &ForgeFixture<F>, head: &BranchName) -> NewPullRequest {
    NewPullRequest {
        head: head.clone(),
        base: fixture.base.clone(),
        title: PrTitle::from("zaf forge contract"),
        body: PrBody::from("Opened by the zaf forge contract."),
    }
}

/// A new branch named from `word`, and the pull request newly opened for it.
fn open<F: Forge>(fixture: &ForgeFixture<F>, word: &str) -> (BranchName, PrRef) {
    let head = (fixture.new_head)(word);
    match fixture.forge.open_pull_request(&request(fixture, &head)) {
        Ok(Opened::New(pr)) => (head, pr),
        other => panic!("the fresh branch `{}` opened {other:?}", head.as_str()),
    }
}

/// Opening again for the same head opens nothing and hands back the one open.
fn a_pull_request_opens_once<F: Forge>(fixture: &ForgeFixture<F>) {
    let (head, opened) = open(fixture, "opens-once");
    assert!(
        !opened.link.as_str().is_empty(),
        "a pull request carries its link: {opened:?}"
    );
    assert_eq!(
        fixture.forge.open_pull_request(&request(fixture, &head)),
        Ok(Opened::AlreadyOpen(opened))
    );
}

/// A new pull request is open and unmerged, at its branch's commit, changing the one file.
fn a_new_pull_request_reads_its_head_and_its_one_file<F: Forge>(fixture: &ForgeFixture<F>) {
    let forge = &fixture.forge;
    let (head, opened) = open(fixture, "reads");
    let pr = opened.number;
    let read = forge.pull_request(pr).expect("the pull request reads");
    assert!(!read.merged);
    assert_eq!(read.merged_at, None);
    let at = read.head.expect("a new pull request has a head");
    assert_eq!(forge.head(pr), Ok(Some(at.clone())));
    assert_eq!(forge.merged(pr), Ok(false));
    let branch = forge.branch_checks(&head).expect("the branch reads");
    assert_eq!(branch.head, Some(CommitId::from(at.as_str())));
    let files = forge.changed_files(pr).expect("the files read");
    assert_eq!(files.paths.len(), 1, "one file changes: {files:?}");
    assert!(!files.cut_short);
    assert_eq!(forge.review_comments(pr), Ok(Vec::new()));
    assert_eq!(forge.scanning_alerts(pr), Ok(Vec::new()));
}

/// A new pull request has no check yet, or, on a forge whose own CI queues every head (the local
/// forge's, D6), its one check pending; each record then stands alone as its one check, finished
/// unless it is pending, and the runs list it in the bucket of its state.
fn checks_read_as_recorded<F: Forge>(fixture: &ForgeFixture<F>) {
    let forge = &fixture.forge;
    let (head, opened) = open(fixture, "checks");
    let pr = opened.number;
    let new = forge.checks(pr).expect("the checks read");
    assert!(
        new.is_empty()
            || (new.len() == 1
                && new[0].state == CheckState::Pending
                && new[0].finished_at.is_none()),
        "no check yet, or one queued: {new:?}"
    );
    let runs = forge.check_runs(pr).expect("the runs read");
    assert_eq!(runs.len(), new.len(), "a run for each check: {runs:?}");
    assert!(
        runs.iter().all(|run| run.bucket == CheckBucket::Pending),
        "{runs:?}"
    );
    for (state, bucket) in [
        (CheckState::Pending, CheckBucket::Pending),
        (CheckState::Failed, CheckBucket::Fail),
        (CheckState::Passed, CheckBucket::Pass),
    ] {
        (fixture.record_check)(&head, state);
        let checks = forge.checks(pr).expect("the checks read");
        assert_eq!(checks.len(), 1, "the latest record stands: {checks:?}");
        assert_eq!(checks[0].state, state);
        assert_eq!(
            checks[0].finished_at.is_some(),
            state != CheckState::Pending,
            "finished unless pending: {checks:?}"
        );
        let runs = forge.check_runs(pr).expect("the runs read");
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert_eq!(runs[0].bucket, bucket);
        assert_eq!(runs[0].name, checks[0].name);
        let at = forge.pull_request(pr).expect("the pull request reads").head;
        assert_eq!(forge.checks_at(pr, at.as_deref()), Ok(checks));
    }
}

/// The hand-off is none until set, and a second replaces the first.
fn the_handoff_is_replaced_in_place<F: Forge>(fixture: &ForgeFixture<F>) {
    let forge = &fixture.forge;
    let (_, opened) = open(fixture, "handoff");
    let pr = opened.number;
    assert_eq!(forge.handoff(pr), Ok(None));
    forge
        .set_handoff(pr, "first hand-off")
        .expect("the hand-off posts");
    assert_eq!(forge.handoff(pr), Ok(Some("first hand-off".to_owned())));
    forge
        .set_handoff(pr, "second hand-off")
        .expect("the hand-off is replaced");
    assert_eq!(forge.handoff(pr), Ok(Some("second hand-off".to_owned())));
}

/// A merge pinned to another head is refused and merges nothing; pinned to the head it merges,
/// once.
fn a_merge_is_pinned_to_the_head<F: Forge>(fixture: &ForgeFixture<F>) {
    let forge = &fixture.forge;
    let (_, opened) = open(fixture, "merges");
    let pr = opened.number;
    let elsewhere = CommitId::from("0000000000000000000000000000000000000000");
    let refused = forge.merge_pull_request(pr, MergeStrategy::Merge, Some(&elsewhere));
    assert!(
        matches!(refused, Err(PortError::Rejected(_))),
        "got {refused:?}"
    );
    assert_eq!(
        forge.merged(pr),
        Ok(false),
        "a refused merge merges nothing"
    );

    let at = forge
        .head(pr)
        .expect("the head reads")
        .expect("a new pull request has a head");
    let head = CommitId::from(at.as_str());
    let mut tries = 0;
    let outcome = loop {
        tries += 1;
        match forge.merge_pull_request(pr, MergeStrategy::Merge, Some(&head)) {
            Err(PortError::Conflict(why)) if tries < MERGE_TRIES => {
                eprintln!("try {tries}: {why}");
                thread::sleep(MERGE_WAIT);
            }
            outcome => break outcome,
        }
    };
    assert_eq!(outcome, Ok(MergeOutcome::Merged));
    assert_eq!(
        forge.merge_pull_request(pr, MergeStrategy::Merge, None),
        Ok(MergeOutcome::AlreadyMerged)
    );
    assert_eq!(forge.merged(pr), Ok(true));
    let merged = forge.pull_request(pr).expect("the pull request reads");
    assert!(merged.merged);
    assert!(merged.merged_at.is_some());
    assert!(merged.merged_at >= Some(merged.opened_at));
}
