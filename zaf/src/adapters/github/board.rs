//! The board on GitHub: board kinds `github-issues` and `github-projects`.
//!
//! Both keep tickets as the issues of one repository, with their comments, claims, questions,
//! sub-issues and kind labels. They differ only in where a task's state lives, which a
//! [`StateStore`] decides: labels on the issue, or a field of a GitHub Project.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::GhCommand;
use super::command::{GraphqlValue, number_from_url};
use super::rows::{
    AUTHOR_FIELDS, AuthorRow, BatchData, BatchIssue, ISSUE_FIELDS, IssueRow, NameRow,
    OPEN_TICKET_FIELDS, OPENED_FIELDS, OpenedRow, PageData, STANDING_FIELDS, StandingRow,
    TICKET_LIST_FIELDS, TimedCommentRow,
};
use super::state::{LabelState, ProjectRef, ProjectState, StateStore};
use crate::adapters::issues::{
    DOOR_LABEL, EPIC_LABEL, ESCALATED_LABEL, GROUP_COLOR, GROUP_PREFIX, QUESTION_LABEL, TASK_LABEL,
    TrustedLogins, can_wait, group, keeps_state_on_release, waits_on_ruling,
};
use crate::adapters::notes::{
    EpicNotes, LeaseNote, SIGNATURE_TEXT, escalation_of, escalation_to_write, existing_report,
    held_by, live_claim, marked, recorded_escalation, recorded_ruling, recorded_ruling_record,
    release_line, report_marker, ruling_comment, signature_marker, trusted_ruling,
};
use crate::domain::schedule::Priority;
use crate::domain::{
    ClosedEpic, Epic, EpicTask, Escalated, Escalation, Instance, NewEpic, NewTask, OpenTicket,
    ReleaseVersion, RuledQuestion, RulingRecord, Signature, Standing, StandingAt, Ticket, TicketId,
    TicketState, TicketType,
};
use crate::manifest::RepoName;
use crate::ports::{Board, ClaimOutcome, ClaimRecord, IssueTypes, Login, NewQuestion, PortError};

/// The most issues one list call reads.
const LIST_LIMIT: &str = "1000";
/// The states a paged list reads (see [`GithubBoard::labelled`]), in GraphQL's words.
const OPEN_ISSUES: &str = "OPEN";
const ALL_ISSUES: &str = "OPEN, CLOSED";
/// What a paged list of questions asks of each issue: what its ticket is read from.
const PAGED_QUESTION: &str = "number title body labels(first: 100) { nodes { name } }";
/// What a paged list asks of each issue it reads escalations from.
const PAGED_COMMENTED: &str = "number state labels(first: 100) { nodes { name } } \
    comments(first: 100) { totalCount nodes { body url createdAt author { login } } }";
/// The state gh prints for an open issue.
const OPEN: &str = "OPEN";
/// What a pull request's URL holds and an issue's does not.
const PULL_PATH: &str = "/pull/";

/// The close reason of an issue closed as not planned.
const NOT_PLANNED: &str = "NOT_PLANNED";

/// The close reason of an issue closed as a duplicate.
const DUPLICATE: &str = "DUPLICATE";

/// The issue types a repository defines.
const ISSUE_TYPES: &str = "query($owner: String!, $name: String!) { \
    repository(owner: $owner, name: $name) { issueTypes(first: 50) { nodes { name } } } }";

/// The fields of an issue the batched read asks for: [`ISSUE_FIELDS`] in GraphQL's words.
pub(super) const BATCH_ISSUE: &str = "number title body state labels(first: 100) { totalCount nodes { name } } \
    parent { number } issueType { name } \
    comments(first: 100) { totalCount nodes { body url createdAt author { login } } }";

/// What [`ISSUE_TYPES`] returns.
#[derive(Debug, serde::Deserialize)]
struct TypesData {
    repository: Option<TypesRepository>,
}

/// The repository of a [`TypesData`]; an owner without issue types returns none.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TypesRepository {
    issue_types: Option<TypeNodes>,
}

/// The nodes of the `issueTypes` connection.
#[derive(Debug, serde::Deserialize)]
struct TypeNodes {
    nodes: Vec<NameRow>,
}

/// A board kept as the issues of one GitHub repository.
///
/// A task is an issue labelled `task`, its epic the issue it is a sub-issue of;
/// its state is one [`TicketState`], kept where `S` keeps it. A claim is the `claimed`
/// state plus a `claimed by …` comment; a heartbeat is a new `heartbeat …` comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubBoard<S = LabelState> {
    gh: GhCommand,
    store: S,
    trusted: TrustedLogins,
}

/// The board on GitHub Projects: the issues of one repository, each task's state in a
/// single-select field of a Project.
pub type GithubProjectBoard = GithubBoard<ProjectState>;

impl From<GhCommand> for GithubBoard<LabelState> {
    /// The issues board: state as labels.
    fn from(gh: GhCommand) -> Self {
        Self {
            gh,
            store: LabelState,
            trusted: TrustedLogins::default(),
        }
    }
}

impl GithubBoard<ProjectState> {
    /// The Projects board: the issues of `gh`'s repository, their states in `project`.
    pub fn on_project(gh: GhCommand, project: ProjectRef) -> Self {
        Self {
            gh,
            store: ProjectState::new(project),
            trusted: TrustedLogins::default(),
        }
    }
}

impl<S: StateStore> GithubBoard<S> {
    /// The board trusting the zaf comments of `logins` (the manifest's list); with none, only
    /// the login gh posts as.
    pub fn trusting(mut self, logins: Vec<Login>) -> Self {
        self.trusted = TrustedLogins::listed(logins);
        self
    }

    /// The states the issue read as `row` has.
    fn states(&self, row: &IssueRow) -> Result<Vec<TicketState>, PortError> {
        self.store.states(&self.gh, row.number, &row.labels)
    }

    /// The state of each issue in `rows`, read at once.
    fn states_of(&self, rows: &[IssueRow]) -> Result<BTreeMap<u64, TicketState>, PortError> {
        let issues: Vec<(u64, &[NameRow])> = rows
            .iter()
            .map(|row| (row.number, row.labels.as_slice()))
            .collect();
        self.store.states_of(&self.gh, &issues)
    }

    /// Adds `add` and drops `remove` on the issue read as `row`.
    fn change(
        &self,
        row: &IssueRow,
        add: Option<TicketState>,
        remove: &[TicketState],
    ) -> Result<(), PortError> {
        self.store
            .change(&self.gh, row.number, &row.labels, add, remove)
    }

    /// The tickets of `rows`, each with its state.
    fn tickets(&self, rows: &[IssueRow]) -> Result<Vec<Ticket>, PortError> {
        let states = self.states_of(rows)?;
        Ok(rows
            .iter()
            .map(|row| row.ticket(self.gh.repo(), states.get(&row.number).copied()))
            .collect())
    }

    /// The open issues labelled `task` in `state`, in issue order, each read in that state.
    fn open_tasks_in(&self, state: TicketState) -> Result<Vec<Ticket>, PortError> {
        let mut rows =
            self.store
                .in_state(&self.gh, state, Some(TASK_LABEL), TICKET_LIST_FIELDS)?;
        rows.sort_by_key(|row| row.number);
        Ok(rows
            .iter()
            .map(|row| row.ticket(self.gh.repo(), Some(state)))
            .collect())
    }

    pub(super) fn issue(&self, number: TicketId) -> Result<IssueRow, PortError> {
        let number = number.get().to_string();
        self.gh
            .json(&["issue", "view", &number, "--json", ISSUE_FIELDS])
    }

    /// Every issue labelled `label` in `states`, each with the `fields` named, asked a hundred
    /// at a time until a page comes back empty. `gh issue list` takes a total and no page, so
    /// the pages are `gh api graphql`'s, each after the cursor the last one ended at. A pull
    /// request is no issue there, so none is listed.
    fn labelled(
        &self,
        label: &str,
        states: &str,
        fields: &str,
    ) -> Result<Vec<BatchIssue>, PortError> {
        let (owner, name) = self.owner_name()?;
        let query = format!(
            "query($owner: String!, $name: String!, $label: String!, $after: String) {{ \
             repository(owner: $owner, name: $name) {{ \
             issues(first: 100, after: $after, labels: [$label], states: [{states}]) {{ \
             pageInfo {{ endCursor }} nodes {{ {fields} }} }} }} }}"
        );
        let variables = [
            ("owner", GraphqlValue::Text(owner.to_owned())),
            ("name", GraphqlValue::Text(name.to_owned())),
            ("label", GraphqlValue::Text(label.to_owned())),
        ];
        let mut listed = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let mut asked = variables.to_vec();
            if let Some(cursor) = &after {
                asked.push(("after", GraphqlValue::Text(cursor.clone())));
            }
            let data: PageData = self.gh.graphql(&query, &asked)?;
            let page = data
                .repository
                .ok_or_else(|| PortError::NotFound(format!("no repository {owner}/{name}")))?
                .issues;
            if page.nodes.is_empty() {
                return Ok(listed);
            }
            listed.extend(page.nodes);
            // A page that holds issues and no new cursor would be asked for ever.
            let next = page.page_info.end_cursor;
            if next.is_none() || next == after {
                return Err(PortError::Backend(format!(
                    "the list of `{label}` issues gave no next page"
                )));
            }
            after = next;
        }
    }

    /// The paged issues labelled `label` with their comments, in number order. One whose
    /// comments its page did not carry whole is read with `gh issue view`.
    fn labelled_with_comments(
        &self,
        label: &str,
        states: &str,
    ) -> Result<Vec<IssueRow>, PortError> {
        let mut rows = self
            .labelled(label, states, PAGED_COMMENTED)?
            .into_iter()
            .map(|issue| {
                let number = TicketId::from(issue.number);
                issue.into_row().map_or_else(|| self.issue(number), Ok)
            })
            .collect::<Result<Vec<_>, _>>()?;
        rows.sort_by_key(|row| row.number);
        Ok(rows)
    }

    /// The owner and the name of the repository, as GraphQL takes them.
    fn owner_name(&self) -> Result<(&str, &str), PortError> {
        let repo = self.gh.repo().as_ref();
        repo.split_once('/')
            .ok_or_else(|| PortError::Backend(format!("`{repo}` is not owner/name")))
    }

    /// The issues `numbers`, in that order, each as `issue` reads it, from one GraphQL call. An
    /// issue the answer lacks is [`PortError::NotFound`] naming its number. One whose comments or
    /// labels the call did not carry whole is read with `gh issue view`, so a row never differs
    /// from the one `issue` returns. A single number is read as `issue` does.
    fn issues(&self, numbers: &[u64]) -> Result<Vec<IssueRow>, PortError> {
        match numbers {
            [] => return Ok(Vec::new()),
            [only] => return self.issue(TicketId::from(*only)).map(|row| vec![row]),
            _ => {}
        }
        let repo = self.gh.repo().as_ref();
        let (owner, name) = self.owner_name()?;
        let aliases: String = numbers
            .iter()
            .map(|number| format!("i{number}: issue(number: {number}) {{ {BATCH_ISSUE} }} "))
            .collect();
        let query = format!(
            "query($owner: String!, $name: String!) {{ \
             repository(owner: $owner, name: $name) {{ {aliases}}} }}"
        );
        let data: BatchData = match self.gh.graphql(
            &query,
            &[
                ("owner", GraphqlValue::Text(owner.to_owned())),
                ("name", GraphqlValue::Text(name.to_owned())),
            ],
        ) {
            Ok(data) => data,
            // GitHub's error does not name the number; reading each finds the one that is missing.
            Err(PortError::NotFound(_)) => {
                return numbers
                    .iter()
                    .map(|number| self.issue(TicketId::from(*number)))
                    .collect();
            }
            Err(error) => return Err(error),
        };
        let mut found = data.repository.unwrap_or_default();
        numbers
            .iter()
            .map(|number| {
                let issue = found
                    .remove(&format!("i{number}"))
                    .flatten()
                    .ok_or_else(|| PortError::NotFound(format!("no issue #{number} in {repo}")))?;
                match issue.into_row() {
                    Some(row) => Ok(row),
                    None => self.issue(TicketId::from(*number)),
                }
            })
            .collect()
    }

    fn post_comment(&self, number: TicketId, body: &str) -> Result<(), PortError> {
        let number = number.get().to_string();
        self.gh
            .text(&["issue", "comment", &number, "--body", body])
            .map(drop)
    }

    /// Returns the task a ruled question was raised on to `ready`, when it still waits:
    /// carries `question` and is not `done`. Returns the task it changed.
    fn return_waiting_task(&self, question: &IssueRow) -> Result<Option<TicketId>, PortError> {
        let Some(task) = NewQuestion::raised_on(&question.body) else {
            return Ok(None);
        };
        let row = self.issue(task)?;
        let states = self.states(&row)?;
        if !waits_on_ruling(row.has_label(EPIC_LABEL), row.state == OPEN, &states) {
            return Ok(None);
        }
        self.change(&row, Some(TicketState::Ready), &[TicketState::Question])?;
        Ok(Some(task))
    }

    /// Creates the label when the repository has none by that name; one already there is
    /// left as it is.
    fn ensure_label(&self, name: &str) -> Result<(), PortError> {
        match self
            .gh
            .text(&["label", "create", name, "--color", GROUP_COLOR])
        {
            Ok(_) => Ok(()),
            Err(PortError::Backend(message)) if message.contains("already exists") => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn edit_comment(&self, url: &str, body: &str) -> Result<(), PortError> {
        let id = url
            .rsplit_once("#issuecomment-")
            .map(|(_, id)| id)
            .ok_or_else(|| PortError::Backend(format!("no comment id in `{url}`")))?;
        let endpoint = format!("issues/comments/{id}");
        let field = format!("body={body}");
        self.gh
            .api_text(&endpoint, &["--method", "PATCH", "-f", &field])
            .map(drop)
    }
}

/// Where an issue stands from its state, close reason and whether it is in the `done`
/// state (see [`Standing::of_issue`]): closed as not planned or as a duplicate is dropped.
fn standing_of(state: &str, reason: Option<&str>, done: bool) -> Standing {
    let dropped = matches!(reason, Some(NOT_PLANNED | DUPLICATE));
    Standing::of_issue(state == OPEN, dropped, done)
}

impl IssueRow {
    fn has_label(&self, name: &str) -> bool {
        self.labels.iter().any(|label| label.name == name)
    }

    /// The name in the first `group:<name>` label.
    fn group(&self) -> Option<String> {
        group(self.labels.iter().map(|label| label.name.as_str()))
    }

    /// The ticket in `state`, its link the issue's page on `repo`.
    fn ticket(&self, repo: &RepoName, state: Option<TicketState>) -> Ticket {
        Ticket {
            id: TicketId::from(self.number),
            epic: self.parent.map(|parent| TicketId::from(parent.number)),
            title: self.title.clone().into(),
            body: self.body.clone().into(),
            state,
            url: format!("https://github.com/{repo}/issues/{}", self.number).into(),
            kind: self.kind(),
        }
    }

    /// The name of the issue's type; none for an issue without one.
    fn kind(&self) -> Option<TicketType> {
        self.issue_type
            .as_ref()
            .map(|issue_type| TicketType::from(issue_type.name.as_str()))
    }

    /// The live claim, while the issue is `claimed`: the latest claim comment, touched by
    /// the holder's later heartbeats.
    fn claim(&self, claimed: bool) -> Option<ClaimRecord> {
        let comments = self.comments.iter().map(|comment| comment.body.as_str());
        live_claim(TicketId::from(self.number), claimed, comments)
    }

    /// The claim, while the issue is `claimed`, which must belong to `instance`.
    fn claim_by(&self, claimed: bool, instance: &Instance) -> Result<ClaimRecord, PortError> {
        held_by(TicketId::from(self.number), self.claim(claimed), instance)
    }
}

impl<S: StateStore> Board for GithubBoard<S> {
    /// One list call of the closed epics without their comments: number, title and body only.
    fn closed_epics(&self, versions: &[ReleaseVersion]) -> Result<Vec<ClosedEpic>, PortError> {
        let mut rows: Vec<IssueRow> = self.gh.json(&[
            "issue",
            "list",
            "--label",
            EPIC_LABEL,
            "--state",
            "closed",
            "--limit",
            LIST_LIMIT,
            "--json",
            "number,title,body",
        ])?;
        rows.sort_by_key(|row| row.number);
        Ok(rows
            .iter()
            .filter_map(|row| {
                ClosedEpic::of(TicketId::from(row.number), &row.title, &row.body, versions)
            })
            .collect())
    }

    /// Two list calls: the open epics with their bodies and comments, then every task, open
    /// and closed, filed under its parent. The latest signature comment is the signature; a
    /// status report by a challenger instance means the epic was challenged.
    fn epics(&self) -> Result<Vec<Epic>, PortError> {
        let mut epics: Vec<IssueRow> = self.gh.json(&[
            "issue",
            "list",
            "--label",
            EPIC_LABEL,
            "--state",
            "open",
            "--limit",
            LIST_LIMIT,
            "--json",
            "number,title,body,labels,comments",
        ])?;
        epics.sort_by_key(|row| row.number);
        let mut tasks: Vec<IssueRow> = self.gh.json(&[
            "issue",
            "list",
            "--label",
            TASK_LABEL,
            "--state",
            "all",
            "--limit",
            LIST_LIMIT,
            "--json",
            "number,title,body,url,labels,parent,state,stateReason,issueType,closedAt",
        ])?;
        tasks.sort_by_key(|row| row.number);
        let states = self.states_of(&tasks)?;
        let epics = epics
            .iter()
            .map(|epic| {
                let notes = EpicNotes::read(
                    epic.comments.iter().map(|comment| {
                        let posted = comment
                            .created_at
                            .as_deref()
                            .and_then(|at| humantime::parse_rfc3339(at).ok());
                        (comment.body.as_str(), posted, comment.author.as_ref())
                    }),
                    || self.trusted_logins(),
                )?;
                Ok(Epic {
                    id: TicketId::from(epic.number),
                    title: epic.title.clone().into(),
                    body: epic.body.clone().into(),
                    tasks: tasks
                        .iter()
                        .filter(|task| {
                            task.parent
                                .is_some_and(|parent| parent.number == epic.number)
                        })
                        .map(|task| {
                            let state = states.get(&task.number).copied();
                            EpicTask {
                                number: TicketId::from(task.number),
                                title: task.title.clone().into(),
                                body: task.body.clone().into(),
                                url: task.url.clone().into(),
                                state,
                                standing: standing_of(
                                    &task.state,
                                    task.state_reason.as_deref(),
                                    state == Some(TicketState::Done),
                                ),
                                group: task.group().map(Into::into),
                                kind: task.kind(),
                                closed_at: (task.state != OPEN)
                                    .then_some(task.closed_at.as_deref())
                                    .flatten()
                                    .and_then(|at| humantime::parse_rfc3339(at).ok()),
                            }
                        })
                        .collect(),
                    signature: notes.signature,
                    planned_at: notes.planned_at,
                    challengers: notes.challengers,
                    records: notes.records,
                    plan_again: notes.plan_again,
                })
            })
            .collect::<Result<Vec<Epic>, PortError>>()?;
        Ok(epics)
    }

    /// The issue types the repository defines, one GraphQL read.
    fn issue_types(&self) -> Result<IssueTypes, PortError> {
        let repo = self.gh.repo().as_ref();
        let (owner, name) = repo
            .split_once('/')
            .ok_or_else(|| PortError::Backend(format!("`{repo}` is not owner/name")))?;
        let data: TypesData = self.gh.graphql(
            ISSUE_TYPES,
            &[
                ("owner", GraphqlValue::Text(owner.to_owned())),
                ("name", GraphqlValue::Text(name.to_owned())),
            ],
        )?;
        let repository = data
            .repository
            .ok_or_else(|| PortError::NotFound(format!("no repository {repo}")))?;
        Ok(IssueTypes {
            repo: repo.to_owned(),
            names: repository
                .issue_types
                .map(|types| types.nodes)
                .unwrap_or_default()
                .into_iter()
                .map(|row| TicketType::from(row.name))
                .collect(),
        })
    }

    /// Opens the issue with the task's type and the label `task` (and `group:<name>`, created
    /// when the repository lacks it), files it as a sub-issue of its epic, then gives it its
    /// state where the board keeps states.
    fn file_task(&self, task: &NewTask) -> Result<TicketId, PortError> {
        let mut labels = vec![TASK_LABEL.to_owned()];
        if let Some(group) = &task.group {
            let label = format!("{GROUP_PREFIX}{group}");
            self.ensure_label(&label)?;
            labels.push(label);
        }
        let joined = labels.join(",");
        let stdout = self.gh.text(&[
            "issue",
            "create",
            "--title",
            task.title.as_str(),
            "--body",
            task.body.as_str(),
            "--label",
            &joined,
            "--type",
            task.kind.as_str(),
        ])?;
        let number = number_from_url(&stdout)?;
        let database_id = self
            .gh
            .api_text(&format!("issues/{number}"), &["--jq", ".id"])?;
        let field = format!("sub_issue_id={}", database_id.trim());
        self.gh.api_text(
            &format!("issues/{}/sub_issues", task.epic.get()),
            &["--method", "POST", "-F", &field],
        )?;
        let rows: Vec<NameRow> = labels.into_iter().map(|name| NameRow { name }).collect();
        self.store
            .change(&self.gh, number, &rows, Some(task.state), &[])?;
        Ok(TicketId::from(number))
    }

    /// Opens an issue labelled `epic` with the title and the body, so `epics()` lists it. An
    /// epic carries no state, no type and no parent.
    fn file_epic(&self, epic: &NewEpic) -> Result<TicketId, PortError> {
        let stdout = self.gh.text(&[
            "issue",
            "create",
            "--title",
            epic.title.as_str(),
            "--body",
            epic.body.as_str(),
            "--label",
            EPIC_LABEL,
        ])?;
        Ok(TicketId::from(number_from_url(&stdout)?))
    }

    /// One `gh issue edit` with the new title and body.
    fn replace_epic(&self, epic: TicketId, new: &NewEpic) -> Result<(), PortError> {
        let number = epic.get().to_string();
        self.gh.text(&[
            "issue",
            "edit",
            &number,
            "--title",
            new.title.as_str(),
            "--body",
            new.body.as_str(),
        ])?;
        Ok(())
    }

    /// One comment on the epic: the signature's marker over a line a person reads.
    fn sign(&self, epic: TicketId, signature: &Signature) -> Result<(), PortError> {
        let body = marked(&signature_marker(signature), SIGNATURE_TEXT);
        self.comment(epic, &body)
    }

    /// One `gh issue view`: an issue that is not there, or is a pull request, is missing;
    /// else `done` by its label, closed without it, or open.
    fn standing(&self, number: TicketId) -> Result<Standing, PortError> {
        self.standing_at(number).map(|at| at.standing)
    }

    /// The same `gh issue view`, its `closedAt` read too once the issue is closed.
    fn standing_at(&self, number: TicketId) -> Result<StandingAt, PortError> {
        let missing = StandingAt {
            standing: Standing::Missing,
            closed_at: None,
        };
        let number = number.get().to_string();
        let viewed: Result<StandingRow, PortError> =
            self.gh
                .json(&["issue", "view", &number, "--json", STANDING_FIELDS]);
        let row = match viewed {
            Ok(row) => row,
            Err(PortError::NotFound(_)) => return Ok(missing),
            Err(error) => return Err(error),
        };
        if row.url.contains(PULL_PATH) {
            return Ok(missing);
        }
        let states = self.store.states(&self.gh, row.number, &row.labels)?;
        let closed_at = (row.state != OPEN)
            .then_some(row.closed_at.as_deref())
            .flatten()
            .and_then(|at| humantime::parse_rfc3339(at).ok());
        Ok(StandingAt {
            standing: standing_of(
                &row.state,
                row.state_reason.as_deref(),
                states.contains(&TicketState::Done),
            ),
            closed_at,
        })
    }

    /// One `gh issue view` for `createdAt`, open or closed; none for an issue that is not there,
    /// a pull request, or a row with no readable time.
    fn opened_at(&self, number: TicketId) -> Result<Option<SystemTime>, PortError> {
        let number = number.get().to_string();
        let viewed: Result<OpenedRow, PortError> =
            self.gh
                .json(&["issue", "view", &number, "--json", OPENED_FIELDS]);
        match viewed {
            Ok(row) if row.url.contains(PULL_PATH) => Ok(None),
            Ok(row) => Ok(row
                .created_at
                .as_deref()
                .and_then(|at| humantime::parse_rfc3339(at).ok())),
            Err(PortError::NotFound(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// One `gh issue view` for `author`; none for an issue that is not there or whose account was
    /// deleted.
    fn opened_by(&self, number: TicketId) -> Result<Option<Login>, PortError> {
        let number = number.get().to_string();
        let viewed: Result<AuthorRow, PortError> =
            self.gh
                .json(&["issue", "view", &number, "--json", AUTHOR_FIELDS]);
        match viewed {
            Ok(row) => Ok(row.author),
            Err(PortError::NotFound(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn ready(&self) -> Result<Vec<Ticket>, PortError> {
        self.open_tasks_in(TicketState::Ready)
    }

    /// One list, as `ready` reads it: the open tasks in `blocked`, with their bodies.
    fn blocked(&self) -> Result<Vec<Ticket>, PortError> {
        self.open_tasks_in(TicketState::Blocked)
    }

    /// One list of the open issues labelled `task`, with their bodies, parents and the time each
    /// opened, then their states at once, as `questions` reads them: no more call with labels, one
    /// on a Project. A task in `done` is not listed. Each carries its `priority/<n>` label, a label
    /// on the issue whichever board keeps the states.
    fn open_tickets(&self) -> Result<Vec<OpenTicket>, PortError> {
        let mut rows: Vec<IssueRow> = self.gh.json(&[
            "issue",
            "list",
            "--label",
            TASK_LABEL,
            "--state",
            "open",
            "--limit",
            LIST_LIMIT,
            "--json",
            OPEN_TICKET_FIELDS,
        ])?;
        rows.sort_by_key(|row| row.number);
        let tickets = self.tickets(&rows)?;
        Ok(rows
            .iter()
            .zip(tickets)
            .filter(|(_, ticket)| ticket.state != Some(TicketState::Done))
            .map(|(row, ticket)| OpenTicket {
                ticket,
                priority: Priority::from_labels(row.labels.iter().map(|label| label.name.as_str())),
                opened_at: row
                    .created_at
                    .as_deref()
                    .and_then(|at| humantime::parse_rfc3339(at).ok()),
            })
            .collect())
    }

    fn task(&self, number: TicketId) -> Result<Ticket, PortError> {
        let row = self.issue(number)?;
        let state = self.states(&row)?.first().copied();
        Ok(row.ticket(self.gh.repo(), state))
    }

    fn claim(&self, task: TicketId, instance: &Instance) -> Result<ClaimOutcome, PortError> {
        let row = self.issue(task)?;
        let states = self.states(&row)?;
        if states.contains(&TicketState::Claimed) {
            return row
                .claim_by(true, instance)
                .map(|_| ClaimOutcome::AlreadyHeld);
        }
        if !states.contains(&TicketState::Ready) {
            return Err(PortError::Rejected(format!("{task} is not ready")));
        }
        let note = LeaseNote::Claim {
            instance: instance.clone(),
            at: SystemTime::now(),
        };
        self.post_comment(task, &note.to_string())?;
        self.change(&row, Some(TicketState::Claimed), &[TicketState::Ready])?;
        Ok(ClaimOutcome::Claimed)
    }

    fn heartbeat(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        let row = self.issue(task)?;
        let claimed = self.states(&row)?.contains(&TicketState::Claimed);
        row.claim_by(claimed, instance)?;
        let note = LeaseNote::Heartbeat {
            instance: instance.clone(),
            at: SystemTime::now(),
        };
        self.post_comment(task, &note.to_string())
    }

    fn claims(&self) -> Result<Vec<ClaimRecord>, PortError> {
        let mut numbers: Vec<u64> = self
            .store
            .in_state(&self.gh, TicketState::Claimed, None, "number")?
            .iter()
            .map(|row| row.number)
            .collect();
        numbers.sort_unstable();
        let mut claims = Vec::new();
        for row in self.issues(&numbers)? {
            let claimed = self.states(&row)?.contains(&TicketState::Claimed);
            claims.extend(row.claim(claimed));
        }
        Ok(claims)
    }

    fn release(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        let row = self.issue(task)?;
        let states = self.states(&row)?;
        let holder = row
            .claim(states.contains(&TicketState::Claimed))
            .map(|claim| claim.instance);
        if holder.as_ref() != Some(instance) {
            return Ok(());
        }
        let add = (!keeps_state_on_release(&states)).then_some(TicketState::Ready);
        self.change(&row, add, &[TicketState::Claimed])?;
        self.post_comment(task, &release_line(instance, SystemTime::now()))
    }

    fn set_state(&self, task: TicketId, label: TicketState) -> Result<(), PortError> {
        let row = self.issue(task)?;
        let states = self.states(&row)?;
        if label == TicketState::Question && !can_wait(row.has_label(EPIC_LABEL), &states) {
            return Ok(());
        }
        let others: Vec<TicketState> = states
            .into_iter()
            .filter(|present| *present != label)
            .collect();
        self.change(&row, Some(label), &others)?;
        // Done closes the issue too, as completed: its standing then says done on every read.
        if label == TicketState::Done && row.state == OPEN {
            let number = task.get().to_string();
            self.gh
                .text(&["issue", "close", &number, "--reason", "completed"])
                .map(drop)?;
        }
        Ok(())
    }

    /// Closes the open issue as not planned; a closed one is left as it is.
    fn drop_task(&self, task: TicketId) -> Result<(), PortError> {
        let row = self.issue(task)?;
        if row.state != OPEN {
            return Ok(());
        }
        let number = task.get().to_string();
        self.gh
            .text(&["issue", "close", &number, "--reason", "not planned"])
            .map(drop)
    }

    /// Closes the open epic as completed; a closed one is left as it is.
    fn close_epic(&self, epic: TicketId) -> Result<(), PortError> {
        let row = self.issue(epic)?;
        if !row.has_label(EPIC_LABEL) {
            return Err(PortError::Rejected(format!("{epic} is not an epic")));
        }
        if row.state != OPEN {
            return Ok(());
        }
        let number = epic.get().to_string();
        self.gh
            .text(&["issue", "close", &number, "--reason", "completed"])
            .map(drop)
    }

    fn trusted_logins(&self) -> Result<Vec<Login>, PortError> {
        self.trusted.get(|| self.gh.own_login().map(Login::from))
    }

    fn comment(&self, issue: TicketId, body: &str) -> Result<(), PortError> {
        self.post_comment(issue, body)
    }

    fn report(&self, task: TicketId, instance: &Instance, body: &str) -> Result<(), PortError> {
        let marker = report_marker(instance);
        let report = marked(&marker, body);
        let row = self.issue(task)?;
        let existing = existing_report(
            &marker,
            row.comments
                .iter()
                .map(|comment| (comment, comment.body.as_str(), comment.author.as_ref())),
            || self.trusted_logins(),
        )?;
        match existing {
            Some(comment) if comment.body == report => Ok(()),
            Some(comment) => self.edit_comment(&comment.url, &report),
            None => self.post_comment(task, &report),
        }
    }

    fn questions(&self) -> Result<Vec<Ticket>, PortError> {
        let mut rows: Vec<IssueRow> = self.gh.json(&[
            "issue",
            "list",
            "--label",
            QUESTION_LABEL,
            "--state",
            "open",
            "--limit",
            LIST_LIMIT,
            "--json",
            TICKET_LIST_FIELDS,
        ])?;
        rows.retain(|row| !row.has_label(TASK_LABEL));
        rows.sort_by_key(|row| row.number);
        self.tickets(&rows)
    }

    fn open_doors(&self) -> Result<Vec<TicketId>, PortError> {
        let mut rows: Vec<IssueRow> = self.gh.json(&[
            "issue",
            "list",
            "--label",
            QUESTION_LABEL,
            "--label",
            DOOR_LABEL,
            "--state",
            "open",
            "--limit",
            LIST_LIMIT,
            "--json",
            TICKET_LIST_FIELDS,
        ])?;
        rows.retain(|row| !row.has_label(TASK_LABEL));
        rows.sort_by_key(|row| row.number);
        Ok(rows.iter().map(|row| TicketId::from(row.number)).collect())
    }

    /// One read of the issue: a question, no task, labelled `door`.
    fn is_door(&self, question: TicketId) -> Result<bool, PortError> {
        let row = self.issue(question)?;
        Ok(
            row.has_label(QUESTION_LABEL)
                && row.has_label(DOOR_LABEL)
                && !row.has_label(TASK_LABEL),
        )
    }

    /// Lists the `question` issues, open and closed, whose body says `Raised on #<task>`,
    /// oldest first, each with the text of its trusted ruling comment when it has one.
    fn questions_on(&self, task: TicketId) -> Result<Vec<(Ticket, Option<String>)>, PortError> {
        let mut rows: Vec<IssueRow> = self.gh.json(&[
            "issue",
            "list",
            "--label",
            QUESTION_LABEL,
            "--state",
            "all",
            "--limit",
            LIST_LIMIT,
            "--json",
            "number,title,body,labels,parent,state,comments,issueType",
        ])?;
        rows.retain(|row| {
            !row.has_label(TASK_LABEL) && NewQuestion::raised_on(&row.body) == Some(task)
        });
        rows.sort_by_key(|row| row.number);
        let tickets = self.tickets(&rows)?;
        rows.iter()
            .zip(tickets)
            .map(|(row, ticket)| {
                let comments = row
                    .comments
                    .iter()
                    .map(|comment| (comment.body.as_str(), comment.author.as_ref()));
                let ruling = recorded_ruling(comments, || self.trusted_logins())?;
                Ok((ticket, ruling))
            })
            .collect()
    }

    fn open_question(&self, question: &NewQuestion) -> Result<TicketId, PortError> {
        let title = question.title();
        let body = question.body();
        let mut args = vec![
            "issue",
            "create",
            "--title",
            title.as_str(),
            "--body",
            body.as_str(),
            "--label",
            QUESTION_LABEL,
        ];
        if question.door {
            args.extend(["--label", DOOR_LABEL]);
        }
        let stdout = self.gh.text(&args)?;
        let number = number_from_url(&stdout)?;
        // The question label holds the state on the issues board; a Project holds it apart.
        let labels = [NameRow {
            name: QUESTION_LABEL.to_owned(),
        }];
        self.store
            .change(&self.gh, number, &labels, Some(TicketState::Question), &[])?;
        Ok(TicketId::from(number))
    }

    fn record_ruling(
        &self,
        question: TicketId,
        record: &RulingRecord,
    ) -> Result<Option<TicketId>, PortError> {
        let ruling = record.text.as_str();
        let row = self.issue(question)?;
        let comments = row
            .comments
            .iter()
            .map(|comment| (comment.body.as_str(), comment.author.as_ref()));
        let recorded = recorded_ruling(comments, || self.trusted_logins())?;
        match recorded {
            Some(existing) if existing.trim() != ruling.trim() => {
                let different_ruling_error =
                    PortError::Conflict(format!("{question} already has a different ruling"));
                return Err(different_ruling_error);
            }
            Some(_) => {}
            None => self.post_comment(question, &ruling_comment(record))?,
        }
        if row.state == OPEN {
            let number = question.get().to_string();
            self.gh.text(&["issue", "close", &number]).map(drop)?;
        }
        self.return_waiting_task(&row)
    }

    /// The paged list of the `question` issues, open and closed; then each one's comments, read
    /// in turn (design 0.6.2, D14). The first ruling comment of an issue by a trusted login is
    /// its ruling, as [`Board::record_ruling`] reads it, and its time is that comment's
    /// `updated_at`. Any other login's marked comment is a plain comment. Only those changed after `since` are listed. In question order.
    fn rulings(&self, since: Option<SystemTime>) -> Result<Vec<RuledQuestion>, PortError> {
        // No comments are asked for, so no row is cut short.
        let mut rows: Vec<IssueRow> = self
            .labelled(QUESTION_LABEL, ALL_ISSUES, PAGED_QUESTION)?
            .into_iter()
            .filter_map(BatchIssue::into_row)
            .collect();
        rows.retain(|row| !row.has_label(TASK_LABEL));
        rows.sort_by_key(|row| row.number);
        let mut ruled = Vec::new();
        for row in &rows {
            let comments: Vec<TimedCommentRow> = self
                .gh
                .api_list(&format!("issues/{}/comments", row.number))?;
            let authored = comments
                .iter()
                .map(|comment| (comment, comment.text(), comment.author.as_ref()));
            let Some(comment) = trusted_ruling(authored, || self.trusted_logins())? else {
                continue;
            };
            let at = comment.changed();
            if let (Some(since), Some(at)) = (since, at)
                && at <= since
            {
                continue;
            }
            let Some(ruling) =
                recorded_ruling_record([(comment.text(), comment.author.as_ref())], || {
                    self.trusted_logins()
                })?
            else {
                continue;
            };
            let ticket = row.ticket(self.gh.repo(), None);
            ruled.push(RuledQuestion {
                question: ticket.id,
                raised_on: NewQuestion::raised_on(&row.body),
                asked: NewQuestion::text_of(&ticket).into(),
                ruling,
                at,
            });
        }
        Ok(ruled)
    }

    /// Posts the escalation's comment, unless a trusted login already posted the same one, then
    /// puts on the label `escalated` (created when the repository lacks it), unless it is on.
    /// The comment goes first: a call that dies between the two leaves a comment the next one
    /// labels.
    fn escalate(&self, question: TicketId, escalation: &Escalation) -> Result<(), PortError> {
        let row = self.issue(question)?;
        let recorded = recorded_escalation(
            row.comments
                .iter()
                .map(|comment| (comment.body.as_str(), comment.author.as_ref())),
            || self.trusted_logins(),
        )?;
        if let Some(comment) = escalation_to_write(question, escalation, recorded)? {
            self.post_comment(question, &comment)?;
        }
        if row.has_label(ESCALATED_LABEL) {
            return Ok(());
        }
        self.ensure_label(ESCALATED_LABEL)?;
        let number = question.get().to_string();
        self.gh
            .text(&["issue", "edit", &number, "--add-label", ESCALATED_LABEL])
            .map(drop)
    }

    /// The paged list of the issues labelled `escalated`, open and closed, with their comments;
    /// each escalation read from a trusted login alone.
    fn escalations(&self) -> Result<Vec<Escalated>, PortError> {
        let mut rows = self.labelled_with_comments(ESCALATED_LABEL, ALL_ISSUES)?;
        rows.retain(|row| row.has_label(ESCALATED_LABEL));
        rows.iter()
            .map(|row| {
                let escalation = escalation_of(
                    row.comments
                        .iter()
                        .map(|comment| (comment.body.as_str(), comment.author.as_ref())),
                    || self.trusted_logins(),
                )?;
                Ok(Escalated {
                    question: TicketId::from(row.number),
                    escalation,
                    open: row.state == OPEN,
                })
            })
            .collect()
    }

    /// The paged list of the open `question` issues with their comments; those without the label
    /// `escalated` whose comments hold an escalation from a trusted login.
    fn unlabelled_escalations(&self) -> Result<Vec<(TicketId, Escalation)>, PortError> {
        let mut rows = self.labelled_with_comments(QUESTION_LABEL, OPEN_ISSUES)?;
        rows.retain(|row| !row.has_label(TASK_LABEL) && !row.has_label(ESCALATED_LABEL));
        let mut found = Vec::new();
        for row in &rows {
            let recorded = recorded_escalation(
                row.comments
                    .iter()
                    .map(|comment| (comment.body.as_str(), comment.author.as_ref())),
                || self.trusted_logins(),
            )?;
            if let Some(escalation) = recorded {
                found.push((TicketId::from(row.number), escalation));
            }
        }
        Ok(found)
    }
}
