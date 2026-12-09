//! `ci`: wait until no forge check is pending, then each failed check is a must-fix; and
//! whether those failures are the base's.
//!
//! Right after a push the forge lists no checks for a while, so an empty list counts
//! as pending until the grace window, counted from the step's start, has passed; after
//! it an empty list is clean (a pull request that triggers no workflow stays mergeable).

use std::thread;
use std::time::Instant;

use super::StepContext;
use crate::app::check::StepPorts;
use crate::domain::{Finding, FindingSource, Severity};
use crate::ports::{Check, CheckState, Forge, PortError, PrNumber};

pub(super) fn run(
    source: &FindingSource,
    ports: &dyn StepPorts,
    context: &StepContext,
) -> Result<Vec<Finding>, PortError> {
    let forge = ports.forge()?;
    // The record first (D78): a head whose tree the forge's checks already passed is clean.
    if let Ok(Some(head)) = forge.head(context.pr)
        && ports.forge_passed(&head)
    {
        return Ok(Vec::new());
    }
    let started = Instant::now();
    loop {
        let checks = forge.checks(context.pr)?;
        let not_listed_yet = checks.is_empty() && started.elapsed() < context.grace;
        let pending = not_listed_yet
            || checks
                .iter()
                .any(|check| check.state == CheckState::Pending);
        if !pending {
            let findings = checks
                .iter()
                .filter(|check| check.state == CheckState::Failed)
                .map(|check| Finding {
                    source: source.clone(),
                    severity: Severity::MustFix,
                    message: format!("check `{}` failed", check.name),
                    location: None,
                })
                .collect();
            return Ok(findings);
        }
        let left = context.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(PortError::Unavailable(format!(
                "checks on {} still pending",
                context.pr
            )));
        }
        thread::sleep(context.poll.min(left));
    }
}

/// Whether the pull request's failed checks are the base's too (D13): it has at least one, and
/// each also failed at the commit the base branch is at, or zaf's own gate fails on the base's
/// tree. A check with no result there did not fail there, and a read that fails proves nothing.
///
/// The base is read with [`Forge::branch_checks`], which every forge answers for the commit it
/// asks about; [`Forge::checks_at`] on gh answers with the pull request's own checks.
pub(in crate::app::check) fn failures_are_the_bases(
    forge: &dyn Forge,
    ports: &dyn StepPorts,
    pr: PrNumber,
) -> bool {
    let Ok(checks) = forge.checks(pr) else {
        return false;
    };
    let failed = failed_names(&checks);
    if failed.is_empty() {
        return false;
    }
    let at_base = ports
        .base_branch()
        .and_then(|branch| forge.branch_checks(&branch).ok())
        .map(|base| base.checks)
        .unwrap_or_default();
    let base_failed = failed_names(&at_base);
    failed.iter().all(|name| base_failed.contains(name))
        || ports.base_gate() == Some(CheckState::Failed)
}

/// The failed checks' names without the event Forgejo ends them with, so a job that ran for the
/// pull request matches the same job's push run on the base.
fn failed_names(checks: &[Check]) -> Vec<&str> {
    checks
        .iter()
        .filter(|check| check.state == CheckState::Failed)
        .map(|check| {
            let name = check.name.as_ref();
            [" (pull_request)", " (push)"]
                .iter()
                .find_map(|event| name.strip_suffix(event))
                .unwrap_or(name)
        })
        .collect()
}

#[cfg(test)]
mod tests;
