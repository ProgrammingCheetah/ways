//! The local forge, `[forge] kind = "local"` (0.6.1 D5, M3, I5): the Forge port over the store
//! (`store.git`) and the records under `<state>/forge/`, the pull requests' ([`pr_record`]) and
//! the checks' ([`check_record`]).
//!
//! - A pull request is its record. Opening one for a head that has one open answers that one.
//!   Its link is its record file.
//! - `head`, `changed_files` and `branch_checks` read the store; `merged` reads the record's
//!   `merged`, which the merge sets: a squash commit's only parent is the base, so ancestry
//!   cannot tell.
//! - A pull request's check is the check record of its head commit, one check named
//!   [`CHECK_NAME`], whose link is the file the gate's output went to. `check_log` hands back that
//!   output as the failed lines of a failed run, the job being the commit. An open pull request's
//!   head with no record is queued for the local CI, which runs the gate on every open head, so it
//!   reads as the gate pending, with no link.
//! - There are no review comments and no scanning alerts. The hand-off is a field of the record.
//! - A merge squashes, whatever strategy it is asked for, so the base gets one commit per pull
//!   request (the design's call 4), its message the record's title and body. It is made in the
//!   store with no worktree and moves the base only if nobody moved it first.

pub mod check_record;
mod pr_record;
mod store;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use self::check_record::{CheckRecord, Timestamp, output_path, read_check, recorded};
use self::pr_record::PrRecord;
use self::store::{Message, Store};
use crate::domain::ChangedFiles;
use crate::ports::{
    BranchChecks, BranchName, Check, CheckBucket, CheckLink, CheckLog, CheckName, CheckRun,
    CheckState, CommitId, Forge, JobId, MergeOutcome, MergeStrategy, NewPullRequest, Opened,
    PortError, PrLink, PrNumber, PrRef, PullRequest, ReviewComment, ScanningAlert,
};

/// The name of the one check the local CI runs on a commit: the gate.
const CHECK_NAME: &str = "gate";

/// The forge over the store and its records.
#[derive(Debug)]
pub struct LocalForge {
    store: Store,
    records: PathBuf,
}

impl LocalForge {
    /// The forge over the bare repository `store`, keeping its records under `records`
    /// (`<state>/forge`); [`PortError::NotFound`] when `store` is no bare repository.
    pub fn open(store: &Path, records: &Path) -> Result<Self, PortError> {
        Ok(Self {
            store: Store::at(store)?,
            records: records.to_path_buf(),
        })
    }

    /// The record of `pr`.
    fn record(&self, pr: PrNumber) -> Result<PrRecord, PortError> {
        pr_record::read(&self.records, pr)
    }

    /// The commit `pr`'s head branch is at; none when the store no longer has the branch.
    fn head_of(&self, record: &PrRecord) -> Result<Option<CommitId>, PortError> {
        self.store.commit_of(&record.head)
    }

    /// The link of `pr`: its record file.
    fn link(&self, pr: PrNumber) -> PrLink {
        PrLink::from(pr_record::path(&self.records, pr).display().to_string())
    }

    /// The check record of `commit`, with the check it reads as; none when it has none. A
    /// finished record with no end time is an error naming `whose`.
    fn check_at(
        &self,
        commit: &CommitId,
        whose: &str,
    ) -> Result<Option<(CheckRecord, Check)>, PortError> {
        let Some(record) = read_check(&self.records, commit) else {
            return Ok(None);
        };
        let finished_at = record.ended.map(Timestamp::at);
        if record.state != CheckState::Pending && finished_at.is_none() {
            return Err(PortError::Backend(format!(
                "the check of {whose} at {commit} finished with no end time"
            )));
        }
        let check = Check {
            name: CheckName::from(CHECK_NAME),
            state: record.state,
            finished_at,
        };
        Ok(Some((record, check)))
    }

    /// The checks of `pr` at `head`, or at its head now when none is given.
    fn checks_of(&self, pr: PrNumber, head: Option<CommitId>) -> Result<Vec<Check>, PortError> {
        Ok(self
            .check_of(pr, head)?
            .map(|(_, check)| check)
            .into_iter()
            .collect())
    }

    /// The one check of `pr` at `head`, or at its head now when none is given, with its record
    /// when it has one. An open pull request's head now with no record is queued: the local CI
    /// runs the gate on every such head while a CI checkout is free (D6), so it reads as the gate
    /// pending, never as no check. A head the pull request has left, or a merged one, reads as
    /// recorded.
    fn check_of(
        &self,
        pr: PrNumber,
        head: Option<CommitId>,
    ) -> Result<Option<(Option<CheckRecord>, Check)>, PortError> {
        let record = self.record(pr)?;
        let now = self.head_of(&record)?;
        let Some(head) = head.or_else(|| now.clone()) else {
            return Ok(None);
        };
        if let Some((found, check)) = self.check_at(&head, &pr.to_string())? {
            return Ok(Some((Some(found), check)));
        }
        let queued = record.merged.is_none() && now.as_ref() == Some(&head);
        Ok(queued.then(|| {
            let check = Check {
                name: CheckName::from(CHECK_NAME),
                state: CheckState::Pending,
                finished_at: None,
            };
            (None, check)
        }))
    }
}

impl Forge for LocalForge {
    fn merged_from(
        &self,
        _head: &crate::ports::BranchName,
        _base: &crate::ports::BranchName,
    ) -> Result<Option<crate::ports::PrRef>, PortError> {
        Err(crate::ports::cannot_tell_a_merge())
    }

    fn checks(&self, pr: PrNumber) -> Result<Vec<Check>, PortError> {
        self.checks_of(pr, None)
    }

    fn branch_checks(&self, branch: &BranchName) -> Result<BranchChecks, PortError> {
        let Some(head) = self.store.commit_of(branch)? else {
            return Ok(BranchChecks {
                head: None,
                checks: Vec::new(),
                reached_at: None,
            });
        };
        let checks = self
            .check_at(&head, branch.as_str())?
            .map(|(_, check)| check)
            .into_iter()
            .collect();
        let reached_at = self.store.commit_time(&head).ok();
        Ok(BranchChecks {
            head: Some(head),
            checks,
            reached_at,
        })
    }

    fn review_comments(&self, pr: PrNumber) -> Result<Vec<ReviewComment>, PortError> {
        self.record(pr)?;
        Ok(Vec::new())
    }

    fn checks_at(&self, pr: PrNumber, head: Option<&str>) -> Result<Vec<Check>, PortError> {
        self.checks_of(pr, head.map(CommitId::from))
    }

    fn pull_request(&self, pr: PrNumber) -> Result<PullRequest, PortError> {
        let record = self.record(pr)?;
        let merged_at = record
            .merged
            .as_ref()
            .map(|commit| self.store.commit_time(commit))
            .transpose()?;
        Ok(PullRequest {
            opened_at: record.opened.at(),
            merged_at,
            mergeable: None,
            head: self.head_of(&record)?.map(|id| id.as_str().to_owned()),
            merged: record.merged.is_some(),
        })
    }

    fn head(&self, pr: PrNumber) -> Result<Option<String>, PortError> {
        let record = self.record(pr)?;
        Ok(self.head_of(&record)?.map(|id| id.as_str().to_owned()))
    }

    fn merged(&self, pr: PrNumber) -> Result<bool, PortError> {
        Ok(self.record(pr)?.merged.is_some())
    }

    fn changed_files(&self, pr: PrNumber) -> Result<ChangedFiles, PortError> {
        let record = self.record(pr)?;
        let missing = |branch: &BranchName| {
            PortError::NotFound(format!(
                "branch {} of pull request {pr} in the store",
                branch.as_str()
            ))
        };
        let head = self
            .head_of(&record)?
            .ok_or_else(|| missing(&record.head))?;
        let base = self
            .store
            .commit_of(&record.base)?
            .ok_or_else(|| missing(&record.base))?;
        Ok(ChangedFiles::complete(self.store.changed(&base, &head)?))
    }

    fn scanning_alerts(&self, pr: PrNumber) -> Result<Vec<ScanningAlert>, PortError> {
        self.record(pr)?;
        Ok(Vec::new())
    }

    fn handoff(&self, pr: PrNumber) -> Result<Option<String>, PortError> {
        Ok(self.record(pr)?.handoff)
    }

    fn set_handoff(&self, pr: PrNumber, text: &str) -> Result<(), PortError> {
        pr_record::update(&self.records, pr, |record| {
            record.handoff = Some(text.to_owned());
            Ok(())
        })
    }

    fn open_pull_request(&self, request: &NewPullRequest) -> Result<Opened, PortError> {
        for branch in [&request.head, &request.base] {
            if !branch.is_usable() || self.store.commit_of(branch)?.is_none() {
                return Err(PortError::Backend(format!(
                    "the local forge's store has no branch `{}`",
                    branch.as_str()
                )));
            }
        }
        let record = PrRecord {
            head: request.head.clone(),
            base: request.base.clone(),
            title: request.title.clone(),
            body: request.body.clone(),
            opened: Timestamp::new(whole_seconds(SystemTime::now())),
            merged: None,
            handoff: None,
        };
        let open_for_head = || {
            for pr in pr_record::numbers(&self.records)? {
                let other = self.record(pr)?;
                if other.head == request.head && other.merged.is_none() {
                    return Ok(Some(pr));
                }
            }
            Ok(None)
        };
        let (pr, new) = pr_record::open(&self.records, &record, open_for_head)?;
        let found = PrRef::new(pr, self.link(pr));
        Ok(if new {
            Opened::New(found)
        } else {
            Opened::AlreadyOpen(found)
        })
    }

    fn default_branch(&self) -> Result<BranchName, PortError> {
        self.store.default_branch()
    }

    fn merge_pull_request(
        &self,
        pr: PrNumber,
        strategy: MergeStrategy,
        head: Option<&CommitId>,
    ) -> Result<MergeOutcome, PortError> {
        // Both strategies squash: the base gets one commit per pull request (the design's call 4).
        let _ = strategy;
        pr_record::update(&self.records, pr, |record| {
            if record.merged.is_some() {
                return Ok(MergeOutcome::AlreadyMerged);
            }
            let at = self.head_of(record)?.ok_or_else(|| {
                PortError::Rejected(format!(
                    "pull request {pr}: its branch {} is gone from the store",
                    record.head.as_str()
                ))
            })?;
            if let Some(pinned) = head
                && pinned != &at
            {
                return Err(PortError::Rejected(format!(
                    "pull request {pr} is at {at}, not {pinned}"
                )));
            }
            let old = self.store.commit_of(&record.base)?.ok_or_else(|| {
                PortError::Rejected(format!(
                    "pull request {pr}: its base {} is gone from the store",
                    record.base.as_str()
                ))
            })?;
            let message = Message {
                title: record.title.as_str(),
                body: record.body.as_str(),
            };
            let squash = self.store.squash(&record.base, &old, &at, &message)?;
            record.merged = Some(squash);
            Ok(MergeOutcome::Merged)
        })
    }

    fn check_runs(&self, pr: PrNumber) -> Result<Vec<CheckRun>, PortError> {
        // A queued run has no output yet, so no link.
        Ok(self
            .check_of(pr, None)?
            .map(|(record, check)| CheckRun {
                bucket: bucket_of(check.state),
                name: check.name,
                link: record.map(|record| {
                    CheckLink::from(output_path(&self.records, &record).display().to_string())
                }),
            })
            .into_iter()
            .collect())
    }

    fn check_log(&self, link: &CheckLink) -> Result<CheckLog, PortError> {
        let wanted = Path::new(link.as_str());
        let found = recorded(&self.records).into_iter().find_map(|commit| {
            let record = read_check(&self.records, &commit)?;
            (output_path(&self.records, &record) == wanted).then_some((commit, record))
        });
        let Some((commit, record)) = found else {
            return Ok(CheckLog::NoJob);
        };
        let lines = if record.state == CheckState::Failed {
            std::fs::read_to_string(wanted).map_err(|error| {
                PortError::Backend(format!(
                    "the gate's output {} of {commit}: {error}",
                    wanted.display()
                ))
            })?
        } else {
            String::new()
        };
        Ok(CheckLog::Failed {
            job: JobId::from(commit.as_str()),
            lines,
        })
    }
}

/// The bucket a check run of `state` lists in.
fn bucket_of(state: CheckState) -> CheckBucket {
    match state {
        CheckState::Pending => CheckBucket::Pending,
        CheckState::Passed => CheckBucket::Pass,
        CheckState::Failed => CheckBucket::Fail,
    }
}

/// `at` cut to its whole second, as a commit's time is, so a merge's time is never before the
/// opening it follows.
fn whole_seconds(at: SystemTime) -> SystemTime {
    let seconds = at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    UNIX_EPOCH + Duration::from_secs(seconds)
}

#[cfg(test)]
mod tests;
