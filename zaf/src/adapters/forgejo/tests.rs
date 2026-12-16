use std::cell::Cell;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::rows::parse_time;
use super::*;
use crate::adapters::notes::{LeaseNote, marked, report_marker, signature_marker};
use crate::domain::{
    BodyHash, Instance, InstanceNumber, NewEpic, NewTask, ReleaseVersion, RoleName, RulingRecord,
    Signature, Standing, TicketId, TicketState, TicketType,
};
use crate::manifest::{EnvVarName, ForgeUrl, RepoName};
use crate::ports::{Board, ClaimOutcome, NewQuestion, PortError};

const URL: &str = "http://forgejo.test";
const REPO: &str = "example/tracker";
const TOKEN: &str = "secret-token-0123";
const API: &str = "http://forgejo.test/api/v1/repos/example/tracker";

/// The id each label the tests use has in the fake repository.
const LABEL_IDS: &[(&str, u64)] = &[
    ("task", 1),
    ("epic", 2),
    ("question", 3),
    ("door", 4),
    ("state/ready", 11),
    ("state/claimed", 12),
    ("state/blocked", 13),
    ("state/question", 14),
    ("state/done", 15),
    ("type/Task", 21),
    ("type/Bug", 22),
    ("not planned", 31),
    ("group:core", 41),
    ("priority/1", 51),
    ("priority/2", 52),
    ("priority/high", 59),
];

fn label_id(name: &str) -> u64 {
    LABEL_IDS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, id)| *id)
        .unwrap_or_else(|| panic!("no test id for label `{name}`"))
}

fn label(name: &str) -> Value {
    json!({ "id": label_id(name), "name": name, "exclusive": name.contains('/') })
}

fn labels(names: &[&str]) -> Value {
    Value::Array(names.iter().map(|name| label(name)).collect())
}

/// A scene for the fake `curl` in `tests/fixtures/forgejo/`: its rules, responses and calls.
struct FakeCurl {
    scene: tempfile::TempDir,
    responses: Cell<usize>,
}

/// One recorded call: its argv and what curl read on stdin.
struct Call {
    argv: Vec<String>,
    config: String,
}

impl Call {
    /// `METHOD URL`, as the rules match it.
    fn asked(&self) -> String {
        let method = self
            .argv
            .iter()
            .position(|arg| arg == "--request")
            .map_or("GET", |at| self.argv[at + 1].as_str());
        format!("{method} {}", self.argv.last().expect("a URL"))
    }
}

impl FakeCurl {
    /// A scene whose instance pages 50 items at a time.
    fn new() -> Self {
        let scene = tempfile::tempdir().expect("scene directory");
        fs::write(scene.path().join("rules"), "").expect("rules file");
        let fake = Self {
            scene,
            responses: Cell::new(0),
        };
        fake.on(
            "GET */api/v1/settings/api",
            200,
            &json!({ "max_response_items": 50 }),
        );
        fake
    }

    /// Answers calls whose `METHOD URL` matches the glob `pattern` with `status` and `body`.
    fn on(&self, pattern: &str, status: u16, body: &Value) -> &Self {
        let text = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        self.rule(pattern, &status.to_string(), &text)
    }

    /// Answers the first call matching `pattern` with `status` and `body`; later ones fall to
    /// the rules after it.
    fn once(&self, pattern: &str, status: u16, body: &Value) -> &Self {
        self.rule(pattern, &format!("{status}!"), &body.to_string())
    }

    /// Fails calls matching `pattern` the way curl fails when the instance does not answer.
    fn unreachable(&self, pattern: &str) -> &Self {
        self.rule(
            pattern,
            "curl:7",
            "curl: (7) Failed to connect to forgejo.test port 80: Connection refused",
        )
    }

    fn rule(&self, pattern: &str, answer: &str, text: &str) -> &Self {
        let index = self.responses.get();
        self.responses.set(index + 1);
        let response = format!("response-{index}");
        fs::write(self.scene.path().join(&response), text).expect("response file");
        let mut rules = OpenOptions::new()
            .append(true)
            .open(self.scene.path().join("rules"))
            .expect("rules file");
        writeln!(rules, "{pattern}\t{answer}\t{response}").expect("rule");
        self
    }

    fn api_with(&self, token: Option<&str>) -> ForgejoApi {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/forgejo");
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let search_path = std::env::join_paths(
            std::iter::once(fixtures).chain(std::env::split_paths(&inherited)),
        )
        .expect("search path");
        ForgejoApi::new(
            ForgeUrl::from(URL),
            RepoName::from(REPO),
            EnvVarName::from("FORGEJO_TOKEN"),
            token.map(ForgejoToken::from),
        )
        .env("PATH", search_path)
        .env("FAKE_CURL_DIR", self.scene.path())
    }

    fn api(&self) -> ForgejoApi {
        self.api_with(Some(TOKEN))
    }

    fn board(&self) -> ForgejoBoard {
        ForgejoBoard::from(self.api())
    }

    /// Every call, in order.
    fn calls(&self) -> Vec<Call> {
        let Ok(entries) = fs::read_dir(self.scene.path().join("calls")) else {
            return Vec::new();
        };
        let mut files: Vec<_> = entries
            .map(|entry| entry.expect("call").path())
            .filter(|path| path.extension().is_none())
            .collect();
        files.sort();
        files
            .iter()
            .map(|file| {
                let recorded = fs::read_to_string(file).expect("recorded call");
                let config = fs::read_to_string(file.with_extension("config")).unwrap_or_default();
                Call {
                    argv: recorded.split_terminator('\0').map(str::to_owned).collect(),
                    config,
                }
            })
            .collect()
    }

    /// Every call's `METHOD URL` but the page-size read, in order.
    fn asked(&self) -> Vec<String> {
        self.calls()
            .iter()
            .map(Call::asked)
            .filter(|asked| !asked.ends_with("/settings/api"))
            .collect()
    }

    /// The JSON bodies sent with `METHOD URL` calls matching `asked`, read back from curl's
    /// config the way curl reads it.
    fn bodies(&self, asked: &str) -> Vec<Value> {
        self.calls()
            .iter()
            .filter(|call| call.asked() == asked)
            .filter_map(|call| sent_body(&call.config))
            .collect()
    }
}

/// The body a curl config carries, unquoted as curl unquotes it.
fn sent_body(config: &str) -> Option<Value> {
    let line = config
        .lines()
        .find_map(|line| line.strip_prefix("data-raw = \""))?;
    let quoted = line.strip_suffix('"')?;
    let mut text = String::new();
    let mut chars = quoted.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            text.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => text.push('\n'),
            Some('r') => text.push('\r'),
            Some('t') => text.push('\t'),
            Some('v') => text.push('\u{0b}'),
            Some(other) => text.push(other),
            None => {}
        }
    }
    serde_json::from_str(&text).ok()
}

fn instance(number: u32) -> Instance {
    Instance {
        role: RoleName::from("programmer"),
        epic: TicketId::from(1),
        number: InstanceNumber::from(number),
    }
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

/// An issue as Forgejo prints it.
fn issue(number: u64, names: &[&str], state: &str) -> Value {
    issue_with_body(number, names, state, "Goal: export the list")
}

fn issue_with_body(number: u64, names: &[&str], state: &str, body: &str) -> Value {
    json!({
        "id": 1000 + number,
        "number": number,
        "title": format!("task {number}"),
        "body": body,
        "labels": labels(names),
        "state": state,
        "html_url": format!("{URL}/{REPO}/issues/{number}"),
        "pull_request": null,
    })
}

/// Comments as Forgejo prints them, with ids 100, 101, ….
fn comments(bodies: &[String]) -> Value {
    Value::Array(
        bodies
            .iter()
            .enumerate()
            .map(|(index, body)| {
                json!({
                    "id": 100 + index,
                    "body": body,
                    "created_at": "2026-11-12T03:00:00-07:00",
                })
            })
            .collect(),
    )
}

/// [`comments`], each posted by `login`.
fn comments_by(login: &str, bodies: &[String]) -> Value {
    let mut rows = comments(bodies);
    for row in rows.as_array_mut().into_iter().flatten() {
        row["user"] = json!({ "login": login });
    }
    rows
}

fn claim_line(holder: u32, seconds: u64) -> String {
    LeaseNote::Claim {
        instance: instance(holder),
        at: at(seconds),
    }
    .to_string()
}

/// Answers `issues/<number>/blocks` with `epic` as the one epic it blocks, or none.
fn blocks(fake: &FakeCurl, number: u64, epic: Option<u64>) {
    let blocked: Vec<Value> = epic
        .map(|epic| issue(epic, &["epic"], "open"))
        .into_iter()
        .collect();
    fake.on(
        &format!("GET {API}/issues/{number}/blocks?*"),
        200,
        &Value::Array(blocked),
    );
}

// The door.

#[test]
fn the_token_and_the_body_go_to_curl_on_stdin_never_on_its_command_line() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("POST {API}/issues/3/comments"),
        201,
        &json!({ "id": 9 }),
    );
    fake.board()
        .comment(TicketId::from(3), "a \"quoted\" line\\ and\nanother")
        .expect("the comment posts");
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert!(
        call.argv.iter().all(|arg| !arg.contains(TOKEN)),
        "the token is on argv: {:?}",
        call.argv
    );
    assert!(
        call.config
            .contains(&format!("header = \"Authorization: token {TOKEN}\"")),
        "{}",
        call.config
    );
    assert_eq!(
        sent_body(&call.config),
        Some(json!({ "body": "a \"quoted\" line\\ and\nanother" }))
    );
    for flag in ["--config", "--max-time", "--connect-timeout", "--globoff"] {
        assert!(call.argv.iter().any(|arg| arg == flag), "no {flag}");
    }
}

#[test]
fn curl_never_reads_the_users_curlrc() {
    let fake = FakeCurl::new();
    fake.on(&format!("GET {API}/issues/3"), 200, &issue(3, &[], "open"));
    fake.board().standing(TicketId::from(3)).expect("a read");
    let calls = fake.calls();
    assert!(!calls.is_empty());
    for call in &calls {
        // curl honours `--disable` only as its first argument.
        assert_eq!(call.argv.first().map(String::as_str), Some("--disable"));
    }
}

#[test]
fn a_404_is_not_found_and_another_refusal_a_backend_error_with_forgejos_message() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/404"),
        404,
        &json!({ "message": "The target couldn't be found.", "errors": [] }),
    );
    fake.on(
        &format!("GET {API}/issues/403"),
        403,
        &json!({ "message": "token does not have at least one of required scope(s): [read:issue]" }),
    );
    let board = fake.board();
    let missing = board.task(TicketId::from(404));
    assert!(
        matches!(&missing, Err(PortError::NotFound(message)) if message.contains("couldn't be found")),
        "got {missing:?}"
    );
    let refused = board.task(TicketId::from(403)).expect_err("refused");
    let PortError::Backend(message) = refused else {
        panic!("got {refused:?}");
    };
    assert!(message.contains("403"), "{message}");
    assert!(message.contains("required scope"), "{message}");
}

#[test]
fn an_instance_that_does_not_answer_is_unavailable() {
    let fake = FakeCurl::new();
    fake.unreachable(&format!("GET {API}/issues/3"));
    let read = fake.board().task(TicketId::from(3));
    assert!(
        matches!(&read, Err(PortError::Unavailable(message)) if message.contains("Connection refused")),
        "got {read:?}"
    );
}

#[test]
fn a_missing_curl_is_unavailable() {
    let empty = tempfile::tempdir().expect("an empty PATH");
    let api = ForgejoApi::new(
        ForgeUrl::from(URL),
        RepoName::from(REPO),
        EnvVarName::from("FORGEJO_TOKEN"),
        Some(ForgejoToken::from(TOKEN)),
    )
    .env("PATH", empty.path());
    let read = ForgejoBoard::from(api).task(TicketId::from(3));
    assert!(
        matches!(&read, Err(PortError::Unavailable(message)) if message.contains("cannot run curl")),
        "got {read:?}"
    );
}

#[test]
fn a_repository_call_without_a_token_is_unavailable_and_runs_nothing() {
    let fake = FakeCurl::new();
    let board = ForgejoBoard::from(fake.api_with(None));
    let read = board.task(TicketId::from(3));
    assert!(
        matches!(&read, Err(PortError::Unavailable(message)) if message.contains("`FORGEJO_TOKEN` is not set")),
        "got {read:?}"
    );
    assert!(fake.calls().is_empty());
}

#[test]
fn a_reply_that_is_not_the_expected_json_is_a_backend_error() {
    let fake = FakeCurl::new();
    fake.rule(
        &format!("GET {API}/issues/3"),
        "200",
        "<html>a proxy</html>",
    );
    let read = fake.board().task(TicketId::from(3));
    assert!(
        matches!(&read, Err(PortError::Backend(message)) if message.contains("unreadable JSON")),
        "got {read:?}"
    );
}

#[test]
fn a_list_reads_pages_until_one_comes_back_short() {
    let fake = FakeCurl::new();
    // Rules match in order: this page size wins over the scene's 50.
    let scene_rules = fake.scene.path().join("rules");
    fs::write(&scene_rules, "").expect("rules reset");
    fake.on(
        "GET */api/v1/settings/api",
        200,
        &json!({ "max_response_items": 2 }),
    );
    let page = |items: &[&str]| -> Value {
        Value::Array(
            items
                .iter()
                .enumerate()
                .map(|(index, name)| json!({ "id": index, "name": name }))
                .collect(),
        )
    };
    fake.on(
        &format!("GET {API}/labels?page=1&limit=2"),
        200,
        &page(&["a", "b"]),
    );
    fake.on(
        &format!("GET {API}/labels?page=2&limit=2"),
        200,
        &page(&["c"]),
    );
    let names: Vec<String> = fake
        .api()
        .list::<Value>("labels")
        .expect("the list reads")
        .iter()
        .map(|label| label["name"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(names, ["a", "b", "c"]);
    assert_eq!(fake.asked().len(), 2, "two pages, then stop");
}

#[test]
fn a_query_value_is_percent_encoded() {
    assert_eq!(query_value("state/ready"), "state%2Fready");
    assert_eq!(query_value("not planned"), "not%20planned");
    assert_eq!(query_value("group:core-1.x_~"), "group%3Acore-1.x_~");
}

#[test]
fn a_token_never_prints() {
    let token = ForgejoToken::from(TOKEN);
    assert!(!format!("{token:?}").contains(TOKEN));
}

#[test]
fn times_read_in_utc_and_with_the_instances_offset() {
    let utc = humantime::parse_rfc3339("2026-11-12T10:35:26Z").expect("a time");
    assert_eq!(parse_time("2026-11-12T10:35:26Z"), Some(utc));
    assert_eq!(parse_time("2026-11-12T03:35:26-07:00"), Some(utc));
    assert_eq!(parse_time("2026-11-12T12:35:26+02:00"), Some(utc));
    assert_eq!(parse_time("yesterday"), None);
}

#[test]
fn a_time_whose_offset_opens_with_a_wide_character_does_not_read() {
    // Six bytes of offset whose first character is two: no sign to split off.
    assert_eq!(parse_time("2026-11-12T10:35:26é7:00"), None);
    assert_eq!(parse_time("é7:00"), None);
}

// The board.

#[test]
fn ready_lists_open_ready_tasks_in_number_order_with_their_epics() {
    let fake = FakeCurl::new();
    let listed = json!([
        issue(4, &["task", "state/ready", "type/Bug"], "open"),
        issue(2, &["task", "state/ready"], "open"),
        // What Forgejo lists when a filter label is missing from the repository.
        issue(3, &["task", "state/blocked"], "open"),
    ]);
    fake.on(
        &format!("GET {API}/issues?state=open&type=issues&labels=*"),
        200,
        &listed,
    );
    blocks(&fake, 2, Some(1));
    blocks(&fake, 4, None);
    let tickets = fake.board().ready().expect("ready");
    let numbers: Vec<TicketId> = tickets.iter().map(|ticket| ticket.id).collect();
    assert_eq!(numbers, [TicketId::from(2), TicketId::from(4)]);
    assert_eq!(tickets[0].epic, Some(TicketId::from(1)));
    assert_eq!(tickets[1].epic, None);
    assert_eq!(tickets[0].state, Some(TicketState::Ready));
    assert_eq!(tickets[0].url.as_str(), format!("{URL}/{REPO}/issues/2"));
    assert_eq!(tickets[1].kind, Some(TicketType::from("Bug")));
    assert_eq!(
        fake.asked()[0],
        format!(
            "GET {API}/issues?state=open&type=issues&labels=task,state%2Fready&page=1&limit=50"
        )
    );
}

#[test]
fn blocked_lists_open_blocked_tasks_in_number_order_with_their_bodies() {
    let fake = FakeCurl::new();
    let listed = json!([
        issue_with_body(9, &["task", "state/blocked"], "open", "Blocked by: #5"),
        issue(6, &["task", "state/blocked"], "open"),
        // What Forgejo lists when a filter label is missing from the repository.
        issue(7, &["task", "state/ready"], "open"),
    ]);
    fake.on(
        &format!("GET {API}/issues?state=open&type=issues&labels=*"),
        200,
        &listed,
    );
    blocks(&fake, 6, Some(1));
    blocks(&fake, 9, Some(1));
    let tickets = fake.board().blocked().expect("blocked");
    let numbers: Vec<TicketId> = tickets.iter().map(|ticket| ticket.id).collect();
    assert_eq!(numbers, [TicketId::from(6), TicketId::from(9)]);
    assert_eq!(tickets[1].state, Some(TicketState::Blocked));
    assert_eq!(tickets[1].body.as_str(), "Blocked by: #5");
    assert_eq!(tickets[1].epic, Some(TicketId::from(1)));
    assert_eq!(
        fake.asked()[0],
        format!(
            "GET {API}/issues?state=open&type=issues&labels=task,state%2Fblocked&page=1&limit=50"
        )
    );
}

#[test]
fn open_tickets_lists_every_open_task_but_a_done_one_in_number_order_with_its_epic() {
    let fake = FakeCurl::new();
    let listed = json!([
        issue(9, &["task", "state/question"], "open"),
        issue_with_body(6, &["task", "state/blocked"], "open", "Blocked by: #5"),
        issue(4, &["task", "state/done"], "open"),
        issue(5, &["task"], "open"),
        // What Forgejo lists when the filter label is missing from the repository.
        issue(8, &["question"], "open"),
    ]);
    fake.on(
        &format!("GET {API}/issues?state=open&type=issues&labels=*"),
        200,
        &listed,
    );
    for number in [5, 6, 9] {
        blocks(&fake, number, Some(1));
    }
    let tickets =
        crate::domain::OpenTicket::tickets(fake.board().open_tickets().expect("open tickets"));
    let read: Vec<(u64, Option<TicketState>)> = tickets
        .iter()
        .map(|ticket| (ticket.id.get(), ticket.state))
        .collect();
    assert_eq!(
        read,
        [
            (5, None),
            (6, Some(TicketState::Blocked)),
            (9, Some(TicketState::Question)),
        ]
    );
    assert_eq!(tickets[1].body.as_str(), "Blocked by: #5");
    assert!(
        tickets
            .iter()
            .all(|ticket| ticket.epic == Some(TicketId::from(1)))
    );
    let asked = fake.asked();
    assert_eq!(
        asked[0],
        format!("GET {API}/issues?state=open&type=issues&labels=task&page=1&limit=50")
    );
    // The list, then each task's epic as `ready` reads it; none for the done one.
    assert_eq!(asked.len(), 4, "{asked:?}");
}

#[test]
fn open_tickets_reads_the_priority_label_and_when_each_opened() {
    let fake = FakeCurl::new();
    let mut first = issue(3, &["task", "priority/1"], "open");
    first["created_at"] = json!("2026-11-12T03:00:00-07:00");
    let listed = json!([
        first,
        issue(5, &["task", "priority/high"], "open"),
        issue(6, &["task", "priority/1", "priority/2"], "open"),
        issue(7, &["task"], "open"),
    ]);
    fake.on(
        &format!("GET {API}/issues?state=open&type=issues&labels=*"),
        200,
        &listed,
    );
    for number in [3, 5, 6, 7] {
        blocks(&fake, number, Some(1));
    }
    let open = fake.board().open_tickets().expect("open tickets");
    let read: Vec<(u64, Result<Option<u8>, String>)> = open
        .iter()
        .map(|open| {
            (
                open.ticket.id.get(),
                open.priority
                    .clone()
                    .map(|priority| priority.map(crate::domain::schedule::Priority::level))
                    .map_err(|ignored| ignored.to_string()),
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (3, Ok(Some(1))),
            (
                5,
                Err(
                    "the label `priority/high` is not priority/1, priority/2 or priority/3"
                        .to_owned()
                )
            ),
            (
                6,
                Err("it carries more than one priority label (priority/1, priority/2)".to_owned())
            ),
            (7, Ok(None)),
        ]
    );
    assert_eq!(open[0].opened_at, Some(at(1_794_477_600)));
    assert_eq!(open[1].opened_at, None);
}

#[test]
fn a_closed_issue_says_when_it_closed() {
    let fake = FakeCurl::new();
    let mut closed = issue(8, &["task", "state/done"], "closed");
    closed["closed_at"] = json!("2026-11-12T10:00:00Z");
    fake.on(&format!("GET {API}/issues/8"), 200, &closed);
    let mut open = issue(3, &["task"], "open");
    open["closed_at"] = json!("2026-11-12T10:00:00Z");
    fake.on(&format!("GET {API}/issues/3"), 200, &open);
    let board = fake.board();
    let done = board.standing_at(TicketId::from(8)).expect("reads");
    assert_eq!(done.standing, crate::domain::Standing::Done);
    assert_eq!(done.closed_at, Some(at(1_794_477_600)));
    let reopened = board.standing_at(TicketId::from(3)).expect("reads");
    assert_eq!(reopened.closed_at, None, "an open issue has no close time");
}

#[test]
fn board_opened_at_forgejo() {
    let fake = FakeCurl::new();
    let mut closed = issue(8, &["task", "state/done"], "closed");
    closed["created_at"] = json!("2026-11-12T03:00:00-07:00");
    fake.on(&format!("GET {API}/issues/8"), 200, &closed);
    fake.on(
        &format!("GET {API}/issues/3"),
        200,
        &issue(3, &["task"], "open"),
    );
    let mut pull = issue(4, &[], "open");
    pull["created_at"] = json!("2026-11-12T03:00:00-07:00");
    pull["pull_request"] = json!({ "merged": false });
    fake.on(&format!("GET {API}/issues/4"), 200, &pull);
    let board = fake.board();
    assert_eq!(
        board.opened_at(TicketId::from(8)),
        Ok(Some(at(1_794_477_600))),
        "a closed issue says when it opened"
    );
    assert_eq!(
        board.opened_at(TicketId::from(3)),
        Ok(None),
        "no created_at"
    );
    assert_eq!(
        board.opened_at(TicketId::from(4)),
        Ok(None),
        "a pull request"
    );
}

#[test]
fn a_task_reads_its_state_type_epic_and_link() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/7"),
        200,
        &issue(
            7,
            &["task", "type/Task", "state/blocked", "group:core"],
            "open",
        ),
    );
    blocks(&fake, 7, Some(5));
    let ticket = fake
        .board()
        .task(TicketId::from(7))
        .expect("the task reads");
    assert_eq!(ticket.epic, Some(TicketId::from(5)));
    assert_eq!(ticket.state, Some(TicketState::Blocked));
    assert_eq!(ticket.kind, Some(TicketType::from("Task")));
    assert_eq!(ticket.body.as_str(), "Goal: export the list");
}

#[test]
fn a_new_claim_comments_then_puts_on_the_claimed_label() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/3"),
        200,
        &issue(3, &["task", "state/ready"], "open"),
    );
    fake.on(
        &format!("POST {API}/issues/3/comments"),
        201,
        &json!({ "id": 9 }),
    );
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &labels(&["task", "state/ready", "state/claimed"]),
    );
    fake.on(
        &format!("POST {API}/issues/3/labels"),
        200,
        &labels(&["task", "state/claimed"]),
    );
    let outcome = fake.board().claim(TicketId::from(3), &instance(1));
    assert_eq!(outcome, Ok(ClaimOutcome::Claimed));
    assert_eq!(
        fake.asked(),
        [
            format!("GET {API}/issues/3"),
            format!("POST {API}/issues/3/comments"),
            format!("GET {API}/labels?page=1&limit=50"),
            format!("POST {API}/issues/3/labels"),
        ]
    );
    let comment = &fake.bodies(&format!("POST {API}/issues/3/comments"))[0];
    let line = comment["body"].as_str().expect("a body");
    assert!(
        line.starts_with("claimed by programmer instance 1 on #1 at "),
        "{line}"
    );
    assert_eq!(
        fake.bodies(&format!("POST {API}/issues/3/labels")),
        [json!({ "labels": [label_id("state/claimed")] })]
    );
}

#[test]
fn a_repeated_claim_is_quiet_for_the_holder_and_a_conflict_for_others() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/3"),
        200,
        &issue(3, &["task", "state/claimed"], "open"),
    );
    fake.on(
        &format!("GET {API}/issues/3/comments"),
        200,
        &comments(&[claim_line(1, 1_800_000_000)]),
    );
    let board = fake.board();
    assert_eq!(
        board.claim(TicketId::from(3), &instance(1)),
        Ok(ClaimOutcome::AlreadyHeld)
    );
    let other = board.claim(TicketId::from(3), &instance(2));
    assert!(
        matches!(&other, Err(PortError::Conflict(message)) if message.contains("is held by programmer instance 1")),
        "got {other:?}"
    );
    assert!(
        fake.asked().iter().all(|asked| asked.starts_with("GET")),
        "nothing written"
    );
}

#[test]
fn a_task_that_is_not_ready_is_not_claimed() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/3"),
        200,
        &issue(3, &["task", "state/blocked"], "open"),
    );
    let claimed = fake.board().claim(TicketId::from(3), &instance(1));
    assert!(
        matches!(claimed, Err(PortError::Rejected(_))),
        "got {claimed:?}"
    );
}

#[test]
fn claims_read_the_latest_claim_and_its_holders_heartbeats() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues?state=open&type=issues&labels=state%2Fclaimed*"),
        200,
        &json!([issue(3, &["task", "state/claimed"], "open")]),
    );
    let heartbeat = LeaseNote::Heartbeat {
        instance: instance(1),
        at: at(1_800_000_600),
    }
    .to_string();
    fake.on(
        &format!("GET {API}/issues/3/comments"),
        200,
        &comments(&[claim_line(1, 1_800_000_000), heartbeat]),
    );
    let claims = fake.board().claims().expect("claims read");
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].task, TicketId::from(3));
    assert_eq!(claims[0].instance, instance(1));
    assert_eq!(claims[0].heartbeat, at(1_800_000_600));
}

#[test]
fn release_returns_a_held_task_to_ready_and_comments() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/3"),
        200,
        &issue(3, &["task", "state/claimed"], "open"),
    );
    fake.on(
        &format!("GET {API}/issues/3/comments"),
        200,
        &comments(&[claim_line(1, 1_800_000_000)]),
    );
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &labels(&["task", "state/ready", "state/claimed"]),
    );
    fake.on(
        &format!("POST {API}/issues/3/labels"),
        200,
        &labels(&["task", "state/ready"]),
    );
    fake.on(
        &format!("POST {API}/issues/3/comments"),
        201,
        &json!({ "id": 9 }),
    );
    fake.board()
        .release(TicketId::from(3), &instance(1))
        .expect("the release");
    assert_eq!(
        fake.bodies(&format!("POST {API}/issues/3/labels")),
        [json!({ "labels": [label_id("state/ready")] })]
    );
    let comment = &fake.bodies(&format!("POST {API}/issues/3/comments"))[0];
    assert!(
        comment["body"]
            .as_str()
            .is_some_and(|line| line.starts_with("released from programmer instance 1 on #1 at ")),
        "{comment}"
    );
}

#[test]
fn a_release_by_a_non_holder_changes_nothing() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/3"),
        200,
        &issue(3, &["task", "state/claimed"], "open"),
    );
    fake.on(
        &format!("GET {API}/issues/3/comments"),
        200,
        &comments(&[claim_line(1, 1_800_000_000)]),
    );
    fake.board()
        .release(TicketId::from(3), &instance(2))
        .expect("quiet");
    assert!(fake.asked().iter().all(|asked| asked.starts_with("GET")));
}

#[test]
fn a_state_left_on_beside_the_new_one_is_taken_off() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/3"),
        200,
        &issue(3, &["task", "state/ready"], "open"),
    );
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &labels(&["state/ready", "state/blocked"]),
    );
    // A `state/ready` made by hand, not exclusive: Forgejo keeps it beside the new state.
    fake.on(
        &format!("POST {API}/issues/3/labels"),
        200,
        &labels(&["task", "state/ready", "state/blocked"]),
    );
    fake.on(
        &format!("DELETE {API}/issues/3/labels/*"),
        204,
        &Value::Null,
    );
    fake.board()
        .set_state(TicketId::from(3), TicketState::Blocked)
        .expect("the state is set");
    assert_eq!(
        fake.asked().last().map(String::as_str),
        Some(format!("DELETE {API}/issues/3/labels/{}", label_id("state/ready")).as_str())
    );
}

#[test]
fn forgejo_drop_task_request() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/7"),
        200,
        &issue(7, &["task", "state/ready"], "open"),
    );
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &labels(&["task", "state/ready", "not planned"]),
    );
    fake.on(
        &format!("POST {API}/issues/7/labels"),
        200,
        &labels(&["task", "state/ready", "not planned"]),
    );
    fake.on(
        &format!("PATCH {API}/issues/7"),
        201,
        &issue(7, &["task", "not planned"], "closed"),
    );
    fake.on(
        &format!("GET {API}/issues/8"),
        200,
        &issue(8, &["task", "state/done"], "closed"),
    );
    let board = fake.board();
    board.drop_task(TicketId::from(7)).expect("drop");
    assert_eq!(
        fake.bodies(&format!("POST {API}/issues/7/labels")),
        [json!({ "labels": [31] })]
    );
    assert_eq!(
        fake.bodies(&format!("PATCH {API}/issues/7")),
        [json!({ "state": "closed" })]
    );
    // A closed task is read and left as it is.
    board.drop_task(TicketId::from(8)).expect("already closed");
    assert!(fake.bodies(&format!("PATCH {API}/issues/8")).is_empty());
    assert!(
        fake.bodies(&format!("POST {API}/issues/8/labels"))
            .is_empty()
    );
}

#[test]
fn standing_reads_open_done_dropped_closed_and_missing() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/1"),
        200,
        &issue(1, &["task", "state/ready"], "open"),
    );
    fake.on(
        &format!("GET {API}/issues/2"),
        200,
        &issue(2, &["task", "state/done"], "open"),
    );
    fake.on(
        &format!("GET {API}/issues/3"),
        200,
        &issue(3, &["task", "not planned"], "closed"),
    );
    fake.on(
        &format!("GET {API}/issues/4"),
        200,
        &issue(4, &["task"], "closed"),
    );
    fake.on(
        &format!("GET {API}/issues/5"),
        404,
        &json!({ "message": "The target couldn't be found." }),
    );
    let mut pull = issue(6, &[], "open");
    pull["pull_request"] = json!({ "merged": false });
    fake.on(&format!("GET {API}/issues/6"), 200, &pull);
    let board = fake.board();
    let standing = |number: u64| board.standing(TicketId::from(number));
    assert_eq!(standing(1), Ok(Standing::Open));
    assert_eq!(standing(2), Ok(Standing::Done));
    assert_eq!(standing(3), Ok(Standing::ClosedNotPlanned));
    assert_eq!(standing(4), Ok(Standing::Done));
    assert_eq!(standing(5), Ok(Standing::Missing));
    assert_eq!(standing(6), Ok(Standing::Missing));
}

#[test]
fn a_filed_task_creates_the_labels_it_lacks_and_its_epic_depends_on_it() {
    let fake = FakeCurl::new();
    // The repository has `task` and the state; the type and the group are created.
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &labels(&["task", "state/blocked"]),
    );
    fake.on(&format!("POST {API}/labels"), 201, &label("type/Bug"));
    fake.on(&format!("POST {API}/issues"), 201, &issue(9, &[], "open"));
    fake.on(
        &format!("POST {API}/issues/5/dependencies"),
        201,
        &issue(5, &[], "open"),
    );
    let filed = fake
        .board()
        .file_task(&NewTask {
            epic: TicketId::from(5),
            title: "export".into(),
            body: "Goal: export".into(),
            state: TicketState::Blocked,
            group: Some("core".into()),
            kind: TicketType::from("Bug"),
        })
        .expect("the task is filed");
    assert_eq!(filed, TicketId::from(9));
    let created: Vec<String> = fake
        .bodies(&format!("POST {API}/labels"))
        .iter()
        .map(|body| format!("{} {}", body["name"], body["exclusive"]))
        .collect();
    assert_eq!(created, ["\"type/Bug\" true", "\"group:core\" false"]);
    let opened = &fake.bodies(&format!("POST {API}/issues"))[0];
    assert_eq!(opened["title"], "export");
    assert_eq!(opened["body"], "Goal: export");
    assert_eq!(opened["labels"][0], label_id("task"));
    assert_eq!(opened["labels"][1], label_id("state/blocked"));
    assert_eq!(
        fake.bodies(&format!("POST {API}/issues/5/dependencies")),
        [json!({ "owner": "example", "repo": "tracker", "index": 9 })]
    );
}

fn release_epic() -> NewEpic {
    NewEpic {
        title: "the release".into(),
        body: "Release: 0.6.0\n\nGoal: ship".into(),
    }
}

#[test]
fn forgejo_file_epic_posts_an_epic_labelled_issue() {
    let fake = FakeCurl::new();
    fake.on(&format!("GET {API}/labels?*"), 200, &labels(&["epic"]));
    fake.on(
        &format!("POST {API}/issues"),
        201,
        &issue(12, &["epic"], "open"),
    );
    let filed = fake
        .board()
        .file_epic(&release_epic())
        .expect("the epic is filed");
    assert_eq!(filed, TicketId::from(12));
    let posted = fake.bodies(&format!("POST {API}/issues"));
    assert_eq!(
        posted,
        [json!({
            "title": "the release",
            "body": "Release: 0.6.0\n\nGoal: ship",
            "labels": [label_id("epic")],
        })]
    );
    assert!(fake.bodies(&format!("POST {API}/labels")).is_empty());
}

#[test]
fn forgejo_filed_epic_is_listed_by_epics() {
    let fake = FakeCurl::new();
    let body = release_epic().body;
    // The repository lacks the label: it is created, then the issue opens carrying it.
    fake.once(&format!("GET {API}/labels?*"), 200, &json!([]));
    fake.on(&format!("POST {API}/labels"), 201, &label("epic"));
    fake.on(&format!("GET {API}/labels?*"), 200, &labels(&["epic"]));
    fake.on(
        &format!("POST {API}/issues"),
        201,
        &issue_with_body(12, &["epic"], "open", body.as_str()),
    );
    let board = fake.board();
    let filed = board.file_epic(&release_epic()).expect("the epic is filed");
    let created = &fake.bodies(&format!("POST {API}/labels"))[0];
    assert_eq!(created["name"], "epic");
    assert_eq!(created["exclusive"], false);

    fake.on(
        &format!("GET {API}/issues?state=open&type=issues&labels=epic*"),
        200,
        &json!([issue_with_body(12, &["epic"], "open", body.as_str())]),
    );
    fake.on(
        &format!("GET {API}/issues/12/comments"),
        200,
        &comments(&[]),
    );
    fake.on(
        &format!("GET {API}/issues/12/dependencies?*"),
        200,
        &json!([]),
    );
    let epics = board.epics().expect("epics read");
    assert_eq!(epics.len(), 1);
    assert_eq!(epics[0].id, filed);
    assert_eq!(epics[0].body, body);
    assert!(epics[0].tasks.is_empty());
}

#[test]
fn forgejo_replaces_an_epic_text() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("PATCH {API}/issues/12"),
        201,
        &issue(12, &["epic"], "open"),
    );
    let new = NewEpic {
        title: "the new release".into(),
        body: "Release: 0.6.0\n\nGoal: ship it".into(),
    };
    assert_eq!(fake.board().replace_epic(TicketId::from(12), &new), Ok(()));
    assert_eq!(
        fake.bodies(&format!("PATCH {API}/issues/12")),
        [json!({
            "title": "the new release",
            "body": "Release: 0.6.0\n\nGoal: ship it",
        })]
    );
}

#[test]
fn forgejo_file_epic_maps_a_forge_error() {
    let fake = FakeCurl::new();
    fake.on(&format!("GET {API}/labels?*"), 200, &labels(&["epic"]));
    fake.on(
        &format!("POST {API}/issues"),
        500,
        &json!({ "message": "boom" }),
    );
    let filed = fake.board().file_epic(&release_epic());
    assert!(
        matches!(&filed, Err(PortError::Backend(message)) if message.contains("boom")),
        "{filed:?}"
    );
}

fn export_task() -> NewTask {
    NewTask {
        epic: TicketId::from(5),
        title: "export".into(),
        body: "Goal: export".into(),
        state: TicketState::Ready,
        group: None,
        kind: TicketType::from("Task"),
    }
}

#[test]
fn a_task_its_epic_cannot_depend_on_is_closed_and_the_filing_fails() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &labels(&["task", "state/ready", "type/Task"]),
    );
    fake.on(&format!("POST {API}/issues"), 201, &issue(9, &[], "open"));
    fake.on(
        &format!("POST {API}/issues/5/dependencies"),
        500,
        &json!({ "message": "boom" }),
    );
    fake.on(
        &format!("PATCH {API}/issues/9"),
        201,
        &issue(9, &[], "closed"),
    );
    let filed = fake.board().file_task(&export_task());
    assert!(
        matches!(&filed, Err(PortError::Backend(message)) if message.contains("dependencies") && !message.contains("left open")),
        "{filed:?}"
    );
    assert_eq!(
        fake.bodies(&format!("PATCH {API}/issues/9")),
        [json!({ "state": "closed" })]
    );
}

#[test]
fn a_task_left_open_under_no_epic_is_named() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &labels(&["task", "state/ready", "type/Task"]),
    );
    fake.on(&format!("POST {API}/issues"), 201, &issue(9, &[], "open"));
    fake.unreachable(&format!("POST {API}/issues/5/dependencies"));
    fake.unreachable(&format!("PATCH {API}/issues/9"));
    let filed = fake.board().file_task(&export_task());
    assert!(
        matches!(&filed, Err(PortError::Backend(message)) if message.contains("#9 is left open under no epic")),
        "{filed:?}"
    );
}

#[test]
fn a_label_created_beside_an_older_one_of_its_name_is_deleted_and_the_older_used() {
    let fake = FakeCurl::new();
    // The first read lacks `state/ready`; by the read after the creation another writer's
    // older one is there too.
    fake.once(&format!("GET {API}/labels?*"), 200, &json!([]));
    fake.on(
        &format!("POST {API}/labels"),
        201,
        &json!({ "id": 77, "name": "state/ready", "exclusive": true }),
    );
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &json!([
            { "id": 11, "name": "state/ready", "exclusive": true },
            { "id": 77, "name": "state/ready", "exclusive": true },
        ]),
    );
    fake.on(&format!("DELETE {API}/labels/77"), 204, &Value::Null);
    let api = fake.api();
    let mut repo = labels::RepoLabels::read(&api).expect("labels read");
    let id = repo
        .ensure(&api, &labels::LabelSpec::state(TicketState::Ready))
        .expect("the label");
    assert_eq!(id, 11);
    assert_eq!(
        fake.asked(),
        [
            format!("GET {API}/labels?page=1&limit=50"),
            format!("POST {API}/labels"),
            format!("GET {API}/labels?page=1&limit=50"),
            format!("DELETE {API}/labels/77"),
        ]
    );
    let created = &fake.bodies(&format!("POST {API}/labels"))[0];
    assert_eq!(created["name"], "state/ready");
    assert_eq!(created["exclusive"], true);
    assert_eq!(repo.id("state/ready"), Some(11));
}

#[test]
fn issue_types_are_the_type_labels_and_task() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &labels(&["task", "type/Bug", "state/ready"]),
    );
    let types = fake.board().issue_types().expect("types read");
    assert_eq!(types.repo, REPO);
    assert_eq!(
        types.names,
        [TicketType::from("Bug"), TicketType::from("Task")]
    );
}

#[test]
fn epics_read_tasks_from_dependencies_and_their_notes_from_comments() {
    let fake = FakeCurl::new();
    let epic_body = "An epic.";
    fake.on(
        &format!("GET {API}/issues?state=open&type=issues&labels=epic*"),
        200,
        &json!([issue_with_body(1, &["epic"], "open", epic_body)]),
    );
    let signature = Signature::of(&epic_body.into(), at(1_800_000_000));
    let signed = marked(&signature_marker(&signature), "Signed.");
    let challenger: Instance = "challenger instance 3 on #1".parse().expect("an instance");
    let challenged = marked(&report_marker(&challenger), "Every task is exact.");
    let planned = "<!-- zaf:exit planning instance 2 on #1 done -->\nplanned".to_owned();
    fake.on(
        &format!("GET {API}/issues/1/comments"),
        200,
        &comments_by("zaf-bot", &[signed, planned, challenged]),
    );
    fake.on(
        "GET */api/v1/user",
        200,
        &json!({ "id": 5, "login": "zaf-bot" }),
    );
    let mut dropped = issue(4, &["task", "state/ready", "not planned"], "closed");
    dropped["title"] = json!("dropped");
    fake.on(
        &format!("GET {API}/issues/1/dependencies?*"),
        200,
        &json!([
            dropped,
            issue(
                2,
                &["task", "state/ready", "group:core", "type/Task"],
                "open"
            ),
            issue(3, &["task", "state/done"], "closed"),
            // A dependency that is not a task is not one of the epic's tasks.
            issue(8, &["epic"], "open"),
        ]),
    );
    let epics = fake.board().epics().expect("epics read");
    assert_eq!(epics.len(), 1);
    let epic = &epics[0];
    let tasks: Vec<(u64, Standing)> = epic
        .tasks
        .iter()
        .map(|task| (task.number.get(), task.standing))
        .collect();
    assert_eq!(
        tasks,
        [
            (2, Standing::Open),
            (3, Standing::Done),
            (4, Standing::ClosedNotPlanned)
        ]
    );
    assert_eq!(
        epic.tasks[0].group.as_ref().map(|g| g.as_str()),
        Some("core")
    );
    assert_eq!(epic.tasks[0].kind, Some(TicketType::from("Task")));
    assert_eq!(
        epic.signature.as_ref().map(|signature| &signature.hash),
        Some(&BodyHash::of(&epic_body.into()))
    );
    assert!(epic.signed());
    assert!(epic.challenged());
    assert_eq!(epic.planned_at, parse_time("2026-11-12T10:00:00Z"));
}

#[test]
fn open_dependencies_are_the_open_ones_task_or_not_in_number_order() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/1/dependencies?*"),
        200,
        &json!([
            issue(8, &["epic"], "open"),
            issue(3, &["task", "state/done"], "closed"),
            issue(2, &["task", "state/done"], "open"),
        ]),
    );
    let open = fake.board().open_dependencies(1.into()).expect("reads");
    assert_eq!(open, [TicketId::from(2), TicketId::from(8)]);
}

#[test]
fn a_ticket_that_is_no_open_epic_is_not_one() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/3"),
        200,
        &issue(3, &["task"], "open"),
    );
    fake.on(
        &format!("GET {API}/issues/4"),
        200,
        &issue(4, &["epic"], "closed"),
    );
    let board = fake.board();
    for number in [3, 4] {
        let read = board.epic(TicketId::from(number));
        assert!(matches!(read, Err(PortError::NotFound(_))), "got {read:?}");
    }
}

#[test]
fn a_question_opens_with_its_labels_and_state() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &labels(&["question", "door", "state/question"]),
    );
    fake.on(&format!("POST {API}/issues"), 201, &issue(12, &[], "open"));
    let asked = NewQuestion {
        on: TicketId::from(3),
        text: "Which way?".to_owned(),
        door: true,
    };
    let opened = fake
        .board()
        .open_question(&asked)
        .expect("the question opens");
    assert_eq!(opened, TicketId::from(12));
    let body = &fake.bodies(&format!("POST {API}/issues"))[0];
    assert_eq!(body["title"], "Which way?");
    assert_eq!(body["body"], "Raised on #3.\n\nWhich way?");
    assert_eq!(
        body["labels"],
        json!([
            label_id("question"),
            label_id("state/question"),
            label_id("door")
        ])
    );
}

#[test]
fn a_ruling_comments_closes_the_question_and_returns_the_waiting_task() {
    let fake = FakeCurl::new();
    let raised = NewQuestion {
        on: TicketId::from(3),
        text: String::new(),
        door: false,
    }
    .body();
    fake.on(
        &format!("GET {API}/issues/12"),
        200,
        &issue_with_body(12, &["question", "state/question"], "open", &raised),
    );
    fake.on(&format!("GET {API}/issues/12/comments"), 200, &json!([]));
    fake.on(
        &format!("POST {API}/issues/12/comments"),
        201,
        &json!({ "id": 9 }),
    );
    fake.on(
        &format!("PATCH {API}/issues/12"),
        201,
        &issue(12, &[], "closed"),
    );
    fake.on(
        &format!("GET {API}/issues/3"),
        200,
        &issue(3, &["task", "state/question"], "open"),
    );
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &labels(&["state/ready", "state/question"]),
    );
    fake.on(
        &format!("POST {API}/issues/3/labels"),
        200,
        &labels(&["task", "state/ready"]),
    );
    let returned = fake
        .board()
        .record_ruling(TicketId::from(12), &RulingRecord::engineer("this way"))
        .expect("the ruling");
    assert_eq!(returned, Some(TicketId::from(3)));
    assert_eq!(
        fake.bodies(&format!("POST {API}/issues/12/comments")),
        [json!({ "body": "<!-- zaf:ruling -->\nthis way" })]
    );
    assert_eq!(
        fake.bodies(&format!("PATCH {API}/issues/12")),
        [json!({ "state": "closed" })]
    );
}

#[test]
fn a_different_ruling_is_a_conflict() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/12"),
        200,
        &issue(12, &["question"], "closed"),
    );
    fake.on(
        &format!("GET {API}/issues/12/comments"),
        200,
        &comments_by("zaf-bot", &["<!-- zaf:ruling -->\nthis way".to_owned()]),
    );
    fake.on(
        "GET */api/v1/user",
        200,
        &json!({ "id": 5, "login": "zaf-bot" }),
    );
    let changed = fake
        .board()
        .record_ruling(TicketId::from(12), &RulingRecord::engineer("the other way"));
    assert!(
        matches!(changed, Err(PortError::Conflict(_))),
        "got {changed:?}"
    );
}

#[test]
fn a_report_posts_once_then_edits_its_own_comment() {
    let fake = FakeCurl::new();
    let marker = report_marker(&instance(1));
    fake.on(
        &format!("GET {API}/issues/3/comments"),
        200,
        &comments_by(
            "zaf-bot",
            &["a plain comment".to_owned(), format!("{marker}\nfirst")],
        ),
    );
    fake.on("GET */api/v1/user", 200, &json!({ "login": "zaf-bot" }));
    fake.on(
        &format!("PATCH {API}/issues/comments/101"),
        200,
        &json!({ "id": 101 }),
    );
    let board = fake.board();
    board
        .report(TicketId::from(3), &instance(1), "first")
        .expect("unchanged");
    assert!(fake.asked().iter().all(|asked| asked.starts_with("GET")));
    board
        .report(TicketId::from(3), &instance(1), "second")
        .expect("edited");
    assert_eq!(
        fake.bodies(&format!("PATCH {API}/issues/comments/101")),
        [json!({ "body": format!("{marker}\nsecond") })]
    );
}

#[test]
fn access_reports_the_version_and_a_token_that_reads_and_writes() {
    let fake = FakeCurl::new();
    fake.on(
        "GET http://forgejo.test/api/v1/version",
        200,
        &json!({ "version": "15.0.11+gitea-1.22.0" }),
    );
    fake.on(
        &format!("GET {API}"),
        200,
        &json!({ "permissions": { "admin": false, "push": true, "pull": true } }),
    );
    fake.on(
        &format!("POST {API}/issues"),
        422,
        &json!({ "message": "[Title]: Required" }),
    );
    let checks = fake.board().access();
    let lines: Vec<(String, bool, String)> = checks
        .into_iter()
        .map(|check| (check.what, check.ok, check.detail))
        .collect();
    assert_eq!(
        lines,
        [
            (
                "instance".to_owned(),
                true,
                "Forgejo 15.0.11+gitea-1.22.0 at http://forgejo.test".to_owned()
            ),
            (
                "token".to_owned(),
                true,
                "`FORGEJO_TOKEN` reads and writes example/tracker".to_owned()
            ),
        ]
    );
    assert_eq!(fake.bodies(&format!("POST {API}/issues")), [json!({})]);
}

#[test]
fn access_fails_a_token_whose_scope_cannot_write() {
    let fake = FakeCurl::new();
    fake.on(
        "GET http://forgejo.test/api/v1/version",
        200,
        &json!({ "version": "15.0.11" }),
    );
    fake.on(
        &format!("GET {API}"),
        200,
        &json!({ "permissions": { "push": true, "pull": true } }),
    );
    fake.on(
        &format!("POST {API}/issues"),
        403,
        &json!({ "message": "token does not have at least one of required scope(s): [write:issue]" }),
    );
    let checks = fake.board().access();
    assert!(checks[0].ok);
    assert!(!checks[1].ok);
    assert!(
        checks[1].detail.contains("cannot write"),
        "{}",
        checks[1].detail
    );
    assert!(checks[1].detail.contains("403"), "{}", checks[1].detail);
}

#[test]
fn access_fails_both_when_the_instance_does_not_answer_or_no_token_is_set() {
    let fake = FakeCurl::new();
    fake.unreachable("GET http://forgejo.test/api/v1/version");
    let checks = fake.board().access();
    assert!(!checks[0].ok && !checks[1].ok);
    assert!(
        checks[0]
            .detail
            .contains("no answer from http://forgejo.test"),
        "{}",
        checks[0].detail
    );

    let answering = FakeCurl::new();
    answering.on(
        "GET http://forgejo.test/api/v1/version",
        200,
        &json!({ "version": "15.0.11" }),
    );
    let checks = ForgejoBoard::from(answering.api_with(None)).access();
    assert!(checks[0].ok);
    assert!(!checks[1].ok);
    assert_eq!(
        checks[1].detail,
        "`FORGEJO_TOKEN` is not set: export a Forgejo access token in it, with read and write on the repository's issues and pull requests"
    );
}

/// A Forgejo scene with one open epic, #1, whose dependencies are `tasks`.
fn epic_scene(tasks: &[Value]) -> FakeCurl {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues?state=open&type=issues&labels=epic*"),
        200,
        &json!([issue_with_body(1, &["epic"], "open", "An epic.")]),
    );
    fake.on(&format!("GET {API}/issues/1/comments"), 200, &comments(&[]));
    fake.on(
        &format!("GET {API}/issues/1/dependencies?*"),
        200,
        &Value::Array(tasks.to_vec()),
    );
    fake
}

#[test]
fn forgejo_epic_task_carries_body_and_url() {
    let fake = epic_scene(&[
        issue_with_body(2, &["task", "state/ready"], "open", "Goal: the first"),
        issue_with_body(3, &["task", "state/done"], "closed", "Goal: the second"),
    ]);
    let epics = fake.board().epics().expect("epics read");
    let tasks = &epics[0].tasks;
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0].body, "Goal: the first".into());
    assert_eq!(tasks[0].url, format!("{URL}/{REPO}/issues/2").into());
    assert_eq!(tasks[1].body, "Goal: the second".into());
    assert_eq!(tasks[1].url, format!("{URL}/{REPO}/issues/3").into());
}

#[test]
fn forgejo_epic_read_calls_unchanged() {
    let fake = epic_scene(&[
        issue(2, &["task", "state/ready"], "open"),
        issue(3, &["task", "state/done"], "closed"),
    ]);
    fake.board().epics().expect("epics read");
    let asked = fake.asked();
    // The epic list first, then its comments and its dependencies, which run together and so
    // come in either order: no call for a task.
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert!(asked[0].contains("/issues?state=open&type=issues&labels=epic"));
    let mut rest: Vec<&str> = asked[1..].iter().map(String::as_str).collect();
    rest.sort_unstable();
    assert!(rest[0].contains("/issues/1/comments"), "{asked:?}");
    assert!(rest[1].contains("/issues/1/dependencies"), "{asked:?}");
}

#[test]
fn epics_reads_run_together() {
    let slow = SlowCurl::new();
    let board = ForgejoBoard::from(slow.api("epics-together.test"));
    board.epics().expect("epics read");
    assert!(slow.peak() > 1, "the reads ran one at a time");
    assert!(slow.peak() <= 8, "{} at once", slow.peak());
    assert_eq!(slow.running(), 0, "a read was left running");
}

#[test]
fn epics_result_unchanged_with_pool() {
    let slow = SlowCurl::new();
    let epics = ForgejoBoard::from(slow.api("epics-unchanged.test"))
        .epics()
        .expect("epics read");
    // The instance listed #13 first; the board's order is by number, each epic with its own task.
    let read: Vec<(u64, Vec<u64>)> = epics
        .iter()
        .map(|epic| {
            (
                epic.id.get(),
                epic.tasks.iter().map(|task| task.number.get()).collect(),
            )
        })
        .collect();
    let expected: Vec<(u64, Vec<u64>)> = (1..=13).map(|n| (n, vec![n + 100])).collect();
    assert_eq!(read, expected);
    assert_eq!(epics[2].title, "epic 3".into());
    assert_eq!(epics[2].body, "body 3".into());
    // Every epic's comments and dependencies were each read once, and nothing else.
    let calls = std::fs::read_to_string(slow.scene.path().join("peaks"))
        .expect("peaks")
        .lines()
        .count();
    // One page-size read, one epic list, 13 comment lists and 13 dependency lists.
    assert_eq!(calls, 28);
}

/// A scene for the slow fake `curl` in `tests/fixtures/forgejo-slow/`, which counts the calls in
/// flight.
struct SlowCurl {
    scene: tempfile::TempDir,
}

impl SlowCurl {
    fn new() -> Self {
        Self {
            scene: tempfile::tempdir().expect("scene directory"),
        }
    }

    /// The directory holding the script as an executable `curl`, written once for the process.
    fn bin() -> &'static Path {
        static BIN: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
        BIN.get_or_init(|| {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().expect("bin directory");
            let curl = dir.path().join("curl");
            fs::write(
                &curl,
                include_str!("../../../tests/fixtures/forgejo-slow/curl"),
            )
            .expect("script");
            fs::set_permissions(&curl, fs::Permissions::from_mode(0o755)).expect("mode");
            dir
        })
        .path()
    }

    /// A door to `host`; two doors to one host share its bound.
    fn api(&self, host: &str) -> ForgejoApi {
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let search_path = std::env::join_paths(
            std::iter::once(Self::bin().to_path_buf()).chain(std::env::split_paths(&inherited)),
        )
        .expect("search path");
        ForgejoApi::new(
            ForgeUrl::from(format!("http://{host}")),
            RepoName::from(REPO),
            EnvVarName::from("FORGEJO_TOKEN"),
            Some(ForgejoToken::from(TOKEN)),
        )
        .env("PATH", search_path)
        .env("FAKE_CURL_DIR", self.scene.path())
    }

    /// The most calls that were in flight together.
    fn peak(&self) -> usize {
        fs::read_to_string(self.scene.path().join("peaks"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.parse().ok())
            .max()
            .unwrap_or(0)
    }

    /// How many calls are in flight now.
    fn running(&self) -> usize {
        fs::read_dir(self.scene.path().join("running")).map_or(0, Iterator::count)
    }
}

fn urls(prefix: &str, count: usize) -> Vec<String> {
    (0..count)
        .map(|number| format!("{prefix}/{number}"))
        .collect()
}

#[test]
fn batch_runs_at_most_eight() {
    let slow = SlowCurl::new();
    let found: Vec<Value> = slow
        .api("batch-eight.test")
        .get_all(&urls("issues", 20))
        .expect("a batch");
    assert_eq!(found.len(), 20);
    assert!(slow.peak() <= 8, "{} at once", slow.peak());
    assert!(slow.peak() > 1, "the reads ran one at a time");
}

#[test]
fn single_reads_share_the_bound() {
    let slow = SlowCurl::new();
    let api = slow.api("single-bound.test");
    std::thread::scope(|scope| {
        let reads: Vec<_> = (0..20)
            .map(|number| {
                let api = &api;
                scope.spawn(move || api.get::<Value>(&format!("issues/{number}")))
            })
            .collect();
        for read in reads {
            read.join().expect("thread").expect("a read");
        }
    });
    assert!(slow.peak() <= 8, "{} at once", slow.peak());
    assert!(slow.peak() > 1, "the reads ran one at a time");
}

#[test]
fn batches_share_the_bound() {
    let slow = SlowCurl::new();
    let (one, other) = (slow.api("batch-share.test"), slow.api("batch-share.test"));
    std::thread::scope(|scope| {
        let first = scope.spawn(|| one.get_all::<Value, _>(&urls("issues", 20)));
        let second = scope.spawn(|| other.list_all::<Value, _>(&urls("list", 20)));
        assert_eq!(first.join().expect("thread").expect("a batch").len(), 20);
        assert_eq!(second.join().expect("thread").expect("a batch").len(), 20);
    });
    assert!(slow.peak() <= 8, "{} at once", slow.peak());
    assert!(slow.peak() > 1, "the reads ran one at a time");
}

#[test]
fn batch_keeps_order() {
    let slow = SlowCurl::new();
    let endpoints = urls("issues", 12);
    let found: Vec<Value> = slow
        .api("batch-order.test")
        .get_all(&endpoints)
        .expect("a batch");
    for (endpoint, value) in endpoints.iter().zip(&found) {
        let url = value["url"].as_str().expect("a url");
        assert!(url.ends_with(endpoint), "{url} for {endpoint}");
    }
    let lists: Vec<Vec<Value>> = slow
        .api("batch-order.test")
        .list_all(&urls("list", 12))
        .expect("a batch");
    for (number, list) in lists.iter().enumerate() {
        let url = list[0]["url"].as_str().expect("a url");
        assert!(url.contains(&format!("list/{number}?")), "{url}");
    }
}

#[test]
fn batch_returns_first_error() {
    let slow = SlowCurl::new();
    let mut endpoints = urls("issues", 20);
    endpoints[3] = "fail/3".to_owned();
    endpoints[9] = "fail/9".to_owned();
    let read = slow.api("batch-error.test").get_all::<Value, _>(&endpoints);
    match read {
        Err(PortError::Backend(message)) => {
            assert!(message.contains("fail/3"), "{message}");
            assert!(message.contains("broken"), "{message}");
        }
        other => panic!("expected the first read's error, got {other:?}"),
    }
    assert_eq!(slow.running(), 0, "a read was left running");
}

#[test]
fn batch_returns_error_when_skipped_reads_sit_below_failure() {
    // A second batch holds the host's places, so this one's threads wait at the gate and the
    // reads that start after a failure skip; some of those sit below the failed one.
    let slow = SlowCurl::new();
    let (holder, asked) = (slow.api("batch-skip.test"), slow.api("batch-skip.test"));
    let mut endpoints = urls("issues", 32);
    for endpoint in &mut endpoints[1..] {
        *endpoint = format!("fail/{endpoint}");
    }
    std::thread::scope(|scope| {
        let holding = scope.spawn(|| holder.get_all::<Value, _>(&urls("issues", 16)));
        std::thread::sleep(std::time::Duration::from_millis(50));
        let read = asked.get_all::<Value, _>(&endpoints);
        assert!(
            matches!(&read, Err(PortError::Backend(message)) if message.contains("broken")),
            "expected the read's error, got {read:?}"
        );
        holding.join().expect("thread").expect("a batch");
    });
}

#[test]
fn batch_unread_slot_without_error_is_internal_error() {
    let slots: Vec<Option<Result<u32, PortError>>> = vec![Some(Ok(1)), None, Some(Ok(3))];
    match super::api::collect_slots(slots) {
        Err(PortError::Backend(message)) => assert!(message.contains("internal"), "{message}"),
        other => panic!("expected an internal error, got {other:?}"),
    }
    // A failure after an unread slot is still the error returned.
    let slots: Vec<Option<Result<u32, PortError>>> = vec![
        Some(Ok(1)),
        None,
        Some(Err(PortError::Backend("broken".into()))),
    ];
    assert_eq!(
        super::api::collect_slots(slots),
        Err(PortError::Backend("broken".into()))
    );
    let slots: Vec<Option<Result<u32, PortError>>> = vec![Some(Ok(1)), Some(Ok(2))];
    assert_eq!(super::api::collect_slots(slots), Ok(vec![1, 2]));
}

/// The facts of `count` pull requests, each read on a thread of its own as a gather's reads are
/// when they run together, in the order of their numbers.
fn gathered(forge: &ForgejoForge, count: u64) -> Vec<crate::domain::schedule::PullFacts> {
    std::thread::scope(|scope| {
        let reads: Vec<_> = (1..=count)
            .map(|number| {
                scope.spawn(move || {
                    crate::app::schedule::gather::read_pull(
                        forge,
                        crate::ports::PrNumber::from(number),
                    )
                })
            })
            .collect();
        reads
            .into_iter()
            .map(|read| read.join().expect("thread").expect("the facts"))
            .collect()
    })
}

#[test]
fn pull_reads_run_together() {
    use crate::ports::{Forge, PrNumber};
    // One pull request's three reviews' line comments are read together.
    let slow = SlowCurl::new();
    let forge = ForgejoForge::from(slow.api("pull-one.test"));
    forge.review_comments(PrNumber::from(1)).expect("comments");
    assert!(
        slow.peak() > 1,
        "one pull request's reads ran one at a time"
    );
    assert!(slow.peak() <= 8, "{} at once", slow.peak());

    // Five pull requests' facts in one gather run together under the host's bound.
    let slow = SlowCurl::new();
    let forge = ForgejoForge::from(slow.api("pull-five.test"));
    gathered(&forge, 5);
    assert!(slow.peak() > 1, "the pull requests were read one at a time");
    assert!(slow.peak() <= 8, "{} at once", slow.peak());
    assert_eq!(slow.running(), 0, "a read was left running");
}

#[test]
fn pull_facts_unchanged_with_pool() {
    let slow = SlowCurl::new();
    let forge = ForgejoForge::from(slow.api("pull-same.test"));
    let together = gathered(&forge, 5);
    for (index, facts) in together.iter().enumerate() {
        let number = u64::try_from(index + 1).expect("a number");
        let alone =
            crate::app::schedule::gather::read_pull(&forge, crate::ports::PrNumber::from(number))
                .expect("the facts");
        assert_eq!(facts, &alone, "pull request {number}");
        assert_eq!(facts.head.as_ref().map(|head| head.as_str()), Some("abc"));
        assert_eq!(facts.changed_files.paths.len(), 1);
        assert_eq!(facts.checks.len(), 1);
        // Three reviews and a line comment on each.
        assert_eq!(facts.reviews.len(), 6);
        let posted: Vec<_> = facts
            .reviews
            .iter()
            .map(|review| review.posted_at)
            .collect();
        assert!(
            posted.windows(2).all(|pair| pair[0] <= pair[1]),
            "oldest first"
        );
    }
}

mod escalations;
mod forge;
mod logins;
mod rulings;

/// Starts the fake `curl` of `tests/fixtures/forgejo/curl` on a scene whose `calls.lock` a call that
/// died holding it left behind, takes the scene away while the call waits on that lock, and gives
/// how the call ended; a call still waiting after five seconds is killed and fails the test.
fn fake_curl_on_a_scene_that_goes(scene: &Path) -> std::process::ExitStatus {
    fs::create_dir(scene.join("calls.lock")).expect("a lock left behind");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/forgejo/curl");
    let mut waiting = std::process::Command::new(&fixture)
        .args(["--request", "GET", "http://forgejo.test/api/v1/version"])
        .env("FAKE_CURL_DIR", scene)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("fake curl");
    std::thread::sleep(Duration::from_millis(200));
    fs::remove_dir_all(scene).expect("the scene goes");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = waiting.try_wait().expect("wait") {
            return status;
        }
        if std::time::Instant::now() > deadline {
            let _ = waiting.kill();
            let _ = waiting.wait();
            panic!("the fake curl waits for ever on a scene that is gone");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn fake_curl_gives_up_once_its_scene_is_gone() {
    let scene = tempfile::tempdir().expect("scene directory");
    let status = fake_curl_on_a_scene_that_goes(scene.path());
    assert_eq!(status.code(), Some(97), "{status:?}");
}

/// The closed epics of the versions asked, as a board lists them.
fn closed_epic_rows() -> Value {
    json!([
        issue_with_body(30, &["epic"], "closed", "Release: 0.6.5\n\nGoal: a."),
        issue_with_body(31, &["epic"], "closed", "Release: 0.6.4\n\nGoal: b."),
        issue_with_body(32, &["epic"], "closed", "Goal: no release."),
        issue_with_body(33, &["epic"], "closed", "Release: 0.6.6\n\nGoal: c."),
    ])
}

#[test]
fn forgejo_lists_the_closed_epics_of_the_versions_asked() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues?state=closed&type=issues&labels=epic*"),
        200,
        &closed_epic_rows(),
    );
    let versions = [ReleaseVersion::from("0.6.5"), ReleaseVersion::from("0.6.6")];
    let listed = fake.board().closed_epics(&versions).expect("listed");
    let seen: Vec<_> = listed
        .iter()
        .map(|epic| (epic.id.get(), epic.title.as_str(), epic.version.as_str()))
        .collect();
    assert_eq!(seen, [(30, "task 30", "0.6.5"), (33, "task 33", "0.6.6")]);
}

#[test]
fn closed_epics_are_listed_without_their_comments() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues?state=closed&type=issues&labels=epic*"),
        200,
        &closed_epic_rows(),
    );
    let versions = [ReleaseVersion::from("0.6.5")];
    fake.board().closed_epics(&versions).expect("listed");
    let asked = fake.asked();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(
        asked
            .iter()
            .all(|call| !call.contains("comments") && !call.contains("dependencies")),
        "{asked:?}"
    );
}
