//! A release's names: the key it is stored under, its ID, its label and its number (0.6.6
//! design, D1 to D9).

mod entity;
mod id;
mod label;
mod next_number;
mod number;
mod number_rule;
mod order;
mod ship_order;
mod start_check;

pub use entity::Release;
pub use id::{ReleaseId, mint_id};
pub use label::{Label, LabelRefusal, PLACEHOLDER_LABEL, unique};
pub use next_number::next_number;
pub use number::ReleaseNumber;
pub use number_rule::{NumberFacts, NumberRefusal, check_number};
pub use order::{ReleaseOrder, ordered};
pub use ship_order::waits_to_ship;
pub use start_check::unnumbered_refusal;
