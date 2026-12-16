//! The tools of a planning session, served from outside its box (0.6.5 D39): the process that
//! opens the session answers them over a socket with a key of its own, on the broker's wire.
//!
//! The opener holds the [`SessionTools`] for as long as the session lives and gives the box its
//! socket and key as [`SessionTools::vars`]: `zaf mcp` and a `zaf` typed in the session's shell
//! read them and forward each call to the socket. Neither holds a board or forge key.

use std::ffi::OsString;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::adapters::verb_process::VerbProcess;
use crate::app::broker::{Broker, BrokerError, LaunchKey, serve_for_session};
use crate::app::mcp::installed_checker;
use crate::composition::Composition;
use crate::domain::ReleaseVersion;

/// The variable that names the socket a session's tools answer on.
pub const SESSION_BROKER_VAR: &str = "ZAF_SESSION_BROKER";

/// The variable that holds the key of the session's tools.
pub const SESSION_KEY_VAR: &str = "ZAF_SESSION_KEY";

/// The folder of the sessions' folders, under the state folder.
const SESSIONS: &str = "sessions";

/// The session's socket, in its folder.
const SOCKET: &str = "session.sock";

/// The tools served to one planning session, for as long as this value lives: dropping it stops
/// them, removes the socket and the key names nothing.
#[derive(Debug)]
pub struct SessionTools {
    /// First, so the socket goes before its folder.
    broker: Broker,
    folder: PathBuf,
    key: LaunchKey,
    ready: Option<PathBuf>,
}

impl SessionTools {
    /// The socket the tools answer on.
    pub fn socket(&self) -> &Path {
        self.broker.socket()
    }

    /// The file `begin ready` writes, when the session was told one.
    pub fn ready(&self) -> Option<&Path> {
        self.ready.as_deref()
    }

    /// What the session's environment is given: [`SESSION_BROKER_VAR`] and [`SESSION_KEY_VAR`].
    /// The key is in memory here and in that environment, nowhere on disk.
    pub fn vars(&self) -> Vec<(OsString, OsString)> {
        vec![
            (
                SESSION_BROKER_VAR.into(),
                self.broker.socket().as_os_str().to_owned(),
            ),
            (SESSION_KEY_VAR.into(), self.key.to_string().into()),
        ]
    }
}

impl Drop for SessionTools {
    fn drop(&mut self) {
        // The broker's own drop has run by now or runs right after: its socket is gone either
        // way before the folder is.
        let _ = std::fs::remove_file(self.broker.socket());
        let _ = std::fs::remove_dir(&self.folder);
    }
}

/// Serves the tools of a planning session of `version`; `ready` is the file `begin ready`
/// writes, when the session was told one.
///
/// Interface: `serve_session(composition, version, ready) -> Result<SessionTools, BrokerError>`.
///
/// The socket is in a folder of its own under the state folder, mode 600, and the key is new
/// for each call. The process's line checker must be installed
/// ([`crate::app::mcp::install_checker`]), as `zaf`'s command line does; without one nothing is
/// served.
pub fn serve_session(
    composition: &Composition,
    version: &ReleaseVersion,
    ready: Option<&Path>,
) -> Result<SessionTools, BrokerError> {
    let checker = installed_checker().ok_or_else(|| {
        BrokerError::Io(Error::new(
            ErrorKind::Unsupported,
            "no line checker is installed, so no tools can be served to a session",
        ))
    })?;
    let key = LaunchKey::generate()?;
    let folder = composition.state_dir().join(SESSIONS).join(format!(
        "{}-{}",
        std::process::id(),
        &key.to_string()[..8]
    ));
    std::fs::create_dir_all(&folder)?;
    let broker = serve_for_session(
        composition,
        &folder.join(SOCKET),
        key.clone(),
        version,
        Arc::clone(&checker),
        VerbProcess::new(),
    );
    match broker {
        Ok(broker) => Ok(SessionTools {
            broker,
            folder,
            key,
            ready: ready.map(Path::to_path_buf),
        }),
        Err(error) => {
            let _ = std::fs::remove_dir(&folder);
            Err(error)
        }
    }
}
