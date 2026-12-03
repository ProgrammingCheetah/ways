//! [`ContainerProbe`] on [`CliRuntime`]: doctor's questions, asked with the runtime's own
//! command line (0.6.1 D13).
//!
//! - The runtime is usable when `info --format '{{json .}}'` answers. Whether it runs rootless
//!   is read from that answer: podman's `host.security.rootless`, docker's `SecurityOptions`
//!   holding `name=rootless`.
//! - The image is there when `image inspect` finds it; nothing is pulled.
//! - `claude --version` and `zaf --version` run in a throwaway container of the image, with no
//!   network. zaf runs as a build's container has it: the binary [`CliRuntime::probing_zaf`]
//!   names, mounted read-only at its host path.

use std::ffi::OsString;
use std::path::Path;

use super::{CliRuntime, is_image_ref, is_mount_path};
use crate::domain::ImageRef;
use crate::ports::{ContainerProbe, Probes};

/// The security option docker's `info` lists when the daemon runs rootless.
const DOCKER_ROOTLESS: &str = "name=rootless";

impl ContainerProbe for CliRuntime {
    fn probe(&self, image: &ImageRef) -> Probes {
        let args = ["info", "--format", "{{json .}}"].map(OsString::from);
        let Ok(Ok(info)) = self.run(&args) else {
            return Probes::default();
        };
        let mut probes = Probes {
            runtime: true,
            rootless: rootless(&info),
            ..Probes::default()
        };
        let image = image.as_str();
        if !is_image_ref(image) {
            return probes;
        }
        let args = ["image", "inspect", image].map(OsString::from);
        probes.image = matches!(self.run(&args), Ok(Ok(_)));
        if probes.image {
            probes.claude = self.runs_inside(image, Path::new("claude"), None);
            probes.zaf = match &self.zaf {
                Some(zaf) => self.runs_inside(image, zaf, Some(zaf)),
                None => self.runs_inside(image, Path::new("zaf"), None),
            };
        }
        probes
    }
}

impl CliRuntime {
    /// Whether `<program> --version` exits 0 in a throwaway container of `image`, with no
    /// network and `mount` (if any) bound read-only at its own path.
    fn runs_inside(&self, image: &str, program: &Path, mount: Option<&Path>) -> bool {
        let mut args: Vec<OsString> = ["run", "--rm", "--network", "none"]
            .map(OsString::from)
            .into();
        if let Some(path) = mount {
            if !is_mount_path(path) {
                return false;
            }
            let path = path.display();
            args.push("--mount".into());
            args.push(format!("type=bind,src={path},dst={path},readonly").into());
        }
        args.push("--entrypoint".into());
        args.push(program.into());
        args.extend([image, "--version"].map(OsString::from));
        matches!(self.run(&args), Ok(Ok(_)))
    }
}

/// Whether the runtime whose `info` printed `info` runs rootless; none when it does not say.
fn rootless(info: &str) -> Option<bool> {
    let info: serde_json::Value = serde_json::from_str(info.trim()).ok()?;
    if let Some(rootless) = info.pointer("/host/security/rootless") {
        return rootless.as_bool();
    }
    let options = info.get("SecurityOptions")?.as_array()?;
    Some(options.iter().any(|option| {
        option
            .as_str()
            .is_some_and(|option| option.split(',').any(|field| field == DOCKER_ROOTLESS))
    }))
}

#[cfg(test)]
mod tests;
