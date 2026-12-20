//! `zaf profile init`: generate `.zaf/profiles/<name>/`, a complete Claude home per profile.
//!
//! The stamp it writes last records the [`GENERATION`] of what it writes and a digest per input
//! (see `stamp.rs`): a profile is stale when its generation or a digest differs, and no longer
//! for the zaf version alone.
//!
//! Each profile the manifest's roles name gets `settings.json`, `CLAUDE.md` and the
//! `projects/`, `memory/` and `plugins/` folders, ready for `CLAUDE_CONFIG_DIR`.
//! Generation is deterministic (sorted keys, fixed order, no timestamps), so a rerun
//! rewrites only the files whose bytes differ and says which.
//!
//! With a `[pack]`, every profile that carries plugins gets the pack registered through
//! Claude's own plugin commands, run through the [`Shell`] port with `CLAUDE_CONFIG_DIR`
//! set to the profile (a raw copy under `plugins/` is invisible to Claude):
//! - `[pack] path`: the project root is added as a marketplace (its
//!   `.claude-plugin/marketplace.json` names the marketplace and lists the pack) and the
//!   pack is installed from it. What is installed is read with [`installed_version`] from the
//!   profile's `plugins/installed_plugins.json`, and what is added from
//!   `claude plugin marketplace list`; neither issues a command, unless the pack's
//!   `plugin.json` now declares another version than the one installed: then
//!   `claude plugin marketplace update` and `claude plugin update` bring the profile to it.
//! - `[pack] tag`: the `ways` marketplace on GitHub is added unless `claude plugin marketplace
//!   list` shows it, then `claude plugin install teams@ways` runs. Claude Code offers no version
//!   pin, so the version installed is read with [`installed_version`], recorded under
//!   `plugins/.zaf-pack-tag`, and must be the tag's version, else init refuses
//!   ([`ProfileError::PackVersion`]). A rerun whose record matches the tag runs nothing.
//!
//! The two share the install step. The profile's settings enable the pack, and are written
//! before the pack step (so a failed install never leaves a profile without its denies) and
//! again after it when the install changed them.
//!
//! Every generated profile, with or without the pack, also gets zaf's MCP server registered at
//! user scope in its own Claude config (`claude mcp add-json --scope user`, see `mcp.rs`): `get`
//! first, nothing more when it shows our entry, an add when it shows nothing, a remove and an add
//! when it shows another `zaf` entry. It runs after the settings are written and before the stamp.
//!
//! The login is shared, never copied: a profile's `.credentials.json` is a symlink to the one
//! file in the Claude home, so a rotated refresh token reaches every profile at once. The
//! Claude home is `$HOME/.claude` and never `CLAUDE_CONFIG_DIR`, which in a spawned instance
//! names a profile. A file already at the profile's path is left alone for doctor to report.
//! When zaf has a login of its own (0.6.3 D56), no link is made and a symlink already at the
//! profile's path is removed.
//!
//! With `[profiles] home = "own"`, each generated profile also gets its own HOME under its folder
//! (see `own_home.rs`), which the runner sets for its instances.

use std::env;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

mod mcp;
mod own_home;
mod stamp;

#[cfg(test)]
pub(crate) use mcp::GET_SHOWS_OURS;
pub use mcp::{
    McpRegistration, ZAF_MCP_ENTRY, ZAF_MCP_NAME, mcp_add_line, mcp_get_line, mcp_remove_line,
};
pub use own_home::{GIT_CONFIG_GLOBAL_VAR, GITCONFIG_FILE, OWN_HOME_DIR, home_env, own_home};
#[cfg(test)]
pub use stamp::write_stamps;
pub use stamp::{PARTS, Reason, STAMP_FILE, StaleProfile, stale, stale_homes, stale_line};

use crate::app::actions::forbidden_action;
use crate::app::bookkeeper::resume::RESUMED_FILE;
use crate::app::bookkeeper::runs::BOOKKEEPER_ROLE;
use crate::app::brief::{BRIEFS_DIR, INTERFACE_PAGE};
use crate::app::broker::{LAUNCH_RECORD, socket_in};
use crate::app::login;
use crate::app::plan::vocabulary_refused;
use crate::app::schedule::record::PHASES_DIR;
use crate::app::spawn::runs::{HOLDER_FILE, LAUNCH_FILE};
use crate::app::spawn::{ROLES_DIR, RUNS_DIR};
use crate::composition::{Composition, HOME_VAR, zaf_home};
use crate::domain::Profile;
use crate::manifest::{
    CommandLine, Effort, FOLDER_FILE, LEGACY_FILE, LOCAL_FILE, Manifest, PackSection, Provenance,
    ROOT_FILE, RoleSection, ToolName, VcsKind,
};
use crate::ports::{GateVerdict, PortError, Shell};

/// The generation of what `zaf profile init` writes: raised by hand, and only when that changes
/// (the settings, the denies, the pack step). Each stamp records it, and a stamp of another
/// generation, or of none, is stale; a new zaf with the same number leaves profiles current.
pub const GENERATION: u32 = 31;

/// The folder under the state folder that holds the profiles.
pub const PROFILES_DIR: &str = "profiles";
/// The project's own rules, appended to the interface page when present, under the state folder.
pub const PROJECT_RULES: &str = "roles/project.md";
/// The folders every profile carries; `plugins` is Claude's own, filled by the pack install.
pub const PROFILE_DIRS: [&str; 3] = ["projects", "memory", "plugins"];

/// The pack's plugin name when it is installed from a tag.
pub const PACK_PLUGIN: &str = "teams";
/// The marketplace the pack is published in, by its own name.
pub const PACK_MARKETPLACE: &str = "ways";
/// Where the marketplace is, as `claude plugin marketplace add` takes it.
pub const MARKETPLACE_SOURCE: &str = "ProgrammingCheetah/ways";
/// Where Claude records a profile's installed plugins, under the profile's home.
pub const INSTALLED_PLUGINS_FILE: &str = "plugins/installed_plugins.json";
/// The marketplace file at the project root, which names the marketplace and lists the pack.
pub const MARKETPLACE_FILE: &str = ".claude-plugin/marketplace.json";
/// The variable that points Claude Code at a profile instead of the host's home.
pub const CONFIG_DIR_VAR: &str = "CLAUDE_CONFIG_DIR";
/// The record, under a profile's `plugins/`, of the version installed from the marketplace,
/// so a rerun with the same tag installs nothing.
pub const INSTALLED_TAG_FILE: &str = ".zaf-pack-tag";
/// A plugin's own manifest, under its source folder.
const PLUGIN_FILE: &str = ".claude-plugin/plugin.json";
/// What [`installed_version`] says of an installed plugin that records no version.
pub const UNKNOWN_VERSION: &str = "unknown";
/// The file a Claude home keeps its login in.
pub const CREDENTIALS_FILE: &str = ".credentials.json";
/// The Claude home's folder under the user's home.
const CLAUDE_HOME_DIR: &str = ".claude";

const LEAN_SETTINGS: &str = include_str!("../../../assets/profiles/lean/settings.json");
const BUILD_SETTINGS: &str = include_str!("../../../assets/profiles/build/settings.json");

/// What happened to one generated file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// The file was not there.
    Created,
    /// The file was there with other bytes.
    Rewritten,
    /// The file was there and is gone.
    Removed,
}

/// One file that was written or removed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Written {
    /// The file, relative to the state folder.
    pub path: PathBuf,
    /// Created or rewritten.
    pub change: Change,
}

/// What `profile init` did.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Report {
    /// The profiles generated, by name.
    pub profiles: Vec<String>,
    /// The files written; empty when every profile was already in place.
    pub written: Vec<Written>,
    /// Profiles roles name that have no generated home (design and review run on their own settings).
    pub skipped: Vec<String>,
    /// The pack installs run, one line each.
    pub installed: Vec<String>,
}

impl Report {
    /// Whether nothing was written and nothing was installed.
    pub fn unchanged(&self) -> bool {
        self.written.is_empty() && self.installed.is_empty()
    }

    /// One line per written file, or one line saying nothing changed.
    pub fn lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .written
            .iter()
            .map(|file| {
                let verb = match file.change {
                    Change::Created => "created",
                    Change::Rewritten => "rewritten",
                    Change::Removed => "removed",
                };
                format!("{verb} {}", file.path.display())
            })
            .collect();
        if self.unchanged() {
            lines.push("nothing changed".to_owned());
        }
        lines.extend(self.installed.iter().cloned());
        lines.extend(
            self.skipped
                .iter()
                .map(|name| format!("skipped {name}: no generated home")),
        );
        lines
    }
}

/// Why profiles could not be generated.
#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    /// A file or folder could not be read or written.
    #[error("{path}: {source}")]
    Io {
        /// The path involved.
        path: PathBuf,
        /// The failure.
        #[source]
        source: io::Error,
    },
    /// A profile's settings template is not a JSON object (a defect of the pack).
    #[error("the {0} settings template is not a JSON object")]
    Template(Profile),
    /// The project's `.mcp.json` cannot be read as a set of MCP servers.
    #[error("{path}: {reason}")]
    McpJson {
        /// The `.mcp.json` file.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
    /// The project's marketplace file cannot name the pack `[pack] path` points at.
    #[error("{path}: {reason}")]
    Marketplace {
        /// The marketplace file.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
    /// Whether zaf has a login of its own could not be told.
    #[error("zaf's login: {0}")]
    Login(#[source] PortError),
    /// A `claude plugin` or `claude mcp` command failed.
    #[error("`{line}` failed: {output}")]
    Install {
        /// The command line run.
        line: String,
        /// What it said.
        output: String,
    },
    /// The marketplace's pack installed at another version than `[pack] tag` asks for.
    #[error("pack {plugin} is {installed}, manifest asks {tag}")]
    PackVersion {
        /// The plugin's name.
        plugin: String,
        /// The version installed.
        installed: String,
        /// The tag as the manifest spells it.
        tag: String,
    },
}

impl ProfileError {
    /// Whether the state refused (a version the manifest does not ask for), not a failed backend.
    pub fn is_refusal(&self) -> bool {
        matches!(self, Self::PackVersion { .. })
    }
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> ProfileError {
    let path = path.to_owned();
    move |source| ProfileError::Io { path, source }
}

/// Whether zaf has a login of its own, which [`init`] takes: with one, a profile links no
/// login of the Claude home.
pub fn zaf_has_login(composition: &Composition) -> Result<bool, ProfileError> {
    login::status(composition)
        .map(|login| login.is_some())
        .map_err(ProfileError::Login)
}

/// Generates every profile the manifest's roles name under `<state_dir>/profiles/`.
///
/// `root` is the project root, which `[pack] path` is relative to and which is added as the
/// marketplace; `shell` runs the `claude plugin` commands that register the pack and the
/// `claude mcp` commands that register zaf's MCP server, nothing else. Without a `zaf_login` (see [`zaf_has_login`]) each profile's login is linked to
/// the Claude home's, see [`link_credentials`]; with one, no link is made and an existing one is
/// removed.
pub fn init(
    root: &Path,
    state_dir: &Path,
    manifest: &Manifest,
    shell: &dyn Shell,
    zaf_login: bool,
) -> Result<Report, ProfileError> {
    let claude_home = claude_home();
    init_for(
        root,
        state_dir,
        manifest,
        shell,
        claude_home.as_deref(),
        zaf_login,
    )
}

/// [`init_for`] with no zaf login.
#[cfg(test)]
pub(super) fn init_with(
    root: &Path,
    state_dir: &Path,
    manifest: &Manifest,
    shell: &dyn Shell,
    claude_home: Option<&Path>,
) -> Result<Report, ProfileError> {
    init_for(root, state_dir, manifest, shell, claude_home, false)
}

/// [`init`] against a given Claude home; `None`, when there is none, links nothing.
pub(super) fn init_for(
    root: &Path,
    state_dir: &Path,
    manifest: &Manifest,
    shell: &dyn Shell,
    claude_home: Option<&Path>,
    zaf_login: bool,
) -> Result<Report, ProfileError> {
    let mut report = Report::default();
    let project = read_project_rules(state_dir)?;
    let project_servers = project_mcp_servers(root)?;
    let zaf_home = zaf_home();
    let pack_ref = match &manifest.pack {
        Some(pack) => pack_ref(root, pack)?,
        None => None,
    };
    for profile in named(manifest) {
        let Some(template) = template_for(profile) else {
            report.skipped.push(profile.to_string());
            continue;
        };
        let home = home(state_dir, profile);
        for dir in PROFILE_DIRS {
            let dir = home.join(dir);
            fs::create_dir_all(&dir).map_err(io_error(&dir))?;
        }
        // Before the pack: `claude plugin` runs inside this profile, under its login.
        let link = home.join(CREDENTIALS_FILE);
        let change = if zaf_login {
            unlink_credentials(&home)
                .map_err(io_error(&link))?
                .then_some(Change::Removed)
        } else if let Some(claude_home) = claude_home {
            link_credentials(&home, claude_home)
                .map_err(io_error(&link))?
                .then_some(Change::Created)
        } else {
            None
        };
        if let Some(change) = change {
            report.written.push(Written {
                path: relative(state_dir, &link),
                change,
            });
        }
        let pack = pack_ref.as_ref().filter(|_| carries_pack(profile));
        let boundary = Boundary {
            root,
            state_dir,
            zaf_home: zaf_home.as_deref(),
        };
        let settings = settings_for(
            profile,
            template,
            manifest,
            boundary,
            pack,
            &project_servers,
        )?;
        let claude_md = claude_md(project.as_deref());
        let files = [("settings.json", settings), ("CLAUDE.md", claude_md)];
        // Before the pack: a failed install must never leave the profile without its denies.
        for (name, bytes) in &files {
            record(state_dir, &home.join(name), bytes, &mut report)?;
        }
        if let (Some(pack_section), Some(pack)) = (&manifest.pack, pack) {
            register(
                root,
                state_dir,
                &home,
                pack_section,
                pack,
                shell,
                &mut report,
            )?;
            // After the pack: an install may touch the settings, and the generated bytes must win.
            for (name, bytes) in &files {
                record(state_dir, &home.join(name), bytes, &mut report)?;
            }
        }
        // Every profile, pack or not: the server every instance loads. Before the stamp, so a
        // failed registration leaves no fresh stamp.
        match mcp::register_mcp(shell, &home)? {
            mcp::Registered::Already => {}
            mcp::Registered::Added | mcp::Registered::Replaced => {
                report.installed.push(format!(
                    "registered zaf's MCP in {}",
                    relative(state_dir, &home).display()
                ));
            }
        }
        // `[profiles] home = "own"`: the HOME the runner gives the instance. Before the stamp, so
        // a failed build leaves no fresh stamp. The user's home is the Claude home's parent, as
        // `claude_home` makes it.
        own_home::build(
            state_dir,
            profile,
            manifest,
            shell,
            claude_home.and_then(Path::parent),
            &mut report,
        )?;
        // Last: a profile whose generation failed above keeps no stamp, or its old one.
        let stamp = stamp::bytes(manifest, project.as_deref(), boundary);
        record(state_dir, &home.join(STAMP_FILE), &stamp, &mut report)?;
        report.profiles.push(profile.to_string());
    }
    Ok(report)
}

/// The profiles the manifest's roles name, sorted, each once.
pub fn named(manifest: &Manifest) -> Vec<Profile> {
    let mut named: Vec<Profile> = manifest.roles.values().map(|role| role.profile).collect();
    named.sort();
    named.dedup();
    named
}

/// The profiles the manifest's roles name that `init` generates a home for.
pub fn generated(manifest: &Manifest) -> Vec<Profile> {
    named(manifest)
        .into_iter()
        .filter(|profile| template_for(*profile).is_some())
        .collect()
}

/// A profile's home: `<state_dir>/profiles/<name>`, what `CLAUDE_CONFIG_DIR` points at.
pub fn home(state_dir: &Path, profile: Profile) -> PathBuf {
    state_dir.join(PROFILES_DIR).join(profile.to_string())
}

/// The host's Claude home, `$HOME/.claude`; `None` without a usable `HOME`.
pub fn claude_home() -> Option<PathBuf> {
    claude_home_under(env::var_os(HOME_VAR))
}

/// The Claude home under `home`, which must be absolute: a symlink holding a relative path
/// would resolve against the profile's folder and point somewhere else.
fn claude_home_under(home: Option<OsString>) -> Option<PathBuf> {
    let home = PathBuf::from(home?);
    home.is_absolute().then(|| home.join(CLAUDE_HOME_DIR))
}

/// Makes the `.credentials.json` of the profile at `home` a symlink to the one in
/// `claude_home`, and says whether it made the link.
///
/// Makes nothing when the Claude home holds no such file, and never replaces what is already
/// at the profile's path, be it a file or a link.
pub fn link_credentials(home: &Path, claude_home: &Path) -> io::Result<bool> {
    let source = claude_home.join(CREDENTIALS_FILE);
    if !source.is_file() {
        return Ok(false);
    }
    match symlink(&source, home.join(CREDENTIALS_FILE)) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

/// Removes the `.credentials.json` of the profile at `home` when it is a symlink, wherever it
/// leads, and says whether it did. A file there is left alone, as is the link's target.
fn unlink_credentials(home: &Path) -> io::Result<bool> {
    let link = home.join(CREDENTIALS_FILE);
    match fs::symlink_metadata(&link) {
        Ok(found) if found.is_symlink() => fs::remove_file(&link).map(|()| true),
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Whether the symlink at `link` leads to the credentials file of `claude_home`.
///
/// By its written target, so a link survives the Claude home being logged out, or by where
/// both resolve, so a link through another spelling of the path still counts.
pub fn links_to_claude_home(link: &Path, claude_home: &Path) -> bool {
    let source = claude_home.join(CREDENTIALS_FILE);
    fs::read_link(link).is_ok_and(|target| target == source)
        || matches!(
            (fs::canonicalize(link), fs::canonicalize(&source)),
            (Ok(resolved), Ok(wanted)) if resolved == wanted
        )
}

/// Whether the profile carries the pack: every generated one but `lean`, which runs plugin-free.
pub fn carries_pack(profile: Profile) -> bool {
    !matches!(profile, Profile::Lean)
}

/// Writes one generated file when its bytes differ and records it.
fn record(
    state_dir: &Path,
    path: &Path,
    bytes: &[u8],
    report: &mut Report,
) -> Result<(), ProfileError> {
    if let Some(change) = write_if_different(path, bytes)? {
        report.written.push(Written {
            path: relative(state_dir, path),
            change,
        });
    }
    Ok(())
}

fn relative(state_dir: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(state_dir).unwrap_or(path).to_owned()
}

/// A pack as Claude names it: `<plugin>@<marketplace>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRef {
    /// The plugin's name.
    pub plugin: String,
    /// The marketplace's name.
    pub marketplace: String,
}

impl fmt::Display for PackRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}@{}", self.plugin, self.marketplace)
    }
}

/// The pack a manifest's `[pack]` names, as Claude knows it; `None` when it names no source.
///
/// A `path` is looked up in the project root's marketplace file: the marketplace is that
/// file's `name` and the plugin is the entry whose `source` is the path. A `tag` is the
/// pack published as [`PACK_PLUGIN`] in [`PACK_MARKETPLACE`].
pub fn pack_ref(root: &Path, pack: &PackSection) -> Result<Option<PackRef>, ProfileError> {
    if let Some(path) = &pack.path {
        return marketplace_entry(root, path).map(Some);
    }
    Ok(pack.tag.as_ref().map(|_| PackRef {
        plugin: PACK_PLUGIN.to_owned(),
        marketplace: PACK_MARKETPLACE.to_owned(),
    }))
}

/// Reads the project root's marketplace file and finds the plugin whose source is `path`.
fn marketplace_entry(root: &Path, path: &Path) -> Result<PackRef, ProfileError> {
    let file = root.join(MARKETPLACE_FILE);
    let bad = |reason: String| ProfileError::Marketplace {
        path: file.clone(),
        reason,
    };
    let text = fs::read_to_string(&file).map_err(|error| bad(error.to_string()))?;
    let Ok(Value::Object(catalog)) = serde_json::from_str::<Value>(&text) else {
        return Err(bad("not a JSON object".to_owned()));
    };
    let Some(marketplace) = catalog.get("name").and_then(Value::as_str) else {
        return Err(bad("names no marketplace (no `name`)".to_owned()));
    };
    let spelled = path.to_string_lossy();
    let wanted = source_key(&spelled);
    let plugin = catalog
        .get("plugins")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|entry| {
            entry
                .get("source")
                .and_then(Value::as_str)
                .is_some_and(|source| source_key(source) == wanted)
        })
        .and_then(|entry| entry.get("name").and_then(Value::as_str));
    match plugin {
        Some(plugin) => Ok(PackRef {
            plugin: plugin.to_owned(),
            marketplace: marketplace.to_owned(),
        }),
        None => Err(bad(format!(
            "lists no plugin with source {}",
            path.display()
        ))),
    }
}

/// A plugin source path without its leading `./` and trailing `/`, so spellings compare equal.
fn source_key(source: &str) -> &str {
    let source = source.trim();
    source
        .strip_prefix("./")
        .unwrap_or(source)
        .trim_end_matches('/')
}

/// Registers the pack in the profile at `home`, issuing no command for what is already there.
fn register(
    root: &Path,
    state_dir: &Path,
    home: &Path,
    pack: &PackSection,
    pack_ref: &PackRef,
    shell: &dyn Shell,
    report: &mut Report,
) -> Result<(), ProfileError> {
    if pack.path.is_some() {
        let id = pack_ref.to_string();
        if let Some(have) = installed_version(home, &id) {
            let wanted = pack
                .path
                .as_deref()
                .and_then(|path| source_version(root, path));
            return match wanted {
                Some(wanted) if have != UNKNOWN_VERSION && have != wanted => {
                    update(shell, state_dir, home, pack_ref, &wanted, report)
                }
                _ => Ok(()),
            };
        }
        add_marketplace(shell, home, &pack_ref.marketplace, &root.to_string_lossy())?;
        let line = install_line(home, &id);
        return install(shell, state_dir, home, &id, &line, report);
    }
    let Some(tag) = &pack.tag else {
        return Ok(());
    };
    let asked = tag_version(tag);
    let marker = home.join("plugins").join(INSTALLED_TAG_FILE);
    let id = pack_ref.to_string();
    // What is installed is read, never the marker: the marker only records what this ran (D52).
    let before = installed_version(home, &id);
    if before.as_deref() == Some(asked) {
        return Ok(());
    }
    let line = install_line(home, &id);
    let mut reached = false;
    if before.is_some() {
        // Claude Code's install over an installed plugin does nothing: update it instead.
        update(shell, state_dir, home, pack_ref, asked, report)?;
        reached = installed_version(home, &id).as_deref() == Some(asked);
        if !reached {
            let remove = format!("{} {}", plugin_line(home, "uninstall"), single_quote(&id));
            run(shell, &remove)?;
        }
    }
    if !reached {
        add_marketplace(shell, home, &pack_ref.marketplace, MARKETPLACE_SOURCE)?;
        install(shell, state_dir, home, &id, &line, report)?;
    }
    // Claude Code offers no version pin: what is installed is what the profile holds.
    let Some(installed) = installed_version(home, &id) else {
        return Err(ProfileError::Install {
            line,
            output: format!("{id} is not in {INSTALLED_PLUGINS_FILE} after the install"),
        });
    };
    if installed != asked {
        return Err(ProfileError::PackVersion {
            plugin: pack_ref.plugin.clone(),
            installed,
            tag: tag.clone(),
        });
    }
    record(
        state_dir,
        &marker,
        format!("{installed}\n").as_bytes(),
        report,
    )
}

/// The tag of the marketplace's current pack, learned in a scratch profile at `scratch`: adds
/// the marketplace there, installs the pack and reads the version Claude recorded, so no tag
/// is compiled into zaf. The scratch profile is the caller's to remove.
pub fn current_pack_tag(shell: &dyn Shell, scratch: &Path) -> Result<String, ProfileError> {
    add_marketplace(shell, scratch, PACK_MARKETPLACE, MARKETPLACE_SOURCE)?;
    let id = format!("{PACK_PLUGIN}@{PACK_MARKETPLACE}");
    let line = install_line(scratch, &id);
    run(shell, &line)?;
    match installed_version(scratch, &id) {
        Some(version) if version != UNKNOWN_VERSION => Ok(format!("{PACK_PLUGIN}-v{version}")),
        _ => Err(ProfileError::Install {
            line,
            output: format!("{id} has no version in {INSTALLED_PLUGINS_FILE} after the install"),
        }),
    }
}

/// The version a `[pack] tag` names: the tag without a leading `teams-v` or `v`.
fn tag_version(tag: &str) -> &str {
    let tag = tag.trim();
    let release = format!("{PACK_PLUGIN}-v");
    tag.strip_prefix(release.as_str())
        .or_else(|| tag.strip_prefix('v'))
        .unwrap_or(tag)
}

/// Adds the marketplace `name` from `source` to the profile at `home`, unless
/// `claude plugin marketplace list` already shows it.
fn add_marketplace(
    shell: &dyn Shell,
    home: &Path,
    name: &str,
    source: &str,
) -> Result<(), ProfileError> {
    let marketplaces = run(shell, &plugin_line(home, "marketplace list"))?;
    if !lists_marketplace(&marketplaces, name) {
        let add = format!(
            "{} {}",
            plugin_line(home, "marketplace add"),
            single_quote(source)
        );
        run(shell, &add)?;
    }
    Ok(())
}

/// The install step both sources share: runs `line` and reports `spec` installed.
fn install(
    shell: &dyn Shell,
    state_dir: &Path,
    home: &Path,
    spec: &str,
    line: &str,
    report: &mut Report,
) -> Result<(), ProfileError> {
    run(shell, line)?;
    report.installed.push(format!(
        "installed {spec} into {}",
        relative(state_dir, home).display()
    ));
    Ok(())
}

/// The version the pack's own `.claude-plugin/plugin.json` declares, under `root` at `path`;
/// `None` when the file is missing, unreadable or declares none (the pack is not versioned).
fn source_version(root: &Path, path: &Path) -> Option<String> {
    let text = fs::read_to_string(root.join(path).join(PLUGIN_FILE)).ok()?;
    let Value::Object(plugin) = serde_json::from_str::<Value>(&text).ok()? else {
        return None;
    };
    let version = plugin.get("version")?.as_str()?.trim();
    (!version.is_empty()).then(|| version.to_owned())
}

/// Brings the pack in the profile at `home` to the version the source holds: refreshes the
/// marketplace, then updates the plugin, so the profile holds `wanted`.
fn update(
    shell: &dyn Shell,
    state_dir: &Path,
    home: &Path,
    pack_ref: &PackRef,
    wanted: &str,
    report: &mut Report,
) -> Result<(), ProfileError> {
    let marketplace = format!(
        "{} {}",
        plugin_line(home, "marketplace update"),
        single_quote(&pack_ref.marketplace)
    );
    run(shell, &marketplace)?;
    let id = pack_ref.to_string();
    let line = format!("{} {}", plugin_line(home, "update"), single_quote(&id));
    run(shell, &line)?;
    report.installed.push(format!(
        "updated {id} to {wanted} in {}",
        relative(state_dir, home).display()
    ));
    Ok(())
}

/// Runs one line through the shell; its output when it passes, an error naming it when not.
fn run(shell: &dyn Shell, line: &str) -> Result<String, ProfileError> {
    let ran = shell
        .run(&CommandLine::from(line.to_owned()))
        .map_err(|error| ProfileError::Install {
            line: line.to_owned(),
            output: error.to_string(),
        })?;
    if ran.verdict != GateVerdict::Passed {
        return Err(ProfileError::Install {
            line: line.to_owned(),
            output: ran.output.trim().to_owned(),
        });
    }
    Ok(ran.output)
}

/// `claude plugin <subcommand>` run against the profile at `home`, without its arguments.
fn plugin_line(home: &Path, subcommand: &str) -> String {
    format!(
        "{CONFIG_DIR_VAR}={} claude plugin {subcommand}",
        single_quote(&home.to_string_lossy()),
    )
}

/// `claude plugin install <spec>` into the profile at `home`, from a marketplace the profile
/// already has (the spec's `@<marketplace>` names it).
fn install_line(home: &Path, spec: &str) -> String {
    format!("{} {}", plugin_line(home, "install"), single_quote(spec))
}

/// Wraps text in single quotes for a POSIX shell.
fn single_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The version a profile at `home` has installed for `id` (`plugin@marketplace`), from its
/// `plugins/installed_plugins.json`: `unknown` when installed with no version, `None` when the
/// file is missing or unreadable or does not list `id` (the pack is not installed).
///
/// The one reader of the installed version: `profile init` and `zaf doctor` both ask it.
/// Its interface: `profile::installed_version(home, id) -> Option<String>`.
pub fn installed_version(home: &Path, id: &str) -> Option<String> {
    let text = fs::read_to_string(home.join(INSTALLED_PLUGINS_FILE)).ok()?;
    let installed: Value = serde_json::from_str(&text).ok()?;
    let entries = installed.get("plugins")?.get(id)?.as_array()?;
    if entries.is_empty() {
        return None;
    }
    let version = entries
        .iter()
        .find_map(|entry| entry.get("version")?.as_str())
        .map(str::trim)
        .filter(|version| !version.is_empty());
    Some(version.unwrap_or(UNKNOWN_VERSION).to_owned())
}

/// The folder a profile at `home` has `id` (`plugin@marketplace`) installed in, its `installPath`
/// in `plugins/installed_plugins.json`; `None` when the file is missing or unreadable, `id` is not
/// listed or no entry names an absolute path.
pub fn installed_path(home: &Path, id: &str) -> Option<PathBuf> {
    let text = fs::read_to_string(home.join(INSTALLED_PLUGINS_FILE)).ok()?;
    let installed: Value = serde_json::from_str(&text).ok()?;
    installed
        .get("plugins")?
        .get(id)?
        .as_array()?
        .iter()
        .filter_map(|entry| entry.get("installPath")?.as_str())
        .map(PathBuf::from)
        .find(|path| path.is_absolute())
}

/// Whether `claude plugin marketplace list` shows a marketplace called `name`.
fn lists_marketplace(listing: &str, name: &str) -> bool {
    listing
        .lines()
        .any(|line| line.split_whitespace().any(|word| bare(word) == name))
}

/// A word without the quotes, commas and brackets a listing wraps it in.
fn bare(word: &str) -> &str {
    word.trim_matches(|ch: char| matches!(ch, '"' | '\'' | ',' | '(' | ')' | '[' | ']' | '`'))
}

fn template_for(profile: Profile) -> Option<&'static str> {
    match profile {
        Profile::Lean => Some(LEAN_SETTINGS),
        Profile::Build => Some(BUILD_SETTINGS),
        Profile::Design | Profile::Review => None,
    }
}

fn read_project_rules(state_dir: &Path) -> Result<Option<String>, ProfileError> {
    let path = state_dir.join(PROJECT_RULES);
    match fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error(&path)(error)),
    }
}

/// The interface page, then the project's rules after one blank line.
fn claude_md(project: Option<&str>) -> Vec<u8> {
    let mut text = INTERFACE_PAGE.trim_end().to_owned();
    text.push('\n');
    if let Some(project) = project.map(str::trim).filter(|rules| !rules.is_empty()) {
        text.push('\n');
        text.push_str(project);
        text.push('\n');
    }
    text.into_bytes()
}

/// The one tool rule the pack itself adds: zaf's MCP tools, through which every role runs its
/// verbs (D13).
pub(crate) const ZAF_ALLOW: &str = "mcp__zaf__*";

/// The rules that deny a profile `zaf` in Bash, bare and with arguments: its verbs are MCP tools
/// there. The Engineer's own settings keep Bash `zaf` (D14). A deny beats an allow, and
/// `settings_for` drops an allow that is also a deny, so `Bash(zaf *)` never stays in `allow`,
/// even when a template brings it back.
pub(crate) const ZAF_DENY: [&str; 2] = ["Bash(zaf)", "Bash(zaf *)"];

/// The read-only shell basics every profile allows, one `Bash(<word> *)` rule each, so a
/// programmer never stops on a listing, a loop or a search. `sh -c` is not here: a shell
/// run from a string can write. Neither are `env`, `find`, `sed` and `awk`: `env <cmd>` runs
/// anything, `find -exec`/`-delete` and `sed -i` write, and `awk` can call `system()`. Nor is
/// `printenv`, which prints the environment's secrets ([`SECRET_WORDS`]).
pub const READ_ONLY: [&str; 21] = [
    "ls", "cat", "head", "tail", "wc", "diff", "rg", "grep", "fd", "pwd", "echo", "printf", "for",
    "while", "test", "sort", "uniq", "cut", "stat", "du", "which",
];

/// The words that print the environment or reach the forge with its token, denied bare and with
/// arguments in every profile (0.6.1 D11): `printenv`, `env` and `set` print every variable, and
/// `gh` acts with the token it finds.
pub const SECRET_WORDS: [&str; 4] = ["printenv", "gh", "env", "set"];

/// The deny rules of `echo` printing a variable: right after the word, and after other words.
const ECHO_VARIABLE: [&str; 2] = ["Bash(echo $*)", "Bash(echo *$*)"];

/// The state folder's folders an instance may neither read nor write (0.6.1 D11): the board and
/// the forge on disk, the phase records and the profiles; and (0.6.2 D16) the rulings cache and
/// the standing-brief overrides, which zaf reads itself and writes into a run folder. The
/// workspaces are not among them, since the instances work there, and neither is the whole of
/// `runs/`, where an instance reads its own pack (ruling on #1505).
const STATE_DENIED_DIRS: [&str; 6] = [
    "board",
    "forge",
    PHASES_DIR,
    PROFILES_DIR,
    "cache",
    ROLES_DIR,
];

/// The records zaf keeps in a run folder and later acts on, which an instance may not write: a
/// forged one would make zaf signal a process it did not make (ruling on #1505). `groups` and
/// `stopped` are 0.6.1 D14's; `batch`, the Bookkeeper's question numbers, is 0.6.2 D16's;
/// `vocabulary-refused`, which holds a release's planning, is 0.6.3 D9's.
const RUN_RECORDS: [&str; 6] = [
    "groups",
    "stopped",
    "batch",
    vocabulary_refused::FILE,
    HOLDER_FILE,
    LAUNCH_FILE,
];

/// The folder under the zaf home that holds the machine's login, which no profile may read
/// (0.6.3 E10, D58).
const LOGIN_DIR: &str = "login";

/// The state folder's files an instance may not write: the Bookkeeper's resume record (0.6.3
/// D10), which only the Engineer's word makes.
const STATE_RECORDS: [&str; 1] = [RESUMED_FILE];

/// The words no Bash line of a profile may name (0.6.3 E10, D58): the login's token file, however
/// the zaf home before it is spelled, and the variable that carries the token.
const LOGIN_WORDS: [&str; 2] = ["login/token", "CLAUDE_CODE_OAUTH_TOKEN"];

/// The file tools a read deny names, and the one an edit or a write deny names: Claude Code reads
/// no `Write(...)` rule as a file rule, and an `Edit(...)` rule covers every file-editing tool
/// (0.6.3 D21).
const READ_TOOLS: [&str; 1] = ["Read"];
const WRITE_TOOLS: [&str; 1] = ["Edit"];

/// A path as a file rule names it: absolute, with the extra leading `/` Claude Code reads as
/// "from the file system's root" (`//abs/path`).
fn rule_path(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    format!("/{}", path.display())
}

/// One rule per tool over `pattern`, a path as [`rule_path`] spells it or a glob.
fn file_rules(tools: &[&str], pattern: &str) -> impl Iterator<Item = String> {
    tools.iter().map(move |tool| format!("{tool}({pattern})"))
}

/// The deny rules every generated profile carries whatever the manifest says (0.6.1 D11):
///
/// - the secret words ([`SECRET_WORDS`]) bare and with arguments, `echo` of a variable, and every
///   read of the credentials file, by any tool or in any Bash line naming it;
/// - reads of the login folder under the zaf home ([`LOGIN_DIR`]), when there is a zaf home, and
///   every Bash line naming one of [`LOGIN_WORDS`];
/// - edits and writes of the profiles, the manifest files under `root` and any `.git/config`;
/// - reads and writes of the state folder's named paths under `state_dir` (the folders of
///   [`STATE_DENIED_DIRS`], the cache and the role briefs among them, and the broker's socket) and of every run's launch record, which holds
///   its key, and writes of the records zaf acts on ([`STATE_RECORDS`], [`RUN_RECORDS`]);
/// - edits of the briefs folder under `state_dir` ([`BRIEFS_DIR`]) and every Bash line naming it,
///   while the read tool still reads it (0.6.5 D19).
///
/// Every path comes from `boundary`, so a moved state folder or zaf home moves its rules. A Bash
/// rule naming a path is a text match on that spelling only: these rules guard the tools a
/// model calls, and the container is the boundary (D11).
fn boundary_rules(boundary: Boundary<'_>) -> Vec<String> {
    let Boundary {
        root,
        state_dir,
        zaf_home,
    } = boundary;
    let mut rules: Vec<String> = Vec::new();
    for word in SECRET_WORDS {
        rules.push(format!("Bash({word})"));
        rules.push(format!("Bash({word} *)"));
    }
    rules.extend(ECHO_VARIABLE.iter().map(|rule| (*rule).to_owned()));
    let credentials = format!("{CLAUDE_HOME_DIR}/{CREDENTIALS_FILE}");
    for pattern in [
        format!("**/{CREDENTIALS_FILE}"),
        format!("//**/{CREDENTIALS_FILE}"),
        format!("~/{credentials}"),
    ] {
        rules.extend(file_rules(&READ_TOOLS, &pattern));
    }
    rules.push(format!("Bash(*{CREDENTIALS_FILE}*)"));
    if let Some(zaf_home) = zaf_home {
        let login = rule_path(&zaf_home.join(LOGIN_DIR));
        rules.extend(file_rules(&READ_TOOLS, &format!("{login}/**")));
    }
    rules.extend(LOGIN_WORDS.iter().map(|word| format!("Bash(*{word}*)")));
    for pattern in ["**/.git/config", "//**/.git/config"] {
        rules.extend(file_rules(&WRITE_TOOLS, pattern));
    }
    for file in [ROOT_FILE, FOLDER_FILE, LOCAL_FILE, LEGACY_FILE] {
        rules.extend(file_rules(&WRITE_TOOLS, &rule_path(&root.join(file))));
    }
    let both: Vec<&str> = READ_TOOLS.iter().chain(&WRITE_TOOLS).copied().collect();
    for dir in STATE_DENIED_DIRS {
        let path = rule_path(&state_dir.join(dir));
        rules.extend(file_rules(&both, &format!("{path}/**")));
        rules.push(format!("Bash(*{}*)", &path[1..]));
    }
    // Read-only, not hidden: an instance reads its brief with the read tool (0.6.5 D19).
    let briefs = rule_path(&state_dir.join(BRIEFS_DIR));
    rules.extend(file_rules(&WRITE_TOOLS, &format!("{briefs}/**")));
    rules.push(format!("Bash(*{}*)", &briefs[1..]));
    let socket = rule_path(&socket_in(state_dir));
    rules.extend(file_rules(&both, &socket));
    rules.push(format!("Bash(*{}*)", &socket[1..]));
    let runs = rule_path(&state_dir.join(RUNS_DIR));
    let launch = format!("{runs}/*/{LAUNCH_RECORD}");
    rules.extend(file_rules(&both, &launch));
    rules.push(format!("Bash(*{}*)", &launch[1..]));
    for record in STATE_RECORDS {
        let record = rule_path(&state_dir.join(record));
        rules.extend(file_rules(&WRITE_TOOLS, &record));
        rules.push(format!("Bash(*{}*)", &record[1..]));
    }
    for record in RUN_RECORDS {
        let record = format!("{runs}/*/{record}");
        rules.extend(file_rules(&WRITE_TOOLS, &record));
        rules.push(format!("Bash(*{}*)", &record[1..]));
    }
    rules
}

/// The `git` read verbs a colocated repo (a manifest that requires `jj`) allows besides `jj`.
/// A writing verb (`push`, `commit`, `checkout`, `reset`, ...) is never in this list.
///
/// `log`, `show` and `diff` stay although each takes `--output=<file>`, which writes a file;
/// [`GIT_DENY`] closes that and the global options that move git elsewhere. Why a deny rule can
/// be trusted to do it, from Claude Code's permissions page (code.claude.com/docs/en/permissions):
///
/// - Its "Wildcard patterns" section says a `*` can go anywhere in a rule, at the start, in the
///   middle or at the end, and its own example `Bash(git log * main)` matches
///   `git log --output=<file> main`. So `Bash(git * --output*)` matches the flag after any verb,
///   in `--output=x` and in `--output x`. The same section says a trailing ` *` also matches the
///   bare command, so `Bash(git status *)` allows a plain `git status`.
/// - Its "Bash rule" section says a deny rule matches past any leading variable assignment,
///   while an allow rule does not match past an assignment it does not know. So
///   `GIT_CONFIG_COUNT=1 git log` is not allowed, and `FOO=1 git log --output=x` is denied.
/// - A deny rule beats an allow rule, so each allow rule here can stay the plain
///   `Bash(git <verb> *)`.
///
/// git refuses an abbreviated `--outp=x` on log, show and diff (git 2.56: "unrecognized
/// argument"), so the full spelling is the only one to deny. An allow rule needs the verb right
/// after `git`, so `git -C /tmp status` and `git --git-dir=x log` are not allowed to begin with;
/// [`GIT_DENY`] names them anyway, so the profile does not rest on that alone.
pub const GIT_READ_ONLY: [&str; 5] = ["log", "show", "diff", "status", "blame"];

/// The deny rules a colocated profile carries with [`GIT_READ_ONLY`]: the flag that writes a
/// file, and each global option of git(1) that changes where git reads or what it runs,
/// matched as a prefix so `--git-dir=x` and `--git-dir x` both fall under it.
const GIT_DENY: [&str; 7] = [
    "Bash(git * --output*)",
    "Bash(git -C *)",
    "Bash(git -c *)",
    "Bash(git --git-dir*)",
    "Bash(git --work-tree*)",
    "Bash(git --exec-path*)",
    "Bash(git --config-env*)",
];

/// The `git` verbs a git project's models may run, each one an exact rule: git's read verbs and
/// nothing else (the Engineer's ruling on #521, 2026-11-19, amending Q6: `add`, `commit` and
/// `restore` are not here, commits go through the `commit.git` action, as jj's go through
/// `commit`). `push`, merges, fetches, checkouts and worktree commands are not here either: the
/// actions do them. Never `Bash(git *)`. The same [`GIT_DENY`] rules close `--output` and the
/// global options on every one of these; a deny rule beats an allow rule.
///
/// The spike on #479 (`docs/git-lane-spike.md`) found no further hole open: an env prefix
/// (`GIT_CONFIG_COUNT=1 git log`) is matched by a deny rule and not by an allow rule, and
/// `.git/config` and `.git/hooks/` are protected paths that prompt under `acceptEdits`. So it
/// proposed no further rule for either, only for the case a real run shows the hole open.
pub const GIT_PROJECT_VERBS: [&str; 6] = ["status", "diff", "log", "show", "blame", "rev-parse"];

/// Whether the manifest's `[vcs]` is `git`: a git project, whose models get
/// [`GIT_PROJECT_VERBS`] and never a wildcard `git` rule.
fn is_git_project(manifest: &Manifest) -> bool {
    manifest
        .vcs
        .as_ref()
        .is_some_and(|vcs| vcs.kind == VcsKind::Git)
}

/// The tool whose requirement makes the repo colocated, so `git` reads are allowed.
const COLOCATED_TOOL: &str = "jj";

/// Whether the manifest requires the colocated tool, so `git` reads are allowed.
fn is_colocated(manifest: &Manifest) -> bool {
    manifest
        .requires
        .contains_key(&ToolName::from(COLOCATED_TOOL))
}

/// The fixed read-only allow rules: the shell basics, and the `git` read verbs when the
/// manifest requires `jj`.
fn read_only_rules(manifest: &Manifest) -> Vec<String> {
    let mut rules: Vec<String> = READ_ONLY
        .iter()
        .map(|word| format!("Bash({word} *)"))
        .collect();
    if is_git_project(manifest) {
        rules.extend(
            GIT_PROJECT_VERBS
                .iter()
                .map(|verb| format!("Bash(git {verb} *)")),
        );
    } else if is_colocated(manifest) {
        rules.extend(
            GIT_READ_ONLY
                .iter()
                .map(|verb| format!("Bash(git {verb} *)")),
        );
    }
    rules
}

/// Where the project's own files and the machine's zaf home lie, which a profile's [`boundary_rules`] are drawn round.
#[derive(Debug, Clone, Copy)]
struct Boundary<'a> {
    /// The project root, which holds the manifest files.
    root: &'a Path,
    /// The state folder, as `Composition::state_dir()` gives it.
    state_dir: &'a Path,
    /// The zaf home, which holds the login folder; `None` when the machine has none.
    zaf_home: Option<&'a Path>,
}

/// The template with the manifest's parts merged in: `zaf` and the exact gate lines as allows
/// (so the pack names no tool of its own), the fixed read-only rules ([`READ_ONLY`], and
/// [`GIT_READ_ONLY`] in a colocated repo), and no `Bash(<word> *)` rule drawn from a gate line's
/// words or from `[requires]`: `cargo`, `make`, `uv`, `npm` and any interpreter each run any
/// code, so an instance runs tests through `zaf test` and `zaf check` (0.6.1 D11, QA C15). The
/// forbidden commands as denies, the model and effort of the roles using the profile, the
/// pack enabled when the profile carries it, and every MCP server but zaf's own switched off:
/// the Claude.ai connectors and each of the project's `.mcp.json` servers (`project_servers`,
/// sorted). The template's `defaultMode` stays.
///
/// The allow list with no word rule is the plan's `word-star.gone`, which doctor's profile-gap
/// check waits for.
fn settings_for(
    profile: Profile,
    template: &str,
    manifest: &Manifest,
    boundary: Boundary<'_>,
    pack: Option<&PackRef>,
    project_servers: &[String],
) -> Result<Vec<u8>, ProfileError> {
    let Ok(Value::Object(mut settings)) = serde_json::from_str::<Value>(template) else {
        return Err(ProfileError::Template(profile));
    };
    let deny = deny_rules(manifest, boundary);
    let permissions = settings
        .entry("permissions")
        .or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(permissions) = permissions else {
        return Err(ProfileError::Template(profile));
    };
    let mut allow: Vec<String> = match permissions.get("allow") {
        Some(Value::Array(rules)) => rules
            .iter()
            .filter_map(|rule| rule.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    };
    allow.push(ZAF_ALLOW.to_owned());
    allow.extend(gate_commands(manifest).into_iter().map(allow_rule));
    allow.extend(read_only_rules(manifest));
    let mut seen = Vec::new();
    allow.retain(|rule| {
        let fresh = !seen.contains(rule) && !deny.contains(rule);
        seen.push(rule.clone());
        fresh
    });
    permissions.insert("allow".to_owned(), json!(allow));
    permissions.insert("deny".to_owned(), json!(deny));
    if let Some(role) = lead_role(profile, manifest) {
        settings.insert("model".to_owned(), json!(role.model.as_ref() as &str));
        settings.insert("effortLevel".to_owned(), json!(effort_level(role.effort)));
    }
    settings.insert("disableClaudeAiConnectors".to_owned(), json!(true));
    settings.insert("disabledMcpjsonServers".to_owned(), json!(project_servers));
    if let Some(pack) = pack {
        settings.insert(
            "enabledPlugins".to_owned(),
            json!({ pack.to_string(): true }),
        );
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(settings))
        .map_err(|_| ProfileError::Template(profile))?;
    text.push('\n');
    Ok(text.into_bytes())
}

/// The names under `mcpServers` in the project root's `.mcp.json`, sorted; none when the file is
/// absent. A file that cannot be read or parsed is an error naming it, so a profile never loads
/// a project server by accident. A server named `zaf` is listed like any other: the profile's
/// own user-scope `zaf` is the one it loads.
pub(crate) fn project_mcp_servers(root: &Path) -> Result<Vec<String>, ProfileError> {
    let path = root.join(".mcp.json");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(ProfileError::Io { path, source }),
    };
    let bad = |reason: String| ProfileError::McpJson {
        path: path.clone(),
        reason,
    };
    let value: Value =
        serde_json::from_str(&text).map_err(|error| bad(format!("not valid JSON: {error}")))?;
    let Value::Object(top) = value else {
        return Err(bad("not a JSON object".to_owned()));
    };
    let mut names: Vec<String> = match top.get("mcpServers") {
        None => Vec::new(),
        Some(Value::Object(servers)) => servers.keys().cloned().collect(),
        Some(_) => return Err(bad("`mcpServers` is not an object".to_owned())),
    };
    names.sort();
    Ok(names)
}

/// The role whose model and effort the profile carries: the first by name among the
/// roles that use it (the spawner still passes each role's own model and effort).
fn lead_role(profile: Profile, manifest: &Manifest) -> Option<&RoleSection> {
    // A Bookkeeper no file writes leads no profile: its pack default is first by name, and would
    // move the build profile's model for every project that never named the role.
    let unwritten = manifest.provenance("roles.bookkeeper.model") == Provenance::Default;
    manifest
        .roles
        .iter()
        .filter(|(name, _)| !(unwritten && AsRef::<str>::as_ref(*name) == BOOKKEEPER_ROLE))
        .map(|(_, role)| role)
        .find(|role| role.profile == profile)
}

/// `effortLevel` takes no `max`: the highest value it holds is `xhigh`.
fn effort_level(effort: Effort) -> String {
    match effort {
        Effort::Max => Effort::Xhigh.to_string(),
        other => other.to_string(),
    }
}

fn gate_commands(manifest: &Manifest) -> Vec<&CommandLine> {
    manifest
        .gate
        .iter()
        .flat_map(|gate| [Some(&gate.full), gate.light.as_ref(), gate.tests.as_ref()])
        .flatten()
        .collect()
}

/// `{placeholders}` match anything.
fn allow_rule(command: &CommandLine) -> String {
    let mut pattern = String::new();
    let mut in_placeholder = false;
    for character in command.as_ref().trim().chars() {
        match character {
            '{' if !in_placeholder => {
                in_placeholder = true;
                pattern.push('*');
            }
            '}' if in_placeholder => in_placeholder = false,
            _ if in_placeholder => {}
            other => pattern.push(other),
        }
    }
    format!("Bash({pattern})")
}

/// Words that run no tool of their own: the directory and environment words and shell builtins.
const NO_TOOL: [&str; 24] = [
    "cd", "env", "export", "set", "unset", "source", ".", "exit", "true", "false", "test", "[",
    "[[", "echo", "printf", "pwd", "eval", "exec", "read", "return", "shift", "trap", "umask",
    "builtin",
];

/// Shells and wrapper tools that run whatever follows them. A bare `Bash(<one of these> *)`
/// rule would let a programmer run anything, so a segment starting with one gets no tool rule:
/// only [`allow_rule`]'s exact line covers it.
const SHELL_OR_WRAPPER: [&str; 12] = [
    "sh", "bash", "zsh", "dash", "env", "xargs", "nohup", "timeout", "time", "nice", "sudo", "doas",
];

/// Whether `tool`, by its file name (`/bin/sh` is `sh`), is a shell or wrapper tool.
fn is_shell_or_wrapper(tool: &str) -> bool {
    let name = tool.rsplit('/').next().unwrap_or(tool);
    SHELL_OR_WRAPPER.contains(&name)
}

/// One `Bash(<tool> *)` pattern per tool the command invokes, in order of appearance: the first
/// word of each segment split on `&&`, `||`, `;` and `|` (`NAME=value` words aside). Only
/// [`allowed_tools`] reads it, to deny each tool's hatches; it is never an allow (0.6.1 D11). A
/// segment that starts with a shell or wrapper tool ([`SHELL_OR_WRAPPER`]) yields none.
fn tool_rules(command: &CommandLine) -> Vec<String> {
    command
        .as_ref()
        .split(['&', '|', ';', '\n'])
        .filter_map(|segment| {
            let tool = segment
                .split_whitespace()
                .find(|word| !word.contains('='))?;
            let named = !tool.starts_with(['{', '$', '(', '"', '\'']);
            (named && !NO_TOOL.contains(&tool) && !is_shell_or_wrapper(tool)).then_some(tool)
        })
        .map(|tool| format!("Bash({tool} *)"))
        .collect()
}

/// Where flags may stand in a `zaf do <name>` line: before `do`, after it, both or neither.
/// Every other forbidden entry gets the same forms between its tool and its subcommand.
/// A permission pattern's `*` matches any text, spaces included, so `-*` is a flag and whatever
/// it takes (`--tier machine`, `--tier=machine`, `--json`).
const DO_FORMS: [&str; 4] = ["zaf do", "zaf -* do", "zaf do -*", "zaf -* do -*"];

/// Each tool's escape hatches: subcommands of a tool the profile allows with `Bash(<tool> *)`
/// that run any program or rewrite the tool's own config. Denied whenever the tool is allowed,
/// from `[requires]` or from a gate line; a tool the profile does not allow adds none.
///
/// npm's are the subcommands that take a program or a package to run on the line (`exec` and its
/// alias `x`, `explore`, and `init` with its aliases, which runs `create-<name>`) and the ones
/// that write its config (`config` and its alias `c`, and `set`), where `script-shell` names the
/// program every script runs in. `npm run <script>`, `npm test`, `npm ci` and `npm install`
/// stay: they run what `package.json` and the lockfile name, which a frontend task needs.
const HATCHES: [(&str, &[&str]); 4] = [
    (
        "jj",
        &[
            "util",
            "config set",
            "config edit",
            "run",
            "workspace add",
            "gerrit",
            "git clone",
            "git init",
            "git remote",
        ],
    ),
    ("gh", &["alias", "extension"]),
    ("yarn", &["exec", "node", "dlx"]),
    (
        "npm",
        &[
            "exec",
            "x",
            "explore",
            "init",
            "create",
            "innit",
            "config set",
            "config edit",
            "c set",
            "c edit",
            "set",
        ],
    ),
];

/// Flags denied anywhere on a tool's line: jj's `--config` and `--config-file` can define an
/// alias, `--tool` names a program a diff or merge runs, and `-R` / `--repository` point the
/// command at a repository outside the project. A text match, not a boundary (0.6.0 adds one).
const HATCH_FLAGS: [(&str, &[&str]); 1] = [("jj", &["--config", "--tool", "--repository", "-R"])];

/// The four deny rules of `<tool> <sub...>`: bare, with arguments, and each with flags between
/// the tool and the subcommand (`jj --no-pager git push`, `gh -R owner/repo pr merge 12`).
fn flag_forms(tool: &str, sub: &str) -> [String; 4] {
    [
        format!("Bash({tool} {sub})"),
        format!("Bash({tool} {sub} *)"),
        format!("Bash({tool} -* {sub})"),
        format!("Bash({tool} -* {sub} *)"),
    ]
}

/// The deny rule of `<tool> <sub...>` with options between any two of its words and after the
/// last (`jj git --no-pager push`, `gh pr -R owner/repo merge 12`): `Bash(jj *git *push)` and
/// `Bash(jj *git *push *)`. The last word ends at a space or the line, so `zaf do land` does not
/// deny `zaf do landing`. A text match, wider than the four forms of [`flag_forms`].
fn between_words(tool: &str, sub: &str) -> [String; 2] {
    let words: Vec<&str> = sub.split_whitespace().collect();
    let bare = format!("{tool} *{}", words.join(" *"));
    [format!("Bash({bare})"), format!("Bash({bare} *)")]
}

/// The deny rules of a forbidden `zaf <sub...>` with a flag in one gap between its words: for
/// `zaf forge merge`, `Bash(zaf forge -* merge)` and `Bash(zaf forge -* merge *)`, so
/// `zaf forge --json merge 12` is denied. zaf's global flags (`--json`, `--more`) stand there.
/// No rule starts `Bash(zaf *`, so the free text of `zaf board question`, `zaf board report` and
/// `zaf ask` is never matched.
fn zaf_gap_forms(sub: &str) -> Vec<String> {
    let words: Vec<&str> = sub.split_whitespace().collect();
    let mut rules = Vec::new();
    for gap in 1..words.len() {
        let line = format!(
            "zaf {} -* {}",
            words[..gap].join(" "),
            words[gap..].join(" ")
        );
        rules.push(format!("Bash({line})"));
        rules.push(format!("Bash({line} *)"));
    }
    rules
}

/// The methods `gh api` writes with; `GET` is the read and stays allowed.
const GH_API_METHODS: [&str; 4] = ["POST", "PUT", "PATCH", "DELETE"];

/// The flags that give `gh api` a body, which turns the call into a POST unless the method says
/// GET. A text match: `gh api -X GET -f q=x` is denied with them.
const GH_API_FIELD_FLAGS: [&str; 5] = ["-f", "-F", "--field", "--raw-field", "--input"];

/// The denies of `gh api` writes: a method other than GET (`-X`, `--method`, spelled with a
/// space, attached or after `=`, in either case) and the field flags. `gh api <endpoint>` and
/// `gh api -X GET <endpoint>` stay allowed.
fn gh_api_write_rules() -> Vec<String> {
    let mut rules = Vec::new();
    for method in GH_API_METHODS {
        for method in [method.to_owned(), method.to_lowercase()] {
            for flag in ["-X ", "-X", "--method ", "--method="] {
                rules.push(format!("Bash(gh *api *{flag}{method}*)"));
            }
        }
    }
    for flag in GH_API_FIELD_FLAGS {
        rules.push(format!("Bash(gh *api {flag}*)"));
        rules.push(format!("Bash(gh *api * {flag}*)"));
    }
    rules
}

/// The tools whose escape hatches ([`HATCHES`]) the profile denies: every `[requires]` tool and
/// every tool a gate line invokes. No profile allows them with a `Bash(<tool> *)` rule any more
/// (0.6.1 D11); the denies stay, so a template that allows one is still closed round its hatches.
fn allowed_tools(manifest: &Manifest) -> Vec<String> {
    let mut tools: Vec<String> = manifest.requires.keys().map(ToString::to_string).collect();
    for command in gate_commands(manifest) {
        for rule in tool_rules(command) {
            if let Some(tool) = rule
                .strip_prefix("Bash(")
                .and_then(|rest| rest.strip_suffix(" *)"))
            {
                tools.push(tool.to_owned());
            }
        }
    }
    tools
}

/// The generated profile's `permissions.deny` entries.
///
/// Each forbidden command, bare and with any arguments, and again with flags between its tool
/// and its subcommand, plus the escape hatches ([`HATCHES`]) of every allowed tool, sorted. A
/// forbidden `zaf do <name>` is denied again with flags before `do` or before the name
/// (`zaf --more do land 12`, `zaf do --json land 12`, `zaf do --tier=machine land 12`), so a
/// flag cannot walk round it. Another forbidden zaf verb gets a flag-shaped gap between its words
/// ([`zaf_gap_forms`]) and no between-words rule, which would deny free text holding the words;
/// every other tool gets [`between_words`]. Then the rules every profile carries round the
/// project's own files and secrets ([`boundary_rules`]). Last, unsorted, each rule of
/// `[profiles] deny` that zaf's own do not already hold.
fn deny_rules(manifest: &Manifest, boundary: Boundary<'_>) -> Vec<String> {
    let mut rules: Vec<String> = boundary_rules(boundary);
    for command in &manifest.forbidden.commands {
        let bare = allow_rule(command);
        let with_args = format!("{} *)", bare.trim_end_matches(')'));
        let line = bare
            .strip_prefix("Bash(")
            .and_then(|rest| rest.strip_suffix(')'))
            .unwrap_or_default()
            .to_owned();
        rules.push(bare);
        rules.push(with_args);
        if let Some((tool, sub)) = line.split_once(' ')
            && !sub.trim().is_empty()
        {
            rules.extend(flag_forms(tool, sub.trim()));
            if tool == "zaf" {
                rules.extend(zaf_gap_forms(sub.trim()));
            } else {
                rules.extend(between_words(tool, sub.trim()));
            }
        }
        if let Some(name) = forbidden_action(command.as_ref()) {
            for form in DO_FORMS {
                rules.push(format!("Bash({form} {name})"));
                rules.push(format!("Bash({form} {name} *)"));
            }
        }
    }
    rules.extend(ZAF_DENY.iter().map(|rule| (*rule).to_owned()));
    if is_colocated(manifest) || is_git_project(manifest) {
        rules.extend(GIT_DENY.iter().map(|rule| (*rule).to_owned()));
    }
    let allowed = allowed_tools(manifest);
    for (tool, subs) in HATCHES {
        if !allowed.iter().any(|allowed| allowed == tool) {
            continue;
        }
        for sub in subs {
            rules.extend(flag_forms(tool, sub));
        }
        if tool == "gh" {
            rules.extend(gh_api_write_rules());
        }
        for (flag_tool, flags) in HATCH_FLAGS {
            if flag_tool == tool {
                rules.extend(flags.iter().map(|flag| format!("Bash({tool} *{flag}*)")));
            }
        }
    }
    rules.sort();
    rules.dedup();
    // After zaf's own, in the manifest's order: the Engineer's rules add, never reorder or remove.
    for rule in &manifest.profiles.deny {
        if !rules.iter().any(|own| own == rule.as_str()) {
            rules.push(rule.as_str().to_owned());
        }
    }
    rules
}

/// The deny rules every written profile must hold whatever the manifest says (0.6.1 D11): the
/// secrets, the credentials file, the edits of the profiles, the manifest files and any
/// `.git/config`, the state folder's named paths, for a project at `root` whose state folder
/// is `state_dir`, and the login folder and token of this process's zaf home. The one list: `profile init` writes it, and `zaf doctor` names each rule a
/// profile lacks.
pub fn hardened_deny(root: &Path, state_dir: &Path) -> Vec<String> {
    boundary_rules(Boundary {
        root,
        state_dir,
        zaf_home: zaf_home().as_deref(),
    })
}

/// The rules of `allow` that are `Bash(<word> *)`, one word and then anything, other than the
/// fixed read-only rules ([`READ_ONLY`]) and an exact gate line that reads so: the rules zaf no
/// longer derives from a gate line's words or `[requires]` (0.6.1 D11), which `zaf doctor` names
/// in a profile written before.
pub fn word_star_allows<'a>(manifest: &Manifest, allow: &[&'a str]) -> Vec<&'a str> {
    let kept: Vec<String> = read_only_rules(manifest)
        .into_iter()
        .chain(gate_commands(manifest).into_iter().map(allow_rule))
        .collect();
    allow
        .iter()
        .copied()
        .filter(|rule| {
            rule.strip_prefix("Bash(")
                .and_then(|rest| rest.strip_suffix(" *)"))
                .is_some_and(|word| !word.is_empty() && !word.contains(char::is_whitespace))
        })
        .filter(|rule| !kept.iter().any(|kept| kept == rule))
        .collect()
}

/// Writes `bytes` when the file is missing or differs; says which.
fn write_if_different(path: &Path, bytes: &[u8]) -> Result<Option<Change>, ProfileError> {
    let change = match fs::read(path) {
        Ok(existing) if existing == bytes => return Ok(None),
        Ok(_) => Change::Rewritten,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Change::Created,
        Err(error) => return Err(io_error(path)(error)),
    };
    fs::write(path, bytes).map_err(io_error(path))?;
    Ok(Some(change))
}

#[cfg(test)]
mod tests;
