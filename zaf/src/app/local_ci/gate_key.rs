//! What a pass is keyed on (release 0.6.3, D76, I9): the keys the record of passed trees
//! ([`super::passes`]) is asked with. The gate's key hashes what the gate run depends on, so it
//! lives beside that run ([`super::gate_command`]); no secret value enters a key, only its hash.
//!
//! Interface `gate-key`: `pub fn gate_key(composition: &Composition, version: &str, tree: &TreeId)
//! -> Result<GateKey, PortError>; pub fn forge_key(tree: &TreeId, checks: &[String]) -> GateKey`.
//! The version is the build's, which the caller knows: the toolchain runs in its container.

use sha2::{Digest, Sha256};

use super::gate_command::{gate_env, line_command};
use super::passes::{GateKey, InputsDigest, PassKind};
use crate::app::environment::Env;
use crate::composition::Composition;
use crate::manifest::Manifest;
use crate::ports::{PortError, TreeId};

/// The prefix of zaf's own variables, which differ from one run to the next.
const ZAF_PREFIX: &str = "ZAF_";

/// What the shell keeps of itself, which says where and how deep a caller is, not what the gate
/// does.
const SHELL_BOOKKEEPING: [&str; 4] = ["_", "PWD", "OLDPWD", "SHLVL"];

/// The key of zaf's own gate at `tree` for the build toward `version`, in the environment zaf
/// runs in: [`gate_key_in`] with that environment.
pub fn gate_key(
    composition: &Composition,
    version: &str,
    tree: &TreeId,
) -> Result<GateKey, PortError> {
    let inherited = Env::from(
        std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect::<std::collections::BTreeMap<_, _>>(),
    );
    gate_key_in(composition, version, &inherited, tree)
}

/// The key of zaf's own gate at `tree` for the build toward `version`, over the environment
/// `inherited`: the SHA-256 of the gate line, the gate's variables the manifest names (each name,
/// and the hash of its value), the container image and the output of `[gate] toolchain` (D76).
///
/// Only what can change the gate's result is keyed, so every caller asking of one tree finds the
/// pass another recorded: of the gate's environment, the names `[env]` sets and
/// `[environment.gate]` keeps or sets. Whatever else is inherited, zaf's per-run `ZAF_` variables
/// and the shell's bookkeeping included, never is. A toolchain command that fails to run or fails
/// is no key: the caller runs the gate instead of trusting a pass.
pub fn gate_key_in(
    composition: &Composition,
    version: &str,
    inherited: &Env,
    tree: &TreeId,
) -> Result<GateKey, PortError> {
    let manifest = composition.manifest();
    let gate = manifest
        .gate
        .as_ref()
        .ok_or_else(|| PortError::Unavailable("a gate key needs [gate] full".to_owned()))?;
    let env = gate_env(composition, version, inherited)?;
    let image = manifest
        .container
        .as_ref()
        .map(|section| section.image.as_ref().to_owned())
        .unwrap_or_default();
    let toolchain = match &gate.toolchain {
        Some(line) => run_toolchain(composition, version, inherited, line.as_ref())?,
        None => String::new(),
    };

    let mut hash = Fields::default();
    hash.field(gate.full.as_ref());
    for (name, value) in env.vars().iter().filter(|(name, _)| keyed(manifest, name)) {
        hash.field(name);
        hash.field(&hex(&Sha256::digest(value.as_bytes())));
    }
    hash.field(&image);
    hash.field(&toolchain);
    Ok(GateKey {
        kind: PassKind::Gate,
        tree: tree.clone(),
        inputs: hash.finish(),
    })
}

/// Whether the gate's variable `name` is in its key: one the manifest names for the gate, through
/// `[env]` or `[environment.gate]`'s `keep` or `set`, and never a `ZAF_` name nor the shell's
/// bookkeeping, whatever the manifest says.
fn keyed(manifest: &Manifest, name: &str) -> bool {
    if name.to_ascii_uppercase().starts_with(ZAF_PREFIX) || SHELL_BOOKKEEPING.contains(&name) {
        return false;
    }
    let table = &manifest.environment.gate;
    manifest.env.vars().contains_key(name)
        || table.set.vars().contains_key(name)
        || table.keep.iter().any(|kept| kept.as_str() == name)
}

/// The key of the forge's checks at `tree`, from the names of the checks that passed (D76): the
/// SHA-256 of the names, sorted and without repeats, one to a line, so the order the forge lists
/// them in does not matter.
pub fn forge_key(tree: &TreeId, checks: &[String]) -> GateKey {
    let mut names: Vec<&str> = checks.iter().map(String::as_str).collect();
    names.sort_unstable();
    names.dedup();
    let mut hasher = Sha256::new();
    for name in names {
        hasher.update(name.as_bytes());
        hasher.update(b"\n");
    }
    GateKey {
        kind: PassKind::Forge,
        tree: tree.clone(),
        inputs: InputsDigest::from(hex(&hasher.finalize())),
    }
}

/// The output of the `[gate] toolchain` line, run as the gate runs: in the project's root, with
/// the gate's environment, inside the build's container when there is one.
fn run_toolchain(
    composition: &Composition,
    version: &str,
    inherited: &Env,
    line: &str,
) -> Result<String, PortError> {
    let runtime = composition.container_runtime();
    let mut command = line_command(
        composition,
        version,
        composition.root(),
        inherited,
        runtime.as_deref(),
        line,
    )?;
    let output = command
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| PortError::Unavailable(format!("cannot run [gate] toolchain: {error}")))?;
    if !output.status.success() {
        return Err(PortError::Unavailable(format!(
            "[gate] toolchain failed: {}",
            output.status
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// A SHA-256 over fields kept apart by their lengths, so no two field lists hash alike.
#[derive(Default)]
struct Fields(Sha256);

impl Fields {
    fn field(&mut self, text: &str) {
        self.0.update((text.len() as u64).to_le_bytes());
        self.0.update(text.as_bytes());
    }

    fn finish(self) -> InputsDigest {
        InputsDigest::from(hex(&self.0.finalize()))
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests;
