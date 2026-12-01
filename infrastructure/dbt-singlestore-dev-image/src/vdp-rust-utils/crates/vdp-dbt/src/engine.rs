//! Running dbt.

use std::ffi::OsString;
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread::JoinHandle;

use vdp_secrets::{ExposeSecret, SecretString};

use crate::DbtError;
use crate::signals::Forwarding;

/// Where dbt's input and output go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Output {
    /// dbt shares the terminal (stdin, stdout, stderr) with the caller.
    #[default]
    Terminal,
    /// stdout and stderr are collected into [`Completed`]; stdin is empty.
    Captured,
}

/// One dbt run.
#[derive(Debug, Clone, Default)]
pub struct Invocation {
    pub args: Vec<OsString>,
    /// Working directory (default: inherited).
    pub cwd: Option<PathBuf>,
    pub output: Output,
}

impl Invocation {
    /// A captured run of `args` in `cwd`, as modules use it (`dbt parse --log-format json`).
    pub fn captured<I, S>(args: I, cwd: &Path) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        Self {
            args: args.into_iter().map(Into::into).collect(),
            cwd: Some(cwd.to_owned()),
            output: Output::Captured,
        }
    }
}

/// How a run ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Completed {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Completed {
    /// Whether the process exited with code 0.
    pub const fn success(&self) -> bool {
        matches!(self.code, Some(0))
    }

    /// The exit code a shell would report: the code, or 128 + the signal number.
    pub fn exit_code(&self) -> u8 {
        match (self.code, self.signal) {
            (Some(code), _) => u8::try_from(code & 0xff).unwrap_or(1),
            (None, Some(signal)) => u8::try_from((128 + signal) & 0xff).unwrap_or(1),
            (None, None) => 1,
        }
    }

    /// What dbt printed on stdout, with invalid UTF-8 replaced.
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    fn from_status(status: ExitStatus, stdout: Vec<u8>, stderr: Vec<u8>) -> Self {
        use std::os::unix::process::ExitStatusExt;
        Self {
            code: status.code(),
            signal: status.signal(),
            stdout,
            stderr,
        }
    }
}

/// Runs dbt. Modules depend on this trait, never on the subprocess.
pub trait DbtEngine: Send + Sync + fmt::Debug {
    /// The dbt binary this engine runs.
    fn binary(&self) -> &Path;
    /// Runs dbt with `invocation` and waits for it to end. A non-zero exit status is not an error: it is in the result.
    ///
    /// # Errors
    ///
    /// [`DbtError::Spawn`] when the binary cannot be started or waited for; [`DbtError::Signals`] when the run
    /// cannot install its signal handlers.
    fn invoke(&self, invocation: &Invocation) -> Result<Completed, DbtError>;
}

/// dbt as a child process, with the secrets in its environment only.
///
/// While dbt runs, SIGINT, SIGTERM, SIGHUP and SIGQUIT sent to this process are forwarded to dbt and do not stop
/// this process; afterwards they have their default action again (see `signals.rs`).
pub struct SubprocessDbt {
    binary: PathBuf,
    env: Vec<(String, SecretString)>,
}

impl fmt::Debug for SubprocessDbt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubprocessDbt")
            .field("binary", &self.binary)
            .field("env", &self.env.iter().map(|(k, _)| k).collect::<Vec<_>>())
            .finish()
    }
}

impl SubprocessDbt {
    /// Creates an engine for `binary`; `env` is added to the environment of the child process only.
    pub fn new(binary: PathBuf, env: Vec<(String, SecretString)>) -> Self {
        Self { binary, env }
    }

    fn command(&self, invocation: &Invocation) -> Command {
        let mut command = Command::new(&self.binary);
        command.args(&invocation.args);
        if let Some(cwd) = &invocation.cwd {
            command.current_dir(cwd);
        }
        for (key, value) in &self.env {
            command.env(key, value.expose_secret());
        }
        match invocation.output {
            Output::Terminal => command
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit()),
            Output::Captured => command
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        };
        command
    }

    fn spawn_error(&self) -> impl Fn(std::io::Error) -> DbtError + '_ {
        |source| DbtError::Spawn {
            binary: self.binary.clone(),
            source,
        }
    }
}

impl DbtEngine for SubprocessDbt {
    fn binary(&self) -> &Path {
        &self.binary
    }

    fn invoke(&self, invocation: &Invocation) -> Result<Completed, DbtError> {
        let forwarding = Forwarding::start()?;
        let mut child = self
            .command(invocation)
            .spawn()
            .map_err(self.spawn_error())?;
        let stdout = child.stdout.take().map(collect);
        let stderr = child.stderr.take().map(collect);
        let status = forwarding.wait(&mut child).map_err(self.spawn_error())?;
        Ok(Completed::from_status(
            status,
            stdout.map(join).unwrap_or_default(),
            stderr.map(join).unwrap_or_default(),
        ))
    }
}

/// Reads a captured pipe to its end on a thread of its own, so a full stderr never blocks a dbt writing stdout.
fn collect(mut pipe: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    })
}

fn join(reader: JoinHandle<Vec<u8>>) -> Vec<u8> {
    reader.join().unwrap_or_default()
}

/// The child's pid, for signals.
pub(crate) fn pid_of(child: &Child) -> Option<nix::unistd::Pid> {
    i32::try_from(child.id())
        .ok()
        .map(nix::unistd::Pid::from_raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_follow_shell_conventions() {
        let done = |code, signal| Completed {
            code,
            signal,
            ..Completed::default()
        };
        assert_eq!(done(Some(0), None).exit_code(), 0);
        assert_eq!(done(Some(2), None).exit_code(), 2);
        assert_eq!(done(None, Some(15)).exit_code(), 143);
    }

    #[test]
    fn captured_runs_see_only_the_given_environment_additions() {
        let engine = SubprocessDbt::new(
            PathBuf::from("sh"),
            vec![("VDP_TEST_SECRET".into(), SecretString::from("s3cret"))],
        );
        let done = engine
            .invoke(&Invocation::captured(
                ["-c", "printf %s \"$VDP_TEST_SECRET\"; exit 3"],
                Path::new("/"),
            ))
            .unwrap();
        assert_eq!(done.stdout_text(), "s3cret");
        assert_eq!(done.exit_code(), 3);
        assert!(std::env::var_os("VDP_TEST_SECRET").is_none());
        assert!(!format!("{engine:?}").contains("s3cret"));
    }

    /// The signal scenarios run in a child copy of this test binary, so a signal never reaches the test harness.
    const SCENARIO: &str = "VDP_DBT_SIGNAL_SCENARIO";
    const DIR: &str = "VDP_DBT_SIGNAL_DIR";

    /// A fake dbt: records INT and TERM in `log`, exits 7 on TERM, gives up after about 10 seconds.
    const FAKE_DBT: &str = r#"trap 'echo INT >> "$1/log"' INT
trap 'echo TERM >> "$1/log"; exit 7' TERM
echo ready > "$1/ready"
i=0
while [ "$i" -lt 200 ]; do sleep 0.05; i=$((i+1)); done
exit 0"#;

    fn wait_for(path: &Path, text: &str) -> bool {
        (0..400).any(|_| {
            if std::fs::read_to_string(path).is_ok_and(|t| t.contains(text)) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
            false
        })
    }

    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;

    fn signal_myself(signal: Signal) {
        let me = Pid::from_raw(i32::try_from(std::process::id()).unwrap());
        kill(me, signal).unwrap();
    }

    /// Not a test of its own: the body of the scenarios below, active only in the child they start.
    #[test]
    fn signal_scenario() {
        let (Some(scenario), Some(dir)) = (std::env::var_os(SCENARIO), std::env::var_os(DIR))
        else {
            return;
        };
        let dir = PathBuf::from(dir);
        let engine = SubprocessDbt::new(PathBuf::from("sh"), Vec::new());
        let fake = |output: Output| Invocation {
            args: vec![
                "-c".into(),
                FAKE_DBT.into(),
                "fake-dbt".into(),
                dir.clone().into(),
            ],
            cwd: None,
            output,
        };
        let done = match scenario.to_str().unwrap() {
            "forward" | "forward-captured" => {
                let output = if scenario == "forward-captured" {
                    Output::Captured
                } else {
                    Output::Terminal
                };
                let sender = {
                    let dir = dir.clone();
                    std::thread::spawn(move || {
                        assert!(wait_for(&dir.join("ready"), "ready"));
                        signal_myself(Signal::SIGINT);
                        assert!(wait_for(&dir.join("log"), "INT"));
                        signal_myself(Signal::SIGTERM);
                    })
                };
                let done = engine.invoke(&fake(output)).unwrap();
                sender.join().unwrap();
                done
            }
            "restore" => {
                let done = engine
                    .invoke(&Invocation {
                        args: vec!["-c".into(), "exit 0".into()],
                        cwd: None,
                        output: Output::Terminal,
                    })
                    .unwrap();
                assert!(done.success());
                // After dbt has ended, Ctrl-C must stop the wrapper itself again.
                signal_myself(Signal::SIGINT);
                std::thread::sleep(std::time::Duration::from_secs(3));
                done
            }
            other => panic!("unknown scenario {other}"),
        };
        std::fs::write(dir.join("exit"), done.exit_code().to_string()).unwrap();
    }

    fn run_scenario(name: &str) -> (std::process::ExitStatus, PathBuf, tempfile::TempDir) {
        use std::process::Command;
        let dir = tempfile::tempdir().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "engine::tests::signal_scenario",
                "--exact",
                "--test-threads",
                "1",
            ])
            .env(SCENARIO, name)
            .env(DIR, dir.path())
            .stdout(Stdio::null())
            .status()
            .unwrap();
        (status, dir.path().to_owned(), dir)
    }

    /// `kill -INT <wrapper>` (a process, not the terminal) reaches dbt, and so does SIGTERM.
    #[test]
    fn a_sigint_sent_by_a_process_reaches_dbt() {
        let (status, dir, _keep) = run_scenario("forward");
        assert!(status.success(), "{status:?}");
        assert_eq!(
            std::fs::read_to_string(dir.join("log")).unwrap(),
            "INT\nTERM\n"
        );
        assert_eq!(std::fs::read_to_string(dir.join("exit")).unwrap(), "7");
    }

    /// A captured run (`dbt parse` of a module, a release validation) forwards signals too: no orphaned dbt.
    #[test]
    fn captured_runs_forward_signals() {
        let (status, dir, _keep) = run_scenario("forward-captured");
        assert!(status.success(), "{status:?}");
        assert_eq!(
            std::fs::read_to_string(dir.join("log")).unwrap(),
            "INT\nTERM\n"
        );
        assert_eq!(std::fs::read_to_string(dir.join("exit")).unwrap(), "7");
    }

    /// After dbt has exited, SIGINT has its default action again: the wrapper stops.
    #[test]
    fn after_the_run_sigint_stops_the_wrapper_again() {
        use std::os::unix::process::ExitStatusExt;
        let (status, dir, _keep) = run_scenario("restore");
        assert_eq!(status.signal(), Some(Signal::SIGINT as i32), "{status:?}");
        assert!(!dir.join("exit").exists());
    }
}
