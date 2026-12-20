//! The whole manifest: read, defaulted and validated.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use super::sections::{
    ActionName, ActionsSection, AskSection, BoardKind, BoardSection, BookkeeperSection,
    BranchesSection, ChecksSection, ContainerSection, DesignKind, DesignSection, EnvSection,
    EnvVarName, EnvironmentSection, ForbiddenSection, ForgeKind, ForgeSection, ForgeUrl,
    GateSection, ISOLATED_RELEASE_FOLDER, IsolatedSection, IsolationKind, IsolationSection,
    MergeSection, PackSection, PrettySection, ProfilesSection, ProjectSection, ReleaseSection,
    RoleSection, RunnerName, RunnerSection, SpawnSection, StateSection, StrategyName, StyleSection,
    ToolName, TypePhases, VcsKind, VcsSection, VersionSection, WorkspacesSection,
    scheduler_drop_rule, scheduler_drops,
};
use super::{ManifestError, Requirement, layers};
use crate::domain::{MAX_QUESTIONS, ReleaseVersion, RoleName};

/// The key of an `[actions.<name>]` table that names its token's variable.
const TOKEN_ENV_KEY: &str = "token_env";

/// A project's `ZAF.toml`. Only `[project]` and `[board]` are required.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// `[project]`.
    pub project: ProjectSection,
    /// `[requires]`: tool name to version requirement or release tag.
    #[serde(default)]
    pub requires: BTreeMap<ToolName, Requirement>,
    /// `[board]`.
    pub board: BoardSection,
    /// `[vcs]`; absent means no VCS port.
    #[serde(default)]
    pub vcs: Option<VcsSection>,
    /// `[forge]`; absent means no forge port.
    #[serde(default)]
    pub forge: Option<ForgeSection>,
    /// `[design]`; absent means kind `none`.
    #[serde(default)]
    pub design: DesignSection,
    /// `[style]`; absent means the project declares no style file.
    #[serde(default)]
    pub style: Option<StyleSection>,
    /// `[state]`: the state folder and the project's zaf home.
    #[serde(default)]
    pub state: StateSection,
    /// `[workspaces]`.
    #[serde(default)]
    pub workspaces: WorkspacesSection,
    /// `[branches]`.
    #[serde(default)]
    pub branches: BranchesSection,
    /// `[release]`: where a version's release documents live.
    #[serde(default)]
    pub release: ReleaseSection,
    /// `[gate]`; absent means no gate port.
    #[serde(default)]
    pub gate: Option<GateSection>,
    /// `[runners.<name>]`.
    #[serde(default)]
    pub runners: BTreeMap<RunnerName, RunnerSection>,
    /// `[roles.<name>]`, the pack's roles filled in where the project leaves them out.
    #[serde(default)]
    pub roles: BTreeMap<RoleName, RoleSection>,
    /// `[check]` and `[check.<target>]`; a target left out runs no steps.
    #[serde(default)]
    pub check: ChecksSection,
    /// `[actions]`.
    #[serde(default)]
    pub actions: ActionsSection,
    /// `[ask]`.
    #[serde(default)]
    pub ask: AskSection,
    /// `[bookkeeper]`: absent means every default, the Bookkeeper off (release 0.6.2, D22).
    #[serde(default)]
    pub bookkeeper: BookkeeperSection,
    /// `[spawn]`.
    #[serde(default)]
    pub spawn: SpawnSection,
    /// `[merge]`: `merge.per_tick: u32`, the merges one tick may land, at least 1. Default: 1.
    #[serde(default)]
    pub merge: MergeSection,
    /// `[pretty]`: the page whose principles Pretty's review names. Default page: `divide`.
    #[serde(default)]
    pub pretty: PrettySection,
    /// `[isolated]`: zaf works in its own place and delivers one branch into the team's
    /// checkout; absent means the project is not isolated (release 0.6.1, D2).
    #[serde(default)]
    pub isolated: Option<IsolatedSection>,
    /// `[isolation]`, when the manifest still sets it; nothing acts on it (release 0.6.1, D1).
    #[serde(default)]
    pub isolation: Option<IsolationSection>,
    /// `[container]`: the one container a build runs in; absent means none (release 0.6.1, D13).
    #[serde(default)]
    pub container: Option<ContainerSection>,
    /// `[forbidden]`.
    #[serde(default)]
    pub forbidden: ForbiddenSection,
    /// `[profiles]`: the Engineer's own deny rules every profile carries after zaf's, and whose
    /// HOME an instance runs with.
    #[serde(default)]
    pub profiles: ProfilesSection,
    /// `[pack]`; absent means the profiles carry no pack.
    #[serde(default)]
    pub pack: Option<PackSection>,
    /// `[env]`: variables for every child, merged key by key across the layers.
    #[serde(default)]
    pub env: EnvSection,
    /// `[environment]`: the `gate`, `actions` and `instances` tables (D12); each defaults to
    /// today's environment.
    #[serde(default)]
    pub environment: EnvironmentSection,
    /// `[phases]`: a task type's name (the forge's issue type, such as `Task` or `Bug`) to its
    /// ordered list of action names, as in `Task = ["implement", "ci", "merge"]`, or to the name of
    /// a `[strategies]` entry, as in `Task = "build"` (release 0.6.3, D60). A higher layer replaces
    /// a type's whole entry.
    #[serde(default)]
    pub phases: BTreeMap<String, TypePhases>,
    /// `[strategies]`: a name to an ordered list of action names, which `[phases]` and
    /// `[versions."<v>".phases]` may name, as in `build = ["work", "pretty", "publish", "ci"]`.
    /// The pack defines `build` and `build-fast`; a project's entry of the same name wins. The
    /// load refuses a type naming a strategy that is not here, and any list, a type's or a
    /// strategy's, that is empty, names an action twice, or lists `pretty` or `fast` after
    /// `publish` (or `implement`), the phase that opens the pull request.
    #[serde(default)]
    pub strategies: BTreeMap<StrategyName, Vec<ActionName>>,
    /// `[versions."<v>"]`: what a release changes, `[versions."<v>".phases]` among it.
    #[serde(default)]
    pub versions: BTreeMap<ReleaseVersion, VersionSection>,
    /// The file each leaf key was set by, filled where the layers merge; not part of the file.
    #[serde(skip)]
    origins: Origins,
}

/// The layer file of each leaf key a load merged, by dotted path. How a manifest was read says
/// nothing about what it holds, so two origins are always equal and a manifest compares by its
/// settings alone.
#[derive(Debug, Clone, Default)]
pub(super) struct Origins(pub(super) BTreeMap<String, PathBuf>);

impl PartialEq for Origins {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for Origins {}

/// Where a setting's value came from (release 0.6.3, D50): the pack's default, or the file of the
/// layer that set it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Provenance {
    /// No layer set the key: the value is the default.
    Default,
    /// The layer file that set the key.
    File(PathBuf),
}

impl Manifest {
    /// Where the leaf `key` (a dotted path such as `spawn.slots`) got its value: the default, or
    /// the file of the layer that set it. A key no layer set, or one that names no leaf, reads as
    /// the default.
    pub fn provenance(&self, key: &str) -> Provenance {
        self.origins
            .0
            .get(key)
            .map_or(Provenance::Default, |file| Provenance::File(file.clone()))
    }

    /// This manifest with the layer files its keys came from.
    pub(super) fn with_origins(mut self, origins: Origins) -> Self {
        self.origins = origins;
        self
    }

    /// The `[vcs]` kind; none when the manifest has no `[vcs]`.
    pub fn vcs_kind(&self) -> Option<VcsKind> {
        self.vcs.as_ref().map(|section| section.kind)
    }

    /// Keys each `[versions."<name>"]` table by the release its name finds (release 0.6.6,
    /// D31a), `key_of` being that finder. A name it finds nothing for keeps its table as written,
    /// so a table may be set before its release is made. Two tables of one release are refused.
    pub(crate) fn key_versions(
        &mut self,
        key_of: impl Fn(&str) -> Option<ReleaseVersion>,
    ) -> Result<(), ManifestError> {
        let mut names = BTreeMap::new();
        let mut keyed = BTreeMap::new();
        for (name, section) in std::mem::take(&mut self.versions) {
            let key = key_of(name.as_str()).unwrap_or_else(|| name.clone());
            if let Some(first) = names.insert(key.clone(), name.clone()) {
                return Err(ManifestError::VersionTabledTwice {
                    first: first.to_string(),
                    second: name.to_string(),
                });
            }
            keyed.insert(key, section);
        }
        self.versions = keyed;
        Ok(())
    }

    /// The ordered phase actions of the task type `kind` for a task of `version` (release 0.6.3,
    /// D60): the entry of `[versions."<version>".phases]` when `version` is given and names the
    /// type, else the entry of `[phases]`; a strategy's name is read as its `[strategies]` list.
    /// None when no entry names the type. A strategy that is not there never reaches here: the
    /// load refuses it.
    pub fn phase_list(
        &self,
        kind: &str,
        version: Option<&ReleaseVersion>,
    ) -> Option<Vec<ActionName>> {
        let entry = version
            .and_then(|version| self.versions.get(version))
            .and_then(|section| section.phases.get(kind))
            .or_else(|| self.phases.get(kind))?;
        match entry {
            TypePhases::List(list) => Some(list.clone()),
            TypePhases::Strategy(name) => self.strategies.get(name).cloned(),
        }
    }

    /// Every variable the manifest names as holding a token: `[board]`'s and `[forge]`'s
    /// `token_env` (their default when left out) and each `[actions.<name>] token_env`. The
    /// names only, never a value.
    pub fn token_env_names(&self) -> BTreeSet<EnvVarName> {
        let actions = self
            .actions
            .names()
            .filter_map(|action| {
                self.actions
                    .settings(action.as_str())
                    .find(|(key, _)| *key == TOKEN_ENV_KEY)
                    .map(|(_, name)| EnvVarName::from(name))
            })
            .collect::<Vec<_>>();
        std::iter::once(self.board.token_env())
            .chain(self.forge.as_ref().map(ForgeSection::token_env))
            .chain(actions)
            .collect()
    }

    /// Reads, defaults and validates the one manifest file at `path`; an error names it.
    pub fn load(path: &Path) -> Result<Self, ManifestError> {
        let table = layers::read_table(path)?;
        let mut merged = toml::Table::new();
        let mut origins = Origins::default();
        layers::merge_from(&mut merged, table, path, &mut origins);
        Self::from_table(merged)
            .map(|manifest| manifest.with_origins(origins))
            .map_err(|error| error.in_files(&[path]))
    }

    /// Reads the manifest of the project at `root` from the files it holds (`.zaf.toml`,
    /// `.zaf/config.toml` or a lone legacy `ZAF.toml`), with the `config.toml` of the zaf
    /// `home` below them, combined property by property. Every error names its file.
    pub fn load_layers(root: &Path, home: Option<&Path>) -> Result<Self, ManifestError> {
        layers::load(root, home)
    }

    /// Parses, defaults and validates a merged table.
    pub(super) fn from_table(table: toml::Table) -> Result<Self, ManifestError> {
        let release_folder_set = table
            .get("release")
            .and_then(toml::Value::as_table)
            .is_some_and(|release| release.contains_key("folder"));
        let mut manifest: Self = table.try_into()?;
        manifest.fill_pack_defaults();
        if manifest.isolated.is_some() && !release_folder_set {
            manifest.release.folder = PathBuf::from(ISOLATED_RELEASE_FOLDER);
        }
        manifest.validate()?;
        Ok(manifest)
    }

    /// Checks the rules serde cannot express: keys a kind needs, relative paths, ranges.
    pub fn validate(&self) -> Result<(), ManifestError> {
        self.validate_ports()?;
        self.validate_paths()?;
        self.validate_limits()?;
        self.validate_isolated()?;
        self.validate_phases()
    }

    /// An `[isolated]` section zaf could not honour: a board or forge that is not `local` (D2),
    /// a `source` that is not an absolute path to a git checkout, an empty `base` or `branch`, or
    /// a `carry` path that leaves the repository. And a local forge with no `[isolated]`: its
    /// store is the one `zaf setup --isolated` makes, and a build outside isolated mode pushes to
    /// the project's own remote, which the local forge never reads.
    fn validate_isolated(&self) -> Result<(), ManifestError> {
        let forge_kind = self.forge.as_ref().map(|forge| forge.kind);
        let Some(isolated) = &self.isolated else {
            if forge_kind == Some(ForgeKind::Local) {
                return Err(invalid(
                    "forge",
                    "kind",
                    "is `local`, which only isolated mode has: set `[isolated]`, as `zaf setup --isolated <checkout>` does",
                ));
            }
            return Ok(());
        };
        if self.board.kind != BoardKind::Local {
            return Err(invalid(
                "board",
                "kind",
                &format!(
                    "must be `local` in isolated mode, which keeps the board in zaf's own place; got `{}`",
                    self.board.kind
                ),
            ));
        }
        if forge_kind != Some(ForgeKind::Local) {
            let got =
                forge_kind.map_or_else(|| "no [forge]".to_owned(), |kind| format!("`{kind}`"));
            return Err(invalid(
                "forge",
                "kind",
                &format!(
                    "must be `local` in isolated mode, whose pull requests are branches in zaf's store; got {got}"
                ),
            ));
        }
        let source = isolated.source.as_path();
        if !source.is_absolute() {
            return Err(invalid(
                "isolated",
                "source",
                &format!(
                    "must be the absolute path of the team's checkout; got `{}`",
                    source.display()
                ),
            ));
        }
        if !source.join(".git").exists() {
            return Err(invalid(
                "isolated",
                "source",
                &format!(
                    "is not a git checkout: `{}` has no `.git`",
                    source.display()
                ),
            ));
        }
        if isolated
            .base
            .as_ref()
            .is_some_and(|base| base.as_str().trim().is_empty())
        {
            return Err(invalid(
                "isolated",
                "base",
                "must name a ref of the checkout; leave it out for its `origin/main`, else `main`",
            ));
        }
        if isolated.branch.as_str().trim().is_empty() {
            return Err(invalid(
                "isolated",
                "branch",
                "must name a branch; leave it out for `feature/{version}`",
            ));
        }
        if let Some(path) = isolated
            .carry
            .iter()
            .find(|path| reach(Path::new(path.as_str())) != Reach::Below)
        {
            return Err(invalid(
                "isolated",
                "carry",
                &format!("must name paths in the repository; got `{path}`"),
            ));
        }
        Ok(())
    }

    /// A phase list zaf could not run (release 0.6.3, D60): a type naming a strategy that is not
    /// there, and any list, a type's or a strategy's, that is empty, names an action twice, or
    /// lists `pretty` or `fast` after the phase that opens the pull request.
    fn validate_phases(&self) -> Result<(), ManifestError> {
        let version_entries = self.versions.iter().flat_map(|(version, section)| {
            section
                .phases
                .iter()
                .map(move |(kind, entry)| (format!("[versions.\"{version}\".phases]"), kind, entry))
        });
        let entries = self
            .phases
            .iter()
            .map(|(kind, entry)| ("[phases]".to_owned(), kind, entry))
            .chain(version_entries);
        for (table, kind, entry) in entries {
            let place = format!("{table} `{kind}`");
            match entry {
                TypePhases::List(list) => validate_phase_list(&place, list)?,
                TypePhases::Strategy(name) if !self.strategies.contains_key(name) => {
                    return Err(ManifestError::UnknownStrategy {
                        list: place,
                        strategy: name.to_string(),
                    });
                }
                TypePhases::Strategy(_) => {}
            }
        }
        for (name, list) in &self.strategies {
            validate_phase_list(&format!("[strategies] `{name}`"), list)?;
        }
        Ok(())
    }

    fn validate_ports(&self) -> Result<(), ManifestError> {
        match self.board.kind {
            BoardKind::GithubIssues => {
                require_key("board", "repo", self.board.kind, self.board.repo.is_some())?
            }
            BoardKind::GithubProjects => {
                require_key("board", "repo", self.board.kind, self.board.repo.is_some())?;
                require_key(
                    "board",
                    "project",
                    self.board.kind,
                    self.board.project.is_some(),
                )?;
            }
            BoardKind::ForgejoIssues => {
                require_key("board", "repo", self.board.kind, self.board.repo.is_some())?;
                require_key("board", "url", self.board.kind, self.board.url.is_some())?;
                require_web_url("board", self.board.url.as_ref())?;
            }
            BoardKind::Local => {}
        }
        if let Some(forge) = &self.forge {
            match forge.kind {
                ForgeKind::Github => {
                    require_key("forge", "repo", forge.kind, forge.repo.is_some())?
                }
                ForgeKind::Forgejo => {
                    require_key("forge", "repo", forge.kind, forge.repo.is_some())?;
                    require_key("forge", "url", forge.kind, forge.url.is_some())?;
                    require_web_url("forge", forge.url.as_ref())?;
                }
                ForgeKind::Local => {}
            }
            if forge.workflows.is_some() && !forge.kind.has_ci_lookup() {
                return Err(invalid(
                    "forge",
                    "workflows",
                    &format!(
                        "is not read by a `{}` forge, which has no CI lookup",
                        forge.kind
                    ),
                ));
            }
            if forge.no_check.is_some() && !forge.kind.has_ci_lookup() {
                return Err(invalid(
                    "forge",
                    "no_check",
                    &format!(
                        "is not read by a `{}` forge, which has no CI lookup",
                        forge.kind
                    ),
                ));
            }
            if forge.kind != ForgeKind::Local {
                let local_only = [
                    ("ci_slots", forge.ci_slots.is_some()),
                    ("keep", !forge.keep.is_empty()),
                ];
                if let Some((key, _)) = local_only.into_iter().find(|(_, set)| *set) {
                    return Err(invalid(
                        "forge",
                        key,
                        &format!(
                            "is read by the local CI alone, and a `{}` forge has its own CI",
                            forge.kind
                        ),
                    ));
                }
            }
            if let Some(path) = forge
                .keep
                .iter()
                .find(|path| reach(Path::new(path.as_str())) != Reach::Below)
            {
                return Err(invalid(
                    "forge",
                    "keep",
                    &format!("must name folders in the repository; got `{path}`"),
                ));
            }
            if forge.workflows.as_ref().is_some_and(Vec::is_empty) {
                return Err(invalid(
                    "forge",
                    "workflows",
                    "must name at least one folder; leave it out for the forge's own",
                ));
            }
        }
        refuse_dropped_token_env("board", self.board.token_env.as_ref())?;
        refuse_dropped_token_env(
            "forge",
            self.forge
                .as_ref()
                .and_then(|forge| forge.token_env.as_ref()),
        )?;
        if let Some(program) = self.vcs.as_ref().and_then(|vcs| vcs.program.as_ref())
            && program.as_str().trim().is_empty()
        {
            return Err(invalid(
                "vcs",
                "program",
                "must name a program or a path to one",
            ));
        }
        match self.design.kind {
            DesignKind::GitSibling => {
                require_key(
                    "design",
                    "repo",
                    self.design.kind,
                    self.design.repo.is_some(),
                )?;
            }
            DesignKind::RepoDir => require_key(
                "design",
                "path",
                self.design.kind,
                self.design.path.is_some(),
            )?,
            DesignKind::None => {}
        }
        if let Some(IsolationSection {
            kind: IsolationKind::Container,
            ..
        }) = self.isolation
        {
            return Err(invalid(
                "isolation",
                "kind",
                "`container` is refused: containers are the [container] section",
            ));
        }
        Ok(())
    }

    fn validate_paths(&self) -> Result<(), ManifestError> {
        require_relative("workspaces", "path", Some(&self.workspaces.path))?;
        if reach(&self.workspaces.path) != Reach::Below {
            return Err(invalid(
                "workspaces",
                "path",
                &format!(
                    "must stay below the manifest's folder, since zaf finds a workspace's project by walking up from it; got `{}`",
                    self.workspaces.path.display()
                ),
            ));
        }
        require_state_path("root", Some(&self.state.root))?;
        require_state_path("home", self.state.home.as_ref())?;
        require_relative("release", "folder", Some(&self.release.folder))?;
        require_relative("design", "path", self.design.path.as_ref())?;
        require_relative("design", "index", self.design.index.as_ref())?;
        require_relative(
            "style",
            "path",
            self.style.as_ref().map(|style| &style.path),
        )?;
        require_relative(
            "pack",
            "path",
            self.pack.as_ref().and_then(|pack| pack.path.as_ref()),
        )
    }

    fn validate_limits(&self) -> Result<(), ManifestError> {
        if !self.branches.task.as_ref().contains("{task}") {
            return Err(invalid(
                "branches",
                "task",
                "must hold `{task}`, or every task shares one branch",
            ));
        }
        if !self.release.folder.to_string_lossy().contains("{version}") {
            return Err(invalid(
                "release",
                "folder",
                "must hold `{version}`, or every version shares one folder",
            ));
        }
        if let Some(tag) = &self.release.tag
            && !tag.contains("{version}")
        {
            return Err(invalid(
                "release",
                "tag",
                "must hold `{version}`, or every version shares one tag",
            ));
        }
        if self.spawn.slots == 0 {
            return Err(invalid("spawn", "slots", "must be at least 1"));
        }
        if self.merge.per_tick == 0 {
            return Err(invalid(
                "merge",
                "per_tick",
                "must be a whole number of at least 1",
            ));
        }
        if self.spawn.tick_minutes == 0 {
            return Err(invalid("spawn", "tick_minutes", "must be at least 1"));
        }
        if let Some(budget) = self.spawn.budget
            && self.spawn.reserve >= budget.get()
        {
            return Err(invalid(
                "spawn",
                "reserve",
                &format!("must be under the budget of {budget} units"),
            ));
        }
        let guard = &self.spawn.guard;
        let ascending = guard.windows(2).all(|pair| pair[0] < pair[1]);
        let in_range = guard.iter().all(|percent| (1..=100).contains(percent));
        if !ascending || !in_range {
            return Err(invalid(
                "spawn",
                "guard",
                "must be strictly ascending percentages from 1 to 100",
            ));
        }
        if self.actions.timeout_minutes == 0 {
            return Err(invalid("actions", "timeout_minutes", "must be at least 1"));
        }
        if self.ask.ladder.is_empty() {
            return Err(invalid("ask", "ladder", "must name at least one rung"));
        }
        if !(1..=MAX_QUESTIONS).contains(&self.ask.max) {
            return Err(invalid(
                "ask",
                "max",
                &format!("must be from 1 to {MAX_QUESTIONS}"),
            ));
        }
        if let Some(pack) = &self.pack
            && pack.path.is_some() == pack.tag.is_some()
        {
            return Err(invalid("pack", "path", "or `tag`: give exactly one"));
        }
        for (name, runner) in &self.runners {
            if runner.timeout_minutes == 0 {
                return Err(invalid(
                    "runners",
                    "timeout_minutes",
                    &format!("must be at least 1 (runner `{name}`)"),
                ));
            }
        }
        Ok(())
    }

    fn fill_pack_defaults(&mut self) {
        for (name, role) in RoleSection::pack_defaults() {
            self.roles.entry(RoleName::from(name)).or_insert(role);
        }
        // The pack's strategies (D60); a project's own entry of the same name wins.
        let build = ["work", "pretty", "publish", "ci", "review", "merge"];
        let build_fast = ["work", "pretty", "fast", "publish", "ci", "review", "merge"];
        for (name, actions) in [("build", &build[..]), ("build-fast", &build_fast[..])] {
            self.strategies
                .entry(StrategyName::from(name))
                .or_insert_with(|| actions.iter().map(|a| ActionName::from(*a)).collect());
        }
    }
}

impl FromStr for Manifest {
    type Err = ManifestError;

    /// Parses the manifest, fills the pack's defaults and validates the result.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::from_table(text.parse::<toml::Table>()?)
    }
}

/// The actions that open the pull request: `publish`, and `implement`, which runs `slice-pr`
/// (release 0.6.3, D61).
const PUBLISHING_ACTIONS: [&str; 2] = ["publish", "implement"];

/// The actions that review the slice before it is pushed: Pretty and Fast (D60).
const REVIEW_ACTIONS: [&str; 2] = ["pretty", "fast"];

/// Refuses a list of actions zaf could not run, `place` naming it in the error: an empty one, one
/// naming an action twice, and one listing `pretty` or `fast` after the phase that opens the pull
/// request.
fn validate_phase_list(place: &str, list: &[ActionName]) -> Result<(), ManifestError> {
    if list.is_empty() {
        return Err(ManifestError::EmptyPhaseList {
            list: place.to_owned(),
        });
    }
    for (at, name) in list.iter().enumerate() {
        if list[..at].contains(name) {
            return Err(ManifestError::PhaseListedTwice {
                list: place.to_owned(),
                name: name.to_string(),
            });
        }
    }
    let publish = list
        .iter()
        .position(|name| PUBLISHING_ACTIONS.contains(&name.as_str()));
    if let Some(publish) = publish
        && let Some(review) = list[publish + 1..]
            .iter()
            .find(|name| REVIEW_ACTIONS.contains(&name.as_str()))
    {
        return Err(ManifestError::ReviewAfterPublish {
            list: place.to_owned(),
            review: review.to_string(),
            publish: list[publish].to_string(),
        });
    }
    Ok(())
}

fn require_key(
    section: &'static str,
    key: &'static str,
    kind: impl ToString,
    present: bool,
) -> Result<(), ManifestError> {
    if present {
        return Ok(());
    }
    let missing_key_error = ManifestError::MissingKey {
        section,
        key,
        kind: kind.to_string(),
    };
    Err(missing_key_error)
}

/// Refuses a `url` that is not `http://` or `https://`.
fn require_web_url(section: &'static str, url: Option<&ForgeUrl>) -> Result<(), ManifestError> {
    match url {
        Some(url)
            if !url.as_str().starts_with("http://") && !url.as_str().starts_with("https://") =>
        {
            Err(invalid(
                section,
                "url",
                &format!("must start with `http://` or `https://`, got `{url}`"),
            ))
        }
        _ => Ok(()),
    }
}

/// Refuses a `token_env` the scheduler would drop: the token would never reach the zaf it
/// starts (D24). The refusal names the rule.
fn refuse_dropped_token_env(
    section: &'static str,
    token_env: Option<&EnvVarName>,
) -> Result<(), ManifestError> {
    match token_env {
        Some(name) if scheduler_drops(name.as_str()) => Err(invalid(
            section,
            "token_env",
            &format!(
                "names `{name}`, which the scheduler would drop ({}): name another variable",
                scheduler_drop_rule()
            ),
        )),
        _ => Ok(()),
    }
}

fn require_relative(
    section: &'static str,
    key: &'static str,
    path: Option<&PathBuf>,
) -> Result<(), ManifestError> {
    let Some(path) = path.filter(|path| path.is_absolute() || path.has_root()) else {
        return Ok(());
    };
    let absolute_path_error = ManifestError::AbsolutePath {
        section,
        key,
        path: path.clone(),
    };
    Err(absolute_path_error)
}

/// Refuses a `[state]` path zaf cannot honour: an empty one, and one that starts with `~`,
/// which zaf does not expand.
fn require_state_path(key: &'static str, path: Option<&PathBuf>) -> Result<(), ManifestError> {
    let Some(path) = path else {
        return Ok(());
    };
    if path.as_os_str().is_empty() {
        return Err(invalid("state", key, "must name a folder"));
    }
    if path.to_string_lossy().starts_with('~') {
        return Err(invalid(
            "state",
            key,
            &format!(
                "starts with `~`, which zaf does not expand: give an absolute path or one relative to the manifest's folder; got `{}`",
                path.display()
            ),
        ));
    }
    Ok(())
}

/// Where a relative path lands from the folder it is taken from, read without the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// Strictly below the folder.
    Below,
    /// The folder itself, as `.` or `a/..`.
    Itself,
    /// Out of the folder, through `..` or a root.
    Outside,
}

fn reach(path: &Path) -> Reach {
    let mut depth: usize = 0;
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => match depth.checked_sub(1) {
                Some(up) => depth = up,
                None => return Reach::Outside,
            },
            std::path::Component::Normal(_) => depth += 1,
            std::path::Component::RootDir | std::path::Component::Prefix(_) => {
                return Reach::Outside;
            }
        }
    }
    if depth == 0 {
        Reach::Itself
    } else {
        Reach::Below
    }
}

fn invalid(section: &'static str, key: &'static str, reason: &str) -> ManifestError {
    ManifestError::Invalid {
        section,
        key,
        reason: reason.to_owned(),
    }
}

#[cfg(test)]
mod tests;
