//! The objects of the framework and the text formats they travel in.
//!
//! Nothing here knows a backend: the board, the VCS and the design source are
//! reached only through [`crate::ports`]. [`schedule`] is the scheduling core: where
//! each ticket sits, worked out from facts alone.

mod answer;
mod ask;
mod binary_path;
mod budget;
mod caller;
mod changed_files;
mod ci;
mod container;
mod document_signature;
mod epic;
mod finding;
mod ids;
mod instance;
mod labels;
mod login;
mod mcp;
mod memory;
pub mod plan;
mod profile;
mod quote;
mod ruling;
pub mod schedule;
pub mod screen;
mod slot;
mod task;
mod text;
mod ticket;

pub use answer::{
    ANSWER_WORD_LIMIT, Answer, AnswerError, AnsweredQuestion, Citation, QuoteCheckError, Verdict,
};
pub use ask::{
    Ask, AskError, AskKind, Asker, MAX_CONTEXT_LINES, MAX_QUESTIONS, QUESTION_WORD_LIMIT, Question,
    QuestionId,
};
pub use binary_path::without_deleted;
pub use budget::{Budget, DEFAULT_RESERVE, Fit, SizeTable};
pub use caller::Caller;
pub use changed_files::ChangedFiles;
pub use ci::{PullRequestFilter, WorkflowFilter, checks_expected};
pub use container::{
    ContainerId, ContainerName, ContainerSpec, ImageRef, Mount, RuntimeKind, VolumeName,
};
pub use document_signature::{DocumentSignature, SignatureState};
pub use epic::{
    BodyHash, CHALLENGER_ROLE, Epic, EpicRecord, EpicStage, EpicTask, GroupName, PLANNING_ROLE,
    RELEASE_PREFIX, RecordComment, Signature, SignatureError, all_signed, of_version, release_of,
    report_graph, with_release,
};
pub use finding::{Finding, FindingSource, Location, Severity};
pub use ids::{CommitId, IdError, PageId, Pid, RepoPath, TicketId, TreeId};
pub use instance::{Instance, InstanceName, InstanceNumber, RoleName};
pub use labels::{PageStatus, TicketState};
pub use login::Login;
pub use mcp::{
    Cancel, CommandPath, ForbiddenSection, META_EXIT_KEY, McpCaller, Policy, Tick, ToolCall,
    ToolResult, ToolSpec, Verdict as McpVerdict,
};
pub use memory::{MEBIBYTES_PER_UNIT, Mebibytes, Units};
pub use profile::Profile;
pub use quote::Quote;
pub use ruling::{RulingGap, TypedRulingError, check_typed_ruling, first_gap};
pub use schedule::{ActionName, CheckName, PhaseEnd};
pub use slot::{SLOTS_DIR, SlotRecord};
pub use task::{
    SecurityTrigger, TaskBody, TaskField, TaskModel, TaskProblem, TaskSize, TaskTemplate,
    TaskTemplateError,
};
pub use text::printable;
pub use ticket::{
    DEFAULT_TASK_TYPE, NewEpic, NewTask, OpenTicket, Standing, StandingAt, Ticket, TicketBody,
    TicketSummary, TicketTitle, TicketType, TicketUrl,
};
