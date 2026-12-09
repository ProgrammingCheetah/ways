//! The tick's record (release 0.6.3, E1 D1): what one tick left in the trace, and what the last
//! ones add up to.
//!
//! Interface `tick.record`: `text_newtype! { TickFailure } pub struct TickRecord { pub at:
//! SystemTime, pub failure: Option<TickFailure> } pub struct LastTicks { pub last:
//! Option<TickRecord>, pub failed_in_a_row: u32 } pub fn last_ticks(records: &[TickRecord]) ->
//! LastTicks`.

use std::time::SystemTime;

use crate::newtype::text_newtype;

text_newtype! {
    /// The sentence a stopped tick gave for stopping.
    TickFailure
}

/// One tick as the trace holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TickRecord {
    /// When the tick ran.
    pub at: SystemTime,
    /// Why it stopped; none when it ran.
    pub failure: Option<TickFailure>,
}

/// The last tick, and how many in a row, ending at it, failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastTicks {
    /// The newest tick; none when there is none.
    pub last: Option<TickRecord>,
    /// The failed ticks in a row, counting back from the newest.
    pub failed_in_a_row: u32,
}

/// The last tick and the failures in a row, worked out from `records` (oldest first) and never
/// stored: the newest record, and how many failed in a row counting back from it.
pub fn last_ticks(records: &[TickRecord]) -> LastTicks {
    let failed = records
        .iter()
        .rev()
        .take_while(|record| record.failure.is_some())
        .count();
    LastTicks {
        last: records.last().cloned(),
        failed_in_a_row: u32::try_from(failed).unwrap_or(u32::MAX),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    fn tick(at: u64, failure: Option<&str>) -> TickRecord {
        TickRecord {
            at: UNIX_EPOCH + Duration::from_secs(at),
            failure: failure.map(TickFailure::from),
        }
    }

    #[test]
    fn last_ticks_counts_failures_in_a_row() {
        assert_eq!(last_ticks(&[]).failed_in_a_row, 0);
        assert_eq!(last_ticks(&[]).last, None);
        let records = [
            tick(1, Some("old")),
            tick(2, None),
            tick(3, Some("a")),
            tick(4, Some("b")),
        ];
        let found = last_ticks(&records);
        assert_eq!(found.failed_in_a_row, 2);
        assert_eq!(found.last, Some(records[3].clone()));
        assert_eq!(
            last_ticks(&[tick(1, Some("a")), tick(2, None)]).failed_in_a_row,
            0
        );
    }
}
