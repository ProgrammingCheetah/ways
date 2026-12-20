//! The manifest: everything zaf knows about a project.
//!
//! It is read from `.zaf.toml`, `.zaf/config.toml` and the `config.toml` of the zaf home,
//! combined property by property (a root `ZAF.toml` standing alone still loads).
//!
//! zaf is project-blind: no project word in the binary, no assumed language,
//! VCS, forge or design source. Absent sections take the pack's defaults;
//! an external thing left undeclared is absent, and the checks that need it are dropped.

mod document;
mod errors;
mod layers;
mod requirement;
mod sections;

pub use document::{Manifest, Provenance};
pub use errors::ManifestError;
pub use layers::{
    FOLDER_FILE, HOME_FILE, LEGACY_FILE, LOCAL_FILE, PROJECT_DIR, ProjectFiles, ROOT_FILE,
    declares_section, files_read, project_dir, workspaces_path_lenient,
};
pub use requirement::{Requirement, RequirementError};
pub use sections::{
    ActionName, ActionsSection, AskSection, BoardKind, BoardSection, BookkeeperSection,
    BranchPattern, BranchesSection, CheckSection, CheckTarget, CheckoutPath, ChecksSection,
    CommandLine, ContainerSection, DEFAULT_CI_SLOTS, DEFAULT_DESIGN_INDEX, DEFAULT_ISOLATED_BRANCH,
    DEFAULT_PRETTY_PAGE, DEFAULT_RELEASE_FOLDER, DEFAULT_STATE_FIELD, DEFAULT_STATE_ROOT,
    DEFAULT_TOKEN_ENV, DesignKind, DesignSection, Effort, EnvRelease, EnvSection, EnvVarName,
    EnvironmentSection, EnvironmentSet, EnvironmentTable, ForbiddenSection, ForgeKind,
    ForgeSection, ForgeUrl, GateSection, HomeKind, HomeLink, ISOLATED_RELEASE_FOLDER,
    IsolatedSection, IsolationKind, IsolationSection, MergeSection, ModelName, NoCheck,
    PR_PLACEHOLDERS, PackSection, PermissionRule, PrPiece, PrTemplate, PrettySection,
    ProfilesSection, ProjectName, ProjectSection, RefName, ReleaseSection, RepoName, RoleSection,
    Rung, RunnerName, RunnerSection, SizesSection, SpawnSection, StateSection, StrategyName,
    StyleSection, ToolName, TypePhases, VcsKind, VcsSection, VersionSection, WorkflowsFolder,
    WorkspacesSection, scheduler_drop_rule, scheduler_drops,
};
