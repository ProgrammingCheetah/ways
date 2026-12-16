//! The forge contract (`forge_contract/shared.rs`) on each forge this crate can reach: the fake
//! forge on every run, and Forgejo against a real instance when its variables are set.
//!
//! Forgejo runs when `ZAF_CONTRACT_FORGEJO_URL` names an instance, `ZAF_CONTRACT_FORGEJO_REPO` a
//! scratch repository on it and `ZAF_CONTRACT_FORGEJO_TOKEN_ENV` the variable holding a token
//! that can write there (the token itself is never in a test's variables); without all three it
//! passes without running. Each check makes a branch with one new file off the repository's
//! default branch and opens a pull request for it; a check is a commit status at the branch's
//! head. The branches are deleted when the test ends, and the pull requests still open are
//! closed; the merged one stays.

#[path = "forge_contract/shared.rs"]
mod shared;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use zaf::adapters::forgejo::{ForgejoApi, ForgejoCiFilter, ForgejoForge, Method};
use zaf::domain::{PullRequestFilter, RepoPath};
use zaf::fakes::{FakeCiFilter, FakeForge};
use zaf::manifest::{EnvVarName, ForgeUrl, RepoName};
use zaf::ports::{
    AccessCheck, BranchChecks, BranchName, ChangedFiles, Check, CheckLink, CheckLog, CheckName,
    CheckRun, CheckState, CiFilter, CommitId, Forge, MergeOutcome, MergeStrategy, NewPullRequest,
    Opened, PortError, PrBody, PrNumber, PrTitle, PullRequest, ReviewComment, ScanningAlert,
};

use shared::{ForgeFixture, forge_contract};

/// The environment variable naming the Forgejo instance.
const URL_VAR: &str = "ZAF_CONTRACT_FORGEJO_URL";

/// The environment variable naming the scratch repository (`owner/name`) on that instance.
const REPO_VAR: &str = "ZAF_CONTRACT_FORGEJO_REPO";

/// The environment variable naming the variable that holds the token.
const TOKEN_ENV_VAR: &str = "ZAF_CONTRACT_FORGEJO_TOKEN_ENV";

/// The folder the contract's files land in on the default branch.
const FOLDER: &str = "zaf-forge-contract";

/// The commit status the contract posts.
const CONTEXT: &str = "zaf-contract / check";

/// The door to the scratch repository; none unless all three variables are set.
fn api_from_env() -> Option<ForgejoApi> {
    let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let url = var(URL_VAR)?;
    let repo = var(REPO_VAR)?;
    let token_env = var(TOKEN_ENV_VAR)?;
    let api = ForgejoApi::from_env(
        ForgeUrl::from(url.as_str()),
        RepoName::from(repo.as_str()),
        EnvVarName::from(token_env.as_str()),
    );
    assert!(
        api.has_token(),
        "{TOKEN_ENV_VAR} names `{token_env}`, which holds no token"
    );
    Some(api)
}

/// The fake forge, shared with its fixture's arrangers. The fake keeps a pull request's head and
/// files apart from its branch, so a pull request opened for a branch the fixture made is given
/// that branch's commit and file, as a real forge reads them from the branch; every other call
/// is the fake's own.
struct SharedFake {
    fake: Rc<FakeForge>,
    /// Each branch the fixture made: its commit and the one file it adds.
    branches: Rc<RefCell<BTreeMap<String, (String, String)>>>,
}

impl Forge for SharedFake {
    fn merged_from(
        &self,
        head: &zaf::ports::BranchName,
        base: &zaf::ports::BranchName,
    ) -> Result<Option<zaf::ports::PrRef>, zaf::ports::PortError> {
        self.fake.merged_from(head, base)
    }

    fn checks(&self, pr: PrNumber) -> Result<Vec<Check>, PortError> {
        self.fake.checks(pr)
    }

    fn branch_checks(&self, branch: &BranchName) -> Result<BranchChecks, PortError> {
        self.fake.branch_checks(branch)
    }

    fn review_comments(&self, pr: PrNumber) -> Result<Vec<ReviewComment>, PortError> {
        self.fake.review_comments(pr)
    }

    fn checks_at(&self, pr: PrNumber, head: Option<&str>) -> Result<Vec<Check>, PortError> {
        self.fake.checks_at(pr, head)
    }

    fn pull_request(&self, pr: PrNumber) -> Result<PullRequest, PortError> {
        self.fake.pull_request(pr)
    }

    fn head(&self, pr: PrNumber) -> Result<Option<String>, PortError> {
        self.fake.head(pr)
    }

    fn merged(&self, pr: PrNumber) -> Result<bool, PortError> {
        self.fake.merged(pr)
    }

    fn changed_files(&self, pr: PrNumber) -> Result<ChangedFiles, PortError> {
        self.fake.changed_files(pr)
    }

    fn scanning_alerts(&self, pr: PrNumber) -> Result<Vec<ScanningAlert>, PortError> {
        self.fake.scanning_alerts(pr)
    }

    fn handoff(&self, pr: PrNumber) -> Result<Option<String>, PortError> {
        self.fake.handoff(pr)
    }

    fn set_handoff(&self, pr: PrNumber, text: &str) -> Result<(), PortError> {
        self.fake.set_handoff(pr, text)
    }

    /// The fake's open; a new pull request of a branch the fixture made is put at the branch's
    /// commit, changing its file.
    fn open_pull_request(&self, request: &NewPullRequest) -> Result<Opened, PortError> {
        let opened = self.fake.open_pull_request(request)?;
        if let Opened::New(pr) = &opened
            && let Some((commit, file)) = self.branches.borrow().get(request.head.as_str())
        {
            self.fake.set_head(pr.number, Some(commit))?;
            self.fake.set_changed_files(pr.number, &[file])?;
        }
        Ok(opened)
    }

    fn default_branch(&self) -> Result<BranchName, PortError> {
        self.fake.default_branch()
    }

    fn merge_pull_request(
        &self,
        pr: PrNumber,
        strategy: MergeStrategy,
        head: Option<&CommitId>,
    ) -> Result<MergeOutcome, PortError> {
        self.fake.merge_pull_request(pr, strategy, head)
    }

    fn check_runs(&self, pr: PrNumber) -> Result<Vec<CheckRun>, PortError> {
        self.fake.check_runs(pr)
    }

    fn check_log(&self, link: &CheckLink) -> Result<CheckLog, PortError> {
        self.fake.check_log(link)
    }

    fn access(&self) -> Vec<AccessCheck> {
        self.fake.access()
    }
}

/// The fake forge under the contract: branches off `main`, each at its own made-up commit, and
/// a check recorded as the one check of the branch's pull request.
fn fake_fixture() -> ForgeFixture<SharedFake> {
    let fake = Rc::new(FakeForge::default());
    let branches = Rc::new(RefCell::new(BTreeMap::new()));
    let new_head = {
        let fake = Rc::clone(&fake);
        let branches = Rc::clone(&branches);
        let made = Cell::new(0_u32);
        Box::new(move |word: &str| {
            made.set(made.get() + 1);
            let name = format!("zaf-forge-contract-{word}-{}", made.get());
            let commit = format!("{:040x}", made.get());
            fake.set_branch(&name, &commit, Vec::new());
            let file = format!("{FOLDER}/{word}.txt");
            branches.borrow_mut().insert(name.clone(), (commit, file));
            BranchName::from(name.as_str())
        })
    };
    let record_check = {
        let fake = Rc::clone(&fake);
        Box::new(move |branch: &BranchName, state: CheckState| {
            let pr = (1_u64..)
                .map(PrNumber::from)
                .map_while(|pr| fake.request(pr).map(|request| (pr, request)))
                .find(|(_, request)| request.slice.as_str() == branch.as_str())
                .map(|(pr, _)| pr)
                .unwrap_or_else(|| panic!("no pull request for `{}`", branch.as_str()));
            let check = Check {
                name: CheckName::from(CONTEXT),
                state,
                finished_at: (state != CheckState::Pending).then(SystemTime::now),
            };
            fake.set_checks(pr, vec![check])
                .expect("the check is recorded");
        })
    };
    ForgeFixture {
        forge: SharedFake { fake, branches },
        base: BranchName::from("main"),
        new_head,
        record_check,
    }
}

#[test]
fn forge_contract_runs_on_the_fake_forge() {
    forge_contract(&fake_fixture());
}

/// What the Forgejo fixture made, removed when the test ends, pass or fail: its branches, and
/// the pull requests on them still open.
struct Cleanup {
    api: ForgejoApi,
    branches: Rc<RefCell<Vec<String>>>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        let branches = self.branches.borrow();
        let open: Vec<Value> = self.api.list("pulls?state=open").unwrap_or_default();
        let ours = |pull: &&Value| {
            pull["head"]["ref"]
                .as_str()
                .is_some_and(|name| branches.iter().any(|branch| branch == name))
        };
        for number in open
            .iter()
            .filter(ours)
            .filter_map(|pull| pull["number"].as_u64())
        {
            let _ = self.api.probe(
                Method::Patch,
                &format!("pulls/{number}"),
                Some(&json!({ "state": "closed" })),
            );
        }
        for branch in branches.iter() {
            let _ = self
                .api
                .probe(Method::Delete, &format!("branches/{branch}"), None);
        }
    }
}

/// The commit status Forgejo takes for a check's state.
fn status_of(state: CheckState) -> &'static str {
    match state {
        CheckState::Pending => "pending",
        CheckState::Passed => "success",
        CheckState::Failed => "failure",
    }
}

/// The Forgejo forge on the scratch repository under the contract, its token proved first:
/// branches off the default branch, each adding one file, and a check posted as a commit status
/// at the branch's head; with what removes them.
fn forgejo_fixture(api: &ForgejoApi) -> (ForgeFixture<ForgejoForge>, Cleanup) {
    let forge = ForgejoForge::from(api.clone());
    // The token may read the repository and write its pull requests and issues.
    for check in forge.access() {
        assert!(check.ok, "{} failed: {}", check.what, check.detail);
    }
    let base = api
        .get::<Value>("")
        .expect("the repository reads")
        .get("default_branch")
        .and_then(Value::as_str)
        .expect("a default branch")
        .to_owned();
    assert_eq!(forge.default_branch(), Ok(BranchName::from(base.as_str())));
    let made = Rc::new(RefCell::new(Vec::new()));
    let new_head = {
        let api = api.clone();
        let base = base.clone();
        let made = Rc::clone(&made);
        Box::new(move |word: &str| {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("after the epoch")
                .as_nanos();
            let id = format!("{word}-{}-{stamp}", std::process::id());
            let branch = format!("zaf-forge-contract-{id}");
            let created = api
                .probe(
                    Method::Post,
                    &format!("contents/{FOLDER}/{id}.txt"),
                    Some(&json!({
                        "content": base64(format!("zaf forge contract {id}\n").as_bytes()),
                        "message": "zaf forge contract: one new file",
                        "branch": base,
                        "new_branch": branch,
                    })),
                )
                .expect("the file posts");
            assert_eq!(
                created.status,
                201,
                "creating the branch: {}",
                created.message()
            );
            made.borrow_mut().push(branch.clone());
            BranchName::from(branch.as_str())
        })
    };
    let record_check = {
        let api = api.clone();
        let link = format!("{}/{}", api.url(), api.repo());
        Box::new(move |branch: &BranchName, state: CheckState| {
            let read: Value = api
                .get(&format!("branches/{}", branch.as_str()))
                .expect("the branch reads");
            let sha = read["commit"]["id"].as_str().expect("the branch's commit");
            post_status(&api, sha, status_of(state), &link);
        })
    };
    let fixture = ForgeFixture {
        forge,
        base: BranchName::from(base.as_str()),
        new_head,
        record_check,
    };
    let cleanup = Cleanup {
        api: api.clone(),
        branches: made,
    };
    (fixture, cleanup)
}

#[test]
fn forge_contract_runs_on_forgejo() {
    let Some(api) = api_from_env() else {
        return;
    };
    let (fixture, cleanup) = forgejo_fixture(&api);
    forge_contract(&fixture);

    // Forgejo has no API for a job's log: a check's log is its link.
    let link = format!("{}/{}", api.url(), api.repo());
    assert_eq!(
        fixture.forge.check_log(&CheckLink::from(link.as_str())),
        Ok(CheckLog::AtLink)
    );

    // The branches go when `cleanup` drops; the merged pull request stays.
    let made = cleanup.branches.borrow().clone();
    drop(cleanup);
    for branch in made {
        let gone = api.get::<Value>(&format!("branches/{branch}"));
        assert!(matches!(gone, Err(PortError::NotFound(_))), "{gone:?}");
    }
}

/// Standard base64, as the contents API takes a file's bytes.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (at, byte)| {
            word | u32::from(*byte) << (16 - 8 * at)
        });
        for at in 0..4 {
            if at <= chunk.len() {
                let index = (word >> (18 - 6 * at)) & 0x3f;
                text.push(char::from(ALPHABET[index as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// Posts a commit status at `sha`.
fn post_status(api: &ForgejoApi, sha: &str, state: &str, link: &str) {
    let reply = api
        .probe(
            Method::Post,
            &format!("statuses/{sha}"),
            Some(&json!({
                "state": state,
                "context": CONTEXT,
                "target_url": link,
                "description": "the zaf forge contract",
            })),
        )
        .expect("the status posts");
    assert!(reply.success(), "posting a status: {}", reply.message());
}

/// A pull request on the fake forge.
fn fake_pull(forge: &FakeForge) -> zaf::ports::PrNumber {
    let request = NewPullRequest {
        head: BranchName::from("feature/v1-1-2"),
        base: BranchName::from("main"),
        title: PrTitle::from("a change"),
        body: PrBody::from("a body"),
    };
    match forge.open_pull_request(&request).expect("it opens") {
        Opened::New(pr) | Opened::AlreadyOpen(pr) => pr.number,
    }
}

#[test]
fn changed_files_lists_a_rename_under_both_names() {
    let forge = FakeForge::default();
    let pr = fake_pull(&forge);
    forge
        .set_changed_files(pr, &["README.md", "zaf/x.rs", "docs/x.rs"])
        .expect("files");
    let listed = forge.changed_files(pr).expect("the files read");
    let names: Vec<&str> = listed.paths.iter().map(RepoPath::as_str).collect();
    assert_eq!(names, ["README.md", "zaf/x.rs", "docs/x.rs"]);
    assert!(!listed.cut_short);
    assert_eq!(listed.last().map(RepoPath::as_str), Some("docs/x.rs"));
}

#[test]
fn changed_files_reads_past_one_page() {
    let forge = FakeForge::default();
    let pr = fake_pull(&forge);
    let names: Vec<String> = (0..130).map(|at| format!("src/file{at}.rs")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    forge.set_changed_files(pr, &refs).expect("files");
    let listed = forge.changed_files(pr).expect("the files read");
    assert_eq!(listed.paths.len(), 130);
    assert!(!listed.cut_short);
    forge.set_changed_files_cut_short(pr, true).expect("cut");
    assert!(forge.changed_files(pr).expect("read").cut_short);
}

#[test]
fn base64_is_the_standard_alphabet_with_padding() {
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(b"foobar"), "Zm9vYmFy");
}

/// The folder Forgejo Actions reads workflows from.
const WORKFLOWS: &str = ".forgejo/workflows";

/// Two branches the contract made on the scratch repository, removed when it ends: a base with a
/// `.yml` and a `.yaml` workflow, and a head off it that adds a third file the base does not have.
struct Scene {
    api: ForgejoApi,
    base: String,
    head: String,
    base_paths: [String; 2],
    head_path: String,
}

impl Drop for Scene {
    fn drop(&mut self) {
        for branch in [&self.head, &self.base] {
            let _ = self
                .api
                .probe(Method::Delete, &format!("branches/{branch}"), None);
        }
    }
}

/// Writes `path` on `from`, on a new branch named `new_branch` when one is given.
fn write_file(api: &ForgejoApi, path: &str, text: &str, from: &str, new_branch: Option<&str>) {
    let mut body = json!({
        "content": base64(text.as_bytes()),
        "message": "zaf forge contract: a workflow",
        "branch": from,
    });
    if let Some(name) = new_branch {
        body["new_branch"] = json!(name);
    }
    let reply = api
        .probe(Method::Post, &format!("contents/{path}"), Some(&body))
        .expect("the file posts");
    assert_eq!(reply.status, 201, "writing {path}: {}", reply.message());
}

fn forgejo_scene(api: &ForgejoApi) -> Scene {
    let default = api
        .get::<Value>("")
        .expect("the repository reads")
        .get("default_branch")
        .and_then(Value::as_str)
        .expect("a default branch")
        .to_owned();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch")
        .as_nanos();
    let id = format!("{}-{stamp}", std::process::id());
    let scene = Scene {
        api: api.clone(),
        base: format!("zaf-ci-contract-base-{id}"),
        head: format!("zaf-ci-contract-head-{id}"),
        base_paths: [
            format!("{WORKFLOWS}/zaf-contract-{id}.yml"),
            format!("{WORKFLOWS}/zaf-contract-{id}.yaml"),
        ],
        head_path: format!("{WORKFLOWS}/zaf-contract-head-{id}.yml"),
    };
    write_file(
        api,
        &scene.base_paths[0],
        "on: pull_request\njobs: {}\n",
        &default,
        Some(&scene.base),
    );
    write_file(
        api,
        &scene.base_paths[1],
        "on: push\njobs: {}\n",
        &scene.base,
        None,
    );
    write_file(
        api,
        &scene.head_path,
        "on: pull_request\njobs: {}\n",
        &scene.base,
        Some(&scene.head),
    );
    scene
}

/// The workflow paths `filter` finds at `branch`.
fn paths_at(filter: &dyn CiFilter, branch: &str) -> Vec<String> {
    filter
        .workflows(&BranchName::from(branch))
        .expect("the workflows read")
        .into_iter()
        .map(|workflow| workflow.path.as_str().to_owned())
        .collect()
}

#[test]
fn ci_filter_reads_the_base_not_the_head() {
    // The fake: a workflow at the base and a different one added on the head.
    let fake = FakeCiFilter::default();
    fake.set_workflow(
        "main",
        ".forgejo/workflows/base.yml",
        PullRequestFilter::AnyChange,
    );
    fake.set_workflow(
        "feature/x",
        ".forgejo/workflows/base.yml",
        PullRequestFilter::AnyChange,
    );
    fake.set_workflow(
        "feature/x",
        ".forgejo/workflows/head.yml",
        PullRequestFilter::NoTrigger,
    );
    assert_eq!(paths_at(&fake, "main"), [".forgejo/workflows/base.yml"]);

    // Forgejo, against a real instance when one is named. The GitHub adapter has no scratch
    // repository to run against: its unit test holds that it reads the base's ref alone.
    let Some(api) = api_from_env() else {
        return;
    };
    let scene = forgejo_scene(&api);
    let filter = ForgejoCiFilter::from(api);
    let at_base = paths_at(&filter, &scene.base);
    assert!(
        !at_base.contains(&scene.head_path),
        "the head's workflow came through: {at_base:?}"
    );
    assert!(
        at_base.contains(&scene.base_paths[0]),
        "the base's own is missing: {at_base:?}"
    );
    let at_head = paths_at(&filter, &scene.head);
    assert!(at_head.contains(&scene.head_path), "{at_head:?}");
}

#[test]
fn ci_filter_reads_yml_and_yaml() {
    let fake = FakeCiFilter::default();
    fake.set_workflow(
        "main",
        ".forgejo/workflows/a.yml",
        PullRequestFilter::AnyChange,
    );
    fake.set_workflow(
        "main",
        ".forgejo/workflows/b.yaml",
        PullRequestFilter::NoTrigger,
    );
    assert_eq!(
        paths_at(&fake, "main"),
        [".forgejo/workflows/a.yml", ".forgejo/workflows/b.yaml"]
    );

    let Some(api) = api_from_env() else {
        return;
    };
    let scene = forgejo_scene(&api);
    let filter = ForgejoCiFilter::from(api);
    let found = filter
        .workflows(&BranchName::from(scene.base.as_str()))
        .expect("the workflows read");
    let filter_of = |path: &str| {
        found
            .iter()
            .find(|workflow| workflow.path.as_str() == path)
            .map(|workflow| workflow.filter.clone())
    };
    assert_eq!(
        filter_of(&scene.base_paths[0]),
        Some(PullRequestFilter::AnyChange)
    );
    assert_eq!(
        filter_of(&scene.base_paths[1]),
        Some(PullRequestFilter::NoTrigger)
    );
}
