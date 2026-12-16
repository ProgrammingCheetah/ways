//! A forge that records a `forge` pass when it reads every check at a commit green (0.6.3 D78).
//!
//! [`RecordingForge`] wraps the forge the manifest names and forwards each call. When a read of
//! checks (a branch's, or a pull request's at a head the caller names) comes back with checks and all of them
//! passed, it asks the VCS for the tree of the commit they were read at and records a
//! [`PassKind::Forge`] pass for it, keyed by the names of the checks that passed
//! ([`forge_key`]). The record is a cache: a commit the repository does not hold, or a record
//! that does not write, records nothing and never fails the read. A pass of zaf's own gate is
//! another kind and never stands for this one, nor the reverse.
//!
//! A forge may read a pull request's checks by the pull request alone (gh), whatever head it is
//! given: the checks are then the head's of now, and the named head's only while it still is the
//! head. So a pull request's green checks are recorded only once the forge says the named head is
//! its head still, asked once for each tree not yet recorded; a stale head records nothing.

use std::path::PathBuf;

use crate::app::local_ci::{GateKey, forge_key, passed, record_pass};
use crate::ports::{
    AccessCheck, BranchChecks, BranchName, ChangedFiles, Check, CheckLink, CheckLog, CheckRun,
    CheckState, CommitId, Forge, MergeOutcome, MergeStrategy, NewPullRequest, Opened, PortError,
    PrNumber, PrRef, PullRequest, ReviewComment, ScanningAlert, Vcs,
};

/// A forge that records a pass for each tree whose checks it reads all green.
pub struct RecordingForge {
    inner: Box<dyn Forge>,
    vcs: Box<dyn Vcs>,
    root: PathBuf,
    state: PathBuf,
}

impl RecordingForge {
    /// `inner`, recording under the state folder `state` the trees of the repository at `root`,
    /// which `vcs` reads.
    pub fn new(
        inner: Box<dyn Forge>,
        vcs: Box<dyn Vcs>,
        root: impl Into<PathBuf>,
        state: impl Into<PathBuf>,
    ) -> Self {
        Self {
            inner,
            vcs,
            root: root.into(),
            state: state.into(),
        }
    }

    /// Records the pass for `head`'s tree when `names` is not empty and every check passed.
    fn record(&self, head: &str, names: Option<Vec<String>>) {
        if let Some(key) = self.key(head, names) {
            let _ = record_pass(&self.state, &key);
        }
    }

    /// The pass `names` would record for `head`'s tree: none when a check did not pass, there is
    /// none, or the repository does not hold `head`.
    fn key(&self, head: &str, names: Option<Vec<String>>) -> Option<GateKey> {
        let names = names.filter(|names| !names.is_empty())?;
        let tree = self.vcs.tree_of(&self.root, &CommitId::from(head)).ok()?;
        Some(forge_key(&tree, &names))
    }
}

/// The names of `checks` when every one passed; none when one has not.
fn all_green(checks: &[Check]) -> Option<Vec<String>> {
    checks
        .iter()
        .all(|check| check.state == CheckState::Passed)
        .then(|| {
            checks
                .iter()
                .map(|check| check.name.as_str().to_owned())
                .collect()
        })
}

impl Forge for RecordingForge {
    fn checks(&self, pr: PrNumber) -> Result<Vec<Check>, PortError> {
        // A read by the pull request alone names no commit, and finding it costs a second read of
        // the pull request: nothing is recorded (`checks_at` is given the head).
        self.inner.checks(pr)
    }

    fn branch_checks(&self, branch: &BranchName) -> Result<BranchChecks, PortError> {
        let read = self.inner.branch_checks(branch)?;
        if let Some(head) = &read.head {
            self.record(head.as_str(), all_green(&read.checks));
        }
        Ok(read)
    }

    fn review_comments(&self, pr: PrNumber) -> Result<Vec<ReviewComment>, PortError> {
        self.inner.review_comments(pr)
    }

    fn checks_at(&self, pr: PrNumber, head: Option<&str>) -> Result<Vec<Check>, PortError> {
        let checks = self.inner.checks_at(pr, head)?;
        if let Some(head) = head
            && let Some(key) = self.key(head, all_green(&checks))
            && !passed(&self.state, &key)
            // Read after the checks: a forge that ignores `head` read the head of now, which the
            // named head is only while the pull request is still at it.
            && self.inner.head(pr).ok().flatten().as_deref() == Some(head)
        {
            let _ = record_pass(&self.state, &key);
        }
        Ok(checks)
    }

    fn pull_request(&self, pr: PrNumber) -> Result<PullRequest, PortError> {
        self.inner.pull_request(pr)
    }

    fn head(&self, pr: PrNumber) -> Result<Option<String>, PortError> {
        self.inner.head(pr)
    }

    fn merged(&self, pr: PrNumber) -> Result<bool, PortError> {
        self.inner.merged(pr)
    }

    fn changed_files(&self, pr: PrNumber) -> Result<ChangedFiles, PortError> {
        self.inner.changed_files(pr)
    }

    fn scanning_alerts(&self, pr: PrNumber) -> Result<Vec<ScanningAlert>, PortError> {
        self.inner.scanning_alerts(pr)
    }

    fn handoff(&self, pr: PrNumber) -> Result<Option<String>, PortError> {
        self.inner.handoff(pr)
    }

    fn set_handoff(&self, pr: PrNumber, text: &str) -> Result<(), PortError> {
        self.inner.set_handoff(pr, text)
    }

    fn open_pull_request(&self, request: &NewPullRequest) -> Result<Opened, PortError> {
        self.inner.open_pull_request(request)
    }

    fn default_branch(&self) -> Result<BranchName, PortError> {
        self.inner.default_branch()
    }

    fn merge_pull_request(
        &self,
        pr: PrNumber,
        strategy: MergeStrategy,
        head: Option<&CommitId>,
    ) -> Result<MergeOutcome, PortError> {
        self.inner.merge_pull_request(pr, strategy, head)
    }

    fn merged_from(
        &self,
        head: &BranchName,
        base: &BranchName,
    ) -> Result<Option<PrRef>, PortError> {
        self.inner.merged_from(head, base)
    }

    fn check_runs(&self, pr: PrNumber) -> Result<Vec<CheckRun>, PortError> {
        // Runs read by the pull request alone name no commit: nothing is recorded.
        self.inner.check_runs(pr)
    }

    fn check_log(&self, link: &CheckLink) -> Result<CheckLog, PortError> {
        self.inner.check_log(link)
    }

    fn access(&self) -> Vec<AccessCheck> {
        self.inner.access()
    }
}

#[cfg(test)]
mod tests;
