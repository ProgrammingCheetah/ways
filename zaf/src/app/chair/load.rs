//! What the chair's read of its project is now: loading, last known, fresh or failed (0.6.5
//! design D25, D26).

use std::time::SystemTime;

/// The four things a read can be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load {
    /// Nothing has been read yet.
    Loading,
    /// The screen an earlier good read left.
    LastKnown {
        /// The time it is of.
        at: SystemTime,
    },
    /// A read of this run.
    Fresh {
        /// The time it is of.
        at: SystemTime,
    },
    /// The last read failed.
    Failed {
        /// Why.
        why: String,
        /// What it last knew.
        had: Had,
    },
}

/// What a failed read still holds from before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Had {
    /// Nothing.
    Nothing,
    /// The screen an earlier run left.
    LastKnown {
        /// The time it is of.
        at: SystemTime,
    },
    /// A read of this run.
    Fresh {
        /// The time it is of.
        at: SystemTime,
    },
}

impl Load {
    /// Whether a section with nothing in it may say so: only a read of this run found it empty;
    /// a read not yet done, a last-known screen and a failed read cannot say it.
    pub fn says_empty(&self) -> bool {
        matches!(self, Self::Fresh { .. })
    }

    /// Whether the chair may sign, rule, start and archive.
    ///
    /// True once a fresh read was had, also when a later read failed; a last-known screen, a
    /// read not yet done and a failure that had no fresh read do not allow it.
    pub fn may_act(&self) -> bool {
        matches!(
            self,
            Self::Fresh { .. }
                | Self::Failed {
                    had: Had::Fresh { .. },
                    ..
                }
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;

    fn at() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(60)
    }

    fn failed(had: Had) -> Load {
        Load::Failed {
            why: "the board is down".to_owned(),
            had,
        }
    }

    #[test]
    fn load_may_act_only_once_a_fresh_read_was_had() {
        assert!(!Load::Loading.may_act());
        assert!(!Load::LastKnown { at: at() }.may_act());
        assert!(Load::Fresh { at: at() }.may_act());
        assert!(!failed(Had::Nothing).may_act());
        assert!(!failed(Had::LastKnown { at: at() }).may_act());
        assert!(failed(Had::Fresh { at: at() }).may_act());
    }

    #[test]
    fn failed_load_keeps_what_it_had() {
        let load = failed(Had::Fresh { at: at() });
        let Load::Failed { why, had } = load else {
            panic!("a failed load");
        };
        assert_eq!(why, "the board is down");
        assert_eq!(had, Had::Fresh { at: at() });
    }
}
