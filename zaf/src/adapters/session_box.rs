//! What a phase session runs in, chosen from the platform it is given (0.6.5 D41).
//!
//! The choice takes the platform as a value: the code that runs passes [`Host::this`], a test
//! passes any other, so every branch runs on the Linux gate.

use std::process::{Command, Stdio};

use crate::ports::NoLock;

use super::bubblewrap::Bubblewrap;

/// The platform a session starts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    /// Linux, and whether `bubblewrap` is installed.
    Linux { bubblewrap: bool },
    /// macOS, which has no box.
    MacOs,
    /// Anything else.
    Other,
}

impl Host {
    /// The platform this binary is built for, probing for `bwrap` on Linux.
    pub fn this() -> Host {
        if cfg!(target_os = "linux") {
            let bubblewrap = Command::new("bwrap")
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            Host::Linux { bubblewrap }
        } else if cfg!(target_os = "macos") {
            Host::MacOs
        } else {
            Host::Other
        }
    }
}

/// What the session runs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chair {
    /// The box.
    Boxed(Bubblewrap),
    /// No box: the session opens unlocked, and `says` is the line the Engineer reads.
    Unlocked { says: String },
}

/// The box, the refusal that says what to install, or the Mac's open session.
pub fn choose(host: Host) -> Result<Chair, NoLock> {
    match host {
        Host::Linux { bubblewrap: true } => Ok(Chair::Boxed(Bubblewrap)),
        Host::Linux { bubblewrap: false } => Err(NoLock(
            "no box: `bubblewrap` is not installed; install it (apt install bubblewrap, dnf \
             install bubblewrap or pacman -S bubblewrap) and start the session again"
                .into(),
        )),
        Host::MacOs => Ok(Chair::Unlocked {
            says: "the files are not locked: macOS has no box, so this session runs unlocked \
                   under the limits of D39"
                .into(),
        }),
        Host::Other => Err(NoLock(
            "no box: this platform has none; run the session on Linux with `bubblewrap` \
             installed"
                .into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_without_bubblewrap_is_refused_with_what_to_install() {
        let refused = choose(Host::Linux { bubblewrap: false }).unwrap_err();
        assert!(refused.0.contains("install bubblewrap"), "{refused}");
        assert!(choose(Host::Linux { bubblewrap: true }).is_ok());
    }

    #[test]
    fn session_on_macos_says_the_files_are_not_locked() {
        let Ok(Chair::Unlocked { says }) = choose(Host::MacOs) else {
            panic!("the Mac opens unlocked");
        };
        assert!(says.contains("files are not locked"), "{says}");
    }
}
