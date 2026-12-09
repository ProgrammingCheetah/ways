//! The command a local CI run starts (0.6.1 D6, D13): `[gate] full` in a CI checkout, with the
//! gate's environment, so every `token_env` name is removed. With `[container]` set it runs
//! inside the build's container, entered through the [`ContainerRuntime`] port only, in the
//! checkout's host path, which the container mounts at the same path; without it, on the host.
//!
//! The run's records, its checkout and the checkout's reset are the runner's; this module only
//! says what the run starts.

use std::path::Path;
use std::process::Command;

use crate::app::container::container_spec;
use crate::app::environment::{Consumer, Env, environment_for};
use crate::composition::Composition;
use crate::ports::{ContainerRuntime, PortError};

/// The shell every gate line runs through, as the gate adapter runs it.
const SHELL: &str = "sh";

/// The command that runs `[gate] full` in the CI checkout at `checkout`, built and never started.
///
/// Its environment is the gate's ([`environment_for`] with [`Consumer::Gate`]) over `inherited`
/// with `[env]` resolved for `version`, so it holds no `token_env` name, and nothing else is
/// inherited. With `runtime` (the project's `[container]`, from
/// [`Composition::container_runtime`]), the build's container is ensured from
/// [`container_spec`] for `version`, which is idempotent by name (ruling #1530), and the line is
/// exec'd inside it in `checkout`; with none, it runs on the host in `checkout`.
pub fn gate_command(
    composition: &Composition,
    version: &str,
    checkout: &Path,
    inherited: &Env,
    runtime: Option<&dyn ContainerRuntime>,
) -> Result<Command, PortError> {
    let gate = composition
        .manifest()
        .gate
        .as_ref()
        .ok_or_else(|| PortError::Unavailable("the local CI needs [gate] full".to_owned()))?;
    line_command(
        composition,
        version,
        checkout,
        inherited,
        runtime,
        gate.full.as_ref(),
    )
}

/// The command that runs `line` in `checkout` as the gate runs its own: the gate's environment,
/// and the build's container when `runtime` is given. Built and never started.
pub(super) fn line_command(
    composition: &Composition,
    version: &str,
    checkout: &Path,
    inherited: &Env,
    runtime: Option<&dyn ContainerRuntime>,
    line: &str,
) -> Result<Command, PortError> {
    let env = gate_env(composition, version, inherited)?;
    let argv = [SHELL.to_owned(), "-c".to_owned(), line.to_owned()];
    let Some(runtime) = runtime else {
        let mut command = Command::new(&argv[0]);
        command
            .args(&argv[1..])
            .current_dir(checkout)
            .env_clear()
            .envs(env.vars());
        return Ok(command);
    };
    let id = runtime.ensure(&container_spec(composition, version))?;
    let env: Vec<(String, String)> = env.into_vars().into_iter().collect();
    Ok(runtime.exec(&id, checkout, &env, &argv))
}

/// The gate's whole environment: `inherited` with `[env]` for `version` over it, shaped by
/// `[environment.gate]` and with every `token_env` name removed (D12).
pub(super) fn gate_env(
    composition: &Composition,
    version: &str,
    inherited: &Env,
) -> Result<Env, PortError> {
    let project = composition
        .project_env(Some(version))
        .map_err(|error| PortError::Unavailable(format!("[env]: {error}")))?;
    let mut base = inherited.vars().clone();
    base.extend(project);
    Ok(environment_for(
        composition.manifest(),
        Consumer::Gate,
        &Env::from(base),
    ))
}

#[cfg(test)]
mod tests;
