//! `zaf spawn --watch --version <v>`: the scheduler that stays up (docs/zaf-actions.md §5.1).
//!
//! It takes `.zaf/scheduler.lock` for as long as it runs ([`crate::app::schedule::lock`]): a second
//! one is told where the first is and exits `1`. It runs the loop of
//! [`crate::app::schedule::scheduler`] with this process as its [`Host`]: one tick at once, then
//! one for each turn something asked for one in `.zaf/tick.request`
//! ([`crate::app::schedule::request`]) or the timer did, `[spawn] tick_minutes` after the last tick
//! ended. Each tick is the tick of `zaf spawn --once`, from the `pre-tick` hook to the `post-tick`
//! one ([`super::spawn::one_tick`]), its block naming who asked.
//!
//! In a terminal (stdin and stdout, no `--json`) the loop runs behind the live view of
//! [`super::watch_view`]: the lines it says and warns, and each tick's block, go to
//! `.zaf/logs/scheduler.log`, and the view draws. Anywhere else it streams as it always did.
//!
//! Once it holds the lock it serves the broker on `.zaf/broker/broker.sock`
//! ([`crate::app::spawn::scheduler::serve_broker`]) until it returns, on any path, and says `broker
//! on <socket>`; a broker that cannot serve is said on stderr, the lock let go and exit `2`.
//!
//! A scheduler that takes the lock fresh, or over from one that is gone, first runs the build
//! start ([`crate::app::spawn::scheduler::run_start`]): the branch is opened, the base is checked
//! and the papers are put on it. It says `made <branch>` or `<branch> is open`, then `committed
//! <id>` when a commit was made. A refusal is its sentence on stderr, the lock let go and exit
//! `1`; a backend error the same with exit `2`. A restart skips it.
//!
//! At the top of each turn, never during a tick, it looks at the binary it was started from
//! ([`crate::app::schedule::binary`]): a new one that answers `--version` is `exec`ed with the same
//! arguments ([`process::exec`]), so the same process goes on as the new image and takes its lock
//! again; one that does not is named on stderr and this image goes on. SIGINT, SIGTERM and SIGHUP
//! (its terminal closed) end it between two ticks, or once the tick that runs has ended: it writes
//! its end on its lock line ([`scheduler::end_of`]), lets the lock go and exits `0`, as it does
//! after the end screen. An end on an error clears the line. They are caught before anything is taken from the request file, and held back
//! across a restart, which keeps them pending for the new image. A Ctrl-C in its terminal reaches
//! it alone: every process a tick starts runs in a process group of its own, so the tick runs to
//! its end with its reads whole. A phase it started runs on as its own process.

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use clap::CommandFactory;

use super::Cli;
use super::build_release::{self, BuildRelease};
use super::exit::{self, BACKEND, OK, REFUSED};
use super::json::{or_say, print_json};
use super::mcp::Catalog;
use super::spawn::{Scheduled, one_tick};
use super::watch_view::{self, End, WatchView};
use crate::adapters::{clock, process};
use crate::app::actions::MINUTE;
use crate::app::bookkeeper::due;
use crate::app::broker::{Broker, BrokerError};
use crate::app::build::Released;
use crate::app::build::{BuildError, Started};
use crate::app::schedule::binary::{self, Binary, Identity, Look, VersionError};
use crate::app::schedule::lock::{
    LOCK_FILE, LOG_FILE, LockError, SchedulerEnd, SchedulerLock, Taken,
};
use crate::app::schedule::request::{self, Request, Requests};
use crate::app::schedule::scheduler::{self, Asked, Ended, Found, Host, Memory, Opened};
use crate::app::schedule::ticks;
use crate::app::spawn::{self, built};
use crate::composition::Composition;
use crate::domain::BookkeeperState;
use semver::Version;

/// How long the loop waits between two looks when nothing asked.
const PAUSE: Duration = Duration::from_secs(1);

/// How often a pause looks for a stop signal.
const PAUSE_STEP: Duration = Duration::from_millis(100);

/// Runs the scheduler until a stop signal (see the module above). Refuses without `--version`, and
/// with a scheduler already running here; a lock or a request file that cannot be used is a backend
/// failure.
pub fn run(cli: &Cli, version: Option<&str>) -> u8 {
    let path = cli.verb.path();
    let Some(version) = version else {
        crate::eprintln_zaf!("zaf {path}: pass --version <v>, the milestone the instances build");
        return REFUSED;
    };
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let release = match build_release::build(&composition, version) {
        Ok(release) => release,
        Err(error) => return build_release::fail(&path, &error),
    };
    // The lock, the broker and the branches take the number; the epics are read by the key.
    let version = release.number.as_str();
    let minutes = composition.manifest().spawn.tick_minutes;
    let state_dir = composition.state_dir();
    let Some(me) = process::this() else {
        crate::eprintln_zaf!(
            "zaf {path}: cannot read this process's start time, so it cannot hold the lock"
        );
        return BACKEND;
    };
    let zaf = env!("CARGO_PKG_VERSION");
    let (lock, taken) = match SchedulerLock::take(&state_dir, &me, zaf, version, SystemTime::now())
    {
        Ok(taken) => taken,
        Err(error @ LockError::Held(_)) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return REFUSED;
        }
        Err(error @ LockError::Io { .. }) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return BACKEND;
        }
    };
    let binary = Binary::this()
        .map_err(|why| {
            crate::eprintln_zaf!("zaf {path}: warning: {why}; it does not restart as a new one")
        })
        .ok();
    let whereabouts = lock.holding().whereabouts();
    let how = match &taken {
        Taken::Fresh => "up".to_owned(),
        Taken::Restarted { from } => format!("restarted from zaf {from}"),
        Taken::TookOver(gone) => format!(
            "up, taking {LOCK_FILE} over from pid {}, which is gone",
            gone.pid
        ),
    };
    let greeting = format!(
        "scheduler {how}: {whereabouts}; a tick every {minutes} minutes and whenever asked, \
         until stopped"
    );
    let mut host = CliHost::new(cli, &release, &composition, binary, greeting);
    // The broker serves from here to the end of this function: every return drops it, and with it
    // the socket, before the lock is let go, so a successor never finds this broker answering. A
    // stop signal ends the loop, so it returns here too.
    let broker = match scheduler_broker(&composition, version) {
        Ok(broker) => broker,
        Err(error) => {
            host.warn(&format!("the broker does not serve: {error}"));
            lock.release();
            return BACKEND;
        }
    };
    host.say(&format!("broker on {}", broker.socket().display()));
    // A new scheduler runs the version's start before its first tick; a restart is the same
    // scheduler going on. One that takes over runs it too: its predecessor may have died before
    // the base was checked.
    if matches!(taken, Taken::Fresh | Taken::TookOver(_)) {
        // The papers are read by the key; the base is the number's branch (0.6.6 design D25).
        let number = crate::domain::ReleaseNumber::parse(&release.number);
        match spawn::scheduler::run_start(&composition, &release.key, number.as_ref(), &me) {
            Ok(started) => {
                for line in start_lines(&started) {
                    host.say(&line);
                }
            }
            Err(error) => {
                host.warn(&error.sentence(release.key.as_ref()));
                drop(broker);
                lock.release();
                return match error {
                    BuildError::Backend(_) => BACKEND,
                    BuildError::Unsigned { .. } | BuildError::NoRemote | BuildError::Refused(_) => {
                        REFUSED
                    }
                };
            }
        }
    }
    let first = vec![match taken {
        Taken::Restarted { .. } => "restart".to_owned(),
        Taken::Fresh | Taken::TookOver(_) => "start".to_owned(),
    }];
    // Looked at before the view moves the output off the terminal.
    process::on_hang_up_write_to(&state_dir.join(LOG_FILE));
    // In a terminal the view draws, and the loop's text goes to the log until it ends.
    host.start_view();
    let ended = scheduler::run(&mut host, MINUTE * minutes, first);
    // The terminal is put back before anything is said to it again; one that closed is left.
    let open_question = host.end_view();
    if matches!(&ended, Ended::Stopped { signal, .. } if signal == scheduler::HANG_UP) {
        process::leave_terminal();
    }
    let (end, signal, unserved) = match ended {
        Ended::Stopped { signal, unserved } => (
            scheduler::end_of(&signal),
            format!("stopped on {signal}"),
            unserved,
        ),
        Ended::Archived { unserved } => (
            SchedulerEnd::Archived,
            format!("ended: {}", scheduler::ARCHIVED),
            unserved,
        ),
        Ended::Failed(why) => {
            host.warn(&why);
            drop(broker);
            lock.release();
            return BACKEND;
        }
    };
    // The requests no tick served stay for the next scheduler to name.
    if let Some(Err(why)) = host.requests.as_mut().map(Requests::let_go) {
        host.warn(&why);
    }
    for who in unserved {
        let request = Request {
            at: SystemTime::now(),
            who,
        };
        if let Err(why) = request::append(&host.state_dir, &request) {
            host.warn(&why);
        }
    }
    drop(broker);
    lock.end(end, SystemTime::now());
    // The end screen is the last thing the terminal shows.
    if !host.ended {
        host.say(&format!("scheduler {signal}; {LOCK_FILE} released"));
        // A question that was being asked when the stop came is still open: say how to answer it.
        if let Some(number) = open_question {
            host.say(&format!(
                "#{number} stays open: answer it with `zaf board ruling {number} '…'`"
            ));
        }
    }
    OK
}

/// The scheduler's broker, checking each call's line against this binary's own verbs: why it does
/// not serve, else the broker.
///
/// Its threads start with SIGINT and SIGTERM held back for good, so a stop always reaches this
/// thread, which holds them across a restart: one taken by a broker's thread would be recorded in
/// the image the `exec` throws away.
fn scheduler_broker(composition: &Composition, version: &str) -> Result<Broker, String> {
    let checker = Arc::new(Catalog::new(Cli::command()));
    process::with_stop_held(|| spawn::scheduler::serve_broker(composition, checker, Some(version)))?
        .map_err(|error: BrokerError| error.to_string())
}

/// The lines that say what the build start did: the branch made or already open, then the commit.
fn start_lines(started: &Started) -> Vec<String> {
    let mut lines = vec![if started.made {
        format!("made {}", started.branch)
    } else {
        format!("{} is open", started.branch)
    }];
    if let Some(id) = &started.commit {
        lines.push(format!("committed {id}"));
    }
    lines
}

/// The world of the loop: this process, the project's state folder and the binary it runs.
struct CliHost<'a> {
    cli: &'a Cli,
    path: String,
    release: &'a BuildRelease,
    state_dir: PathBuf,
    /// The binary started from; none when it cannot be watched.
    binary: Option<Binary>,
    /// The new binary that answered `--version`, until the restart into it is tried.
    ready: Option<Identity>,
    /// The request file, once the loop has taken what was left in it.
    requests: Option<Requests>,
    /// The request file could not be read at the last look, which was said.
    unreadable: bool,
    /// The project's root, for the view's reads.
    root: PathBuf,
    /// Whether the manifest turns the Bookkeeper on: the view then asks only escalated questions.
    bookkeeper: BookkeeperState,
    /// The live view, while one is up (a terminal, no `--json`): the loop's text goes to the log.
    view: Option<WatchView>,
    /// The live view ended the run with its end screen: the loop stops as it does on a signal,
    /// and nothing more is said to the terminal.
    ended: bool,
    /// The line that says the scheduler is up.
    greeting: String,
    /// When the last tick began; none before the first.
    ticked_at: Option<SystemTime>,
}

impl<'a> CliHost<'a> {
    /// The host of `cli`'s loop building `release` in `composition`'s project, started from
    /// `binary`, saying `greeting` once it is up. The view, when one starts, reads the project's
    /// root and whether its manifest turns the Bookkeeper on.
    fn new(
        cli: &'a Cli,
        release: &'a BuildRelease,
        composition: &Composition,
        binary: Option<Binary>,
        greeting: String,
    ) -> Self {
        Self {
            cli,
            path: cli.verb.path(),
            release,
            state_dir: composition.state_dir(),
            binary,
            ready: None,
            requests: None,
            unreadable: false,
            root: composition.root().to_owned(),
            bookkeeper: composition.bookkeeper_state(),
            view: None,
            ended: false,
            greeting,
            ticked_at: None,
        }
    }

    /// Starts the view when this is a terminal that can show one and no `--json` is given; else
    /// the host streams as it always did.
    fn start_view(&mut self) {
        if self.view.is_some() {
            return;
        }
        if let Some(screen) = watch_view::wanted(self.cli.json) {
            self.view = WatchView::start(
                screen,
                &self.root,
                &self.state_dir,
                &self.release.number,
                &self.release.key,
                self.bookkeeper,
            );
        }
    }

    /// Ends the view, if one is up: the terminal and the output are put back. Gives the question
    /// that was being asked and stays open, if there was one.
    fn end_view(&mut self) -> Option<u64> {
        self.view.take().and_then(WatchView::end)
    }
}

impl Host for CliHost<'_> {
    fn catch_stop(&mut self) {
        if let Err(why) = process::catch_stop() {
            self.warn(&format!("warning: {why}; a signal ends it at once"));
        }
        // A stop held back across the restart that started this image is recorded now.
        if let Err(why) = process::let_stop_through() {
            self.warn(&format!("warning: {why}"));
        }
    }

    fn left(&mut self) -> Result<Vec<String>, String> {
        let (requests, left) = Requests::start(&self.state_dir)?;
        self.requests = Some(requests);
        Ok(left.into_iter().map(|request| request.who).collect())
    }

    fn up(&mut self) {
        let line = self.greeting.clone();
        self.say(&line);
    }

    fn now(&mut self) -> Instant {
        Instant::now()
    }

    fn stop(&mut self) -> Option<String> {
        process::stop_signal()
            .map(str::to_owned)
            .or_else(|| self.ended.then(|| scheduler::END_SCREEN.to_owned()))
    }

    fn asking(&mut self) -> bool {
        self.view.as_ref().is_some_and(WatchView::asking)
    }

    fn binary(&mut self) -> Found {
        let Some(binary) = &mut self.binary else {
            return Found::Nothing;
        };
        let Look::Ready(identity) = binary.look() else {
            return Found::Nothing;
        };
        match binary::version_of(binary.path()) {
            Ok(version) => {
                self.ready = Some(identity);
                Found::Restart(version)
            }
            // Still open for writing: the next look tries again.
            Err(VersionError::Busy) => Found::Nothing,
            Err(VersionError::Refused(why)) => {
                binary.refuse(identity);
                Found::Refused(format!(
                    "the new binary at {} does not run ({why}); this image goes on, and tries \
                     again once the file changes",
                    binary.path().display()
                ))
            }
        }
    }

    fn hold_stop(&mut self) {
        if let Err(why) = process::hold_stop() {
            self.warn(&format!("warning: {why}"));
        }
    }

    fn let_stop_through(&mut self) {
        if let Err(why) = process::let_stop_through() {
            self.warn(&format!("warning: {why}"));
        }
    }

    fn restart(&mut self) -> String {
        // What was served stays served: the new image names only what no tick has.
        if let Some(Err(why)) = self.requests.as_mut().map(Requests::let_go) {
            self.warn(&why);
        }
        // The terminal is put back before the exec: the new image starts its own view on it.
        let viewing = self.view.is_some();
        self.end_view();
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        let Some(binary) = &mut self.binary else {
            if viewing {
                self.start_view();
            }
            return "no binary is watched".to_owned();
        };
        // The same arguments, and the stop signals still held back: `std`'s exec would let them
        // through to this image's handler, which the exec then wipes.
        let args: Vec<OsString> = std::env::args_os().skip(1).collect();
        let error = process::exec(binary.path(), &args);
        let why = format!("cannot exec {}: {error}", binary.path().display());
        // Not tried again until the file changes.
        if let Some(identity) = self.ready.take() {
            binary.refuse(identity);
        }
        // This image goes on, with its view.
        if viewing {
            self.start_view();
        }
        why
    }

    fn requests(&mut self) -> Vec<String> {
        let Some(looked) = self.requests.as_mut().map(Requests::look) else {
            return Vec::new();
        };
        match looked {
            Ok(looked) => {
                self.unreadable = false;
                // Said each time the file could not be emptied; what was read is served.
                if let Some(why) = &looked.not_emptied {
                    self.warn(why);
                }
                looked
                    .requests
                    .into_iter()
                    .map(|request| request.who)
                    .collect()
            }
            Err(why) => {
                if !self.unreadable {
                    self.warn(&format!("{why}; the timer still asks"));
                }
                self.unreadable = true;
                Vec::new()
            }
        }
    }

    fn held(&mut self) -> bool {
        spawn::lock_is_held(&self.state_dir).unwrap_or(false)
    }

    fn tick(&mut self, number: u64, asked: &Asked, memory: &mut Memory) -> u8 {
        self.ticked_at = Some(SystemTime::now());
        // Discovered again each tick: the manifest the tick acts on is the one on disk now.
        let code = match Composition::discover_here() {
            // The tick itself raises the failed-ticks and login escalations (D4, D59), so the
            // hub's watch, which runs `spawn --once`, raises them too.
            Ok(composition) => one_tick(
                self.cli,
                &self.path,
                &composition,
                self.release,
                false,
                Some(Scheduled { asked, memory }),
            ),
            // No tick runs, so the scheduler writes its line, where it started.
            Err(error) => {
                let code = exit::fail_composition(&self.path, &error);
                if let Some(why) = ticks::append_stopped(&self.state_dir, &error.to_string()) {
                    self.warn(&format!("warning: the trace was not written: {why}"));
                }
                code
            }
        };
        if let Some(view) = &self.view {
            view.ticked(number, code);
        }
        code
    }

    fn next_batch(&mut self) -> Option<Duration> {
        let ticked_at = self.ticked_at?;
        let composition = Composition::discover(&self.root).ok()?;
        due::next_batch(&composition, self.release.key.as_ref(), ticked_at)
    }

    fn archived(&mut self) -> bool {
        let Ok(composition) = Composition::discover_here_quiet() else {
            return false;
        };
        let vcs = composition.vcs().ok();
        let state = crate::app::versions::Versions::read(
            composition.root(),
            composition.manifest(),
            vcs.as_deref(),
            None,
        )
        .state(&self.release.key);
        matches!(state, crate::domain::VersionState::Archived(_))
    }

    fn version_built(&mut self) -> bool {
        Composition::discover_here_quiet()
            .is_ok_and(|composition| built::version_built(&composition, &self.release.key))
    }

    fn delivery_waits(&mut self) -> bool {
        Composition::discover_here_quiet()
            .is_ok_and(|composition| built::delivery_waits(&composition, &self.release.key))
    }

    fn open_release(&mut self) -> Result<Opened, String> {
        let composition = Composition::discover_here_quiet().map_err(|error| error.to_string())?;
        let number = crate::domain::ReleaseNumber::parse(&self.release.number)
            .ok_or_else(|| format!("`{}` is not a release number", self.release.number))?;
        if let Err(BuildError::Refused(sentence)) =
            built::ship_order(&composition, &self.release.number)
        {
            // The live view sends warnings to its log: it ends here, so the sentence is read on
            // the screen, and the watch goes on in lines until the release opens.
            if let Some(view) = self.view.take() {
                view.end();
                self.say(&sentence);
            }
            return Err(sentence);
        }
        built::open_release(&composition, &self.release.key, &number, None)
    }

    fn built(&mut self, version: &Version, released: &Released) {
        // In a terminal the scheduler's own line goes to the log, and the view ends with its end
        // screen; anywhere else the line stands and the watch goes on.
        self.say(&scheduler::built_line(version, released));
        let Some(view) = self.view.take() else {
            return;
        };
        let read = Composition::discover_here_quiet()
            .ok()
            .map(|composition| built::bookkeeper_on(&composition));
        let Some(bookkeeper) = read else {
            self.view = Some(view);
            return;
        };
        view.finish(End {
            version: version.clone(),
            released: released.clone(),
            bookkeeper,
        });
        self.ended = true;
    }

    fn next_tick(&mut self, interval: Duration) {
        if !self.cli.json && !self.ended {
            let now = SystemTime::now();
            print_line(&spawn::digest::next_tick_line(
                now,
                interval,
                clock::utc_offset(now),
            ));
        }
    }

    fn waits_for_lock(&mut self) {
        let now = SystemTime::now();
        let line = format!(
            "{}; it runs once the lock is free",
            spawn::digest::skipped_line(now, clock::utc_offset(now))
        );
        self.say(&line);
    }

    fn pause(&mut self) {
        let until = Instant::now() + PAUSE;
        while Instant::now() < until && process::stop_signal().is_none() {
            std::thread::sleep(PAUSE_STEP);
        }
    }

    fn say(&mut self, line: &str) {
        if self.cli.json {
            or_say(print_json(&serde_json::json!({ "scheduler": line })));
        } else {
            print_line(line);
        }
    }

    fn warn(&mut self, line: &str) {
        crate::eprintln_zaf!("zaf {}: {line}", self.path);
    }
}

/// Writes `line` to stdout. A terminal that just closed refuses the write, which must not end the
/// scheduler before it writes its end, so the failure is dropped.
fn print_line(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;
    use crate::domain::{NewEpic, ReleaseVersion, TicketTitle};

    fn numbered(version: &str) -> BuildRelease {
        BuildRelease {
            key: ReleaseVersion::from(version),
            number: version.to_owned(),
        }
    }
    use crate::ports::NewQuestion;

    const PROJECT: &str =
        "[project]\nname = \"p\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

    const BOOKKEEPER_ON: &str = "\n[bookkeeper]\nenabled = true\n\n[roles.bookkeeper]\n\
                                 model = \"fable\"\neffort = \"high\"\nprofile = \"build\"\nturns = 80\n";

    /// The host hands the watch view the manifest's `[bookkeeper] enabled`, so a view started with
    /// the Bookkeeper on asks only escalated questions (0.6.2 D19, D22).
    #[test]
    fn the_watch_view_reads_the_bookkeeper_from_the_manifest() {
        let cli =
            Cli::try_parse_from(["zaf", "spawn", "--watch", "--version", "0.6.2"]).expect("parses");
        for (manifest, state) in [
            (PROJECT.to_owned(), BookkeeperState::Off),
            (format!("{PROJECT}{BOOKKEEPER_ON}"), BookkeeperState::On),
        ] {
            let dir = tempfile::tempdir().expect("temp dir");
            std::fs::write(dir.path().join(".zaf.toml"), manifest).expect("manifest");
            let composition = Composition::load_with_home(dir.path(), None).expect("loads");
            let release = numbered("0.6.2");
            let host = CliHost::new(&cli, &release, &composition, None, String::new());
            assert_eq!(host.bookkeeper, state);
        }
    }

    /// With one question waiting, the host's timer wakes when the question has waited its longest
    /// (20 minutes by default); with the Bookkeeper off it names no time.
    #[test]
    fn scheduler_host_wakes_at_the_batch_deadline() {
        let cli =
            Cli::try_parse_from(["zaf", "spawn", "--watch", "--version", "0.6.3"]).expect("parses");
        let local = "[project]\nname = \"p\"\n[board]\nkind = \"local\"\nlogin = \"zuri\"\n";
        let dir = tempfile::tempdir().expect("temp dir");
        let manifest = dir.path().join(".zaf.toml");
        std::fs::write(&manifest, format!("{local}{BOOKKEEPER_ON}")).expect("manifest");
        let composition = Composition::load_with_home(dir.path(), None).expect("loads");
        let board = composition.board().expect("the board on disk");
        let epic = board
            .file_epic(&NewEpic {
                title: TicketTitle::from("an epic"),
                body: "Release: 0.6.3".into(),
            })
            .expect("the epic is filed");
        board
            .open_question(&NewQuestion {
                on: epic,
                text: "Which way?".to_owned(),
                door: false,
            })
            .expect("the question");
        let release = numbered("0.6.3");
        let mut host = CliHost::new(&cli, &release, &composition, None, String::new());
        assert_eq!(host.next_batch(), None, "no tick has run");
        host.ticked_at = Some(SystemTime::now());

        let until = host.next_batch().expect("a deadline");

        let longest = Duration::from_secs(20 * 60);
        assert!(
            until <= longest && until > longest - Duration::from_secs(60),
            "{until:?}"
        );
        std::fs::write(&manifest, local).expect("manifest");
        assert_eq!(host.next_batch(), None, "the Bookkeeper is off");
    }
}
