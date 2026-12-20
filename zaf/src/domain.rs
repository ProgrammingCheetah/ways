//! The objects of the framework and the text formats they travel in.
//!
//! Nothing here knows a backend: the board, the VCS and the design source are
//! reached only through [`crate::ports`]. [`schedule`] is the scheduling core: where
//! each ticket sits, worked out from facts alone.

mod answer;
mod ask;
mod binary_path;
mod bookkeeper;
mod budget;
mod caller;
mod changed_files;
mod ci;
mod container;
mod deliverables;
mod document_signature;
mod epic;
mod failing_tests;
mod finding;
mod ids;
mod instance;
mod labels;
mod login;
mod login_failure;
mod mcp;
mod memory;
pub mod plan;
pub mod pretty;
mod profile;
mod quote;
mod release;
mod ruling;
pub mod schedule;
pub mod screen;
mod slot;
pub mod spawn;
mod task;
mod text;
mod ticket;
mod version_state;

pub use answer::{
    ANSWER_WORD_LIMIT, Answer, AnswerError, AnsweredQuestion, Citation, QuoteCheckError, Verdict,
};
pub use ask::{
    Ask, AskError, AskKind, Asker, MAX_CONTEXT_LINES, MAX_QUESTIONS, QUESTION_WORD_LIMIT, Question,
    QuestionId,
};
pub use binary_path::without_deleted;
pub use bookkeeper::answer_check::{AnswerFacts, AnswerRefusal, EpicStanding, RefusalText};
pub use bookkeeper::answer_set::{AnswerEntry, AnswerSet, Precedent};
pub use bookkeeper::{
    BatchDue, BatchRule, BookkeeperFailure, BookkeeperRun, CauseMarker, ReplanState, StartAt,
    WaitsOn, answer_check, answer_set, did_not_run, due, failed, left_twice, replan_state,
    waits_on,
};
pub use budget::{Budget, DEFAULT_RESERVE, Fit, SizeTable};
pub use caller::Caller;
pub use changed_files::ChangedFiles;
pub use ci::{PullRequestFilter, WorkflowFilter, checks_expected};
pub use container::{
    ContainerId, ContainerName, ContainerSpec, ImageRef, Mount, ProcessGroup, RuntimeKind,
    StopSignal, VolumeName,
};
pub use deliverables::{
    Deliverable, DeliverableId, RowKind, deliverables, shape_faults, trace_faults, unclear_lines,
};
pub use document_signature::{DocumentSignature, SignatureState, signed_once};
pub use epic::done::{EpicTasks, done_epics};
pub use epic::{
    BodyHash, CHALLENGER_ROLE, ClosedEpic, Epic, EpicRecord, EpicStage, EpicTask, GroupName,
    PLAN_AGAIN_MARK, PLANNING_ROLE, PlanAgain, RELEASE_PREFIX, RecordComment, ReleaseVersion,
    ReplaceRefusal, Signature, SignatureError, all_signed, of_version, release_of, replace_rule,
    report_graph, stale_challenges, with_release,
};
pub use failing_tests::{TestName, failing_tests};
pub use finding::{Finding, FindingSource, Location, Severity};
pub use ids::{CommitId, IdError, PageId, Pid, RepoPath, TicketId, TreeId};
pub use instance::{Instance, InstanceName, InstanceNumber, RoleName};
pub use labels::{PageStatus, TicketState};
pub use login::Login;
pub use login_failure::{RunId, failed_on_login};
pub use mcp::{
    BookkeeperState, Cancel, CommandPath, ForbiddenSection, META_EXIT_KEY, McpCaller, Policy, Tick,
    ToolCall, ToolResult, ToolSpec, Verdict as McpVerdict,
};
pub use memory::{MEBIBYTES_PER_UNIT, Mebibytes, Units};
pub use profile::Profile;
pub use quote::Quote;
pub use release::{
    Label, LabelRefusal, NumberFacts, NumberRefusal, PLACEHOLDER_LABEL, Release, ReleaseId,
    ReleaseNumber, ReleaseOrder, check_number, mint_id, next_number, ordered, unique,
    unnumbered_refusal, waits_to_ship,
};
pub use ruling::{
    Escalated, Escalation, EscalationReason, Escalator, QuestionText, Replan, RuledQuestion,
    RulingBy, RulingGap, RulingRecord, RulingSource, RulingText, ScopeLine, TypedRulingError,
    check_typed_ruling, first_gap, holds_a_zaf_line,
};
pub use schedule::{ActionName, CheckName, PhaseEnd};
pub use slot::{GATE_WAITS_FILE, SLOTS_DIR, SlotRecord};
pub use task::{
    SecurityTrigger, TaskBody, TaskField, TaskModel, TaskProblem, TaskSize, TaskTemplate,
    TaskTemplateError,
};
pub(crate) use text::is_hidden_format;
pub use text::printable;
pub use ticket::{
    DEFAULT_TASK_TYPE, NewEpic, NewTask, OpenTicket, Standing, StandingAt, Ticket, TicketBody,
    TicketSummary, TicketTitle, TicketType, TicketUrl,
};
pub use version_state::{ArchivedBy, Shown, StateAnswers, VersionState};
