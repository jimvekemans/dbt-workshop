//! Commands that belong to another binary of the toolkit.
//!
//! `vdp` carries the toolkit's core. Two modules live in workspaces of their own, next to this one, and their binaries
//! carry the whole `vdp` command line as well (see [`HANDOFFS`]):
//!
//! - `vdp vaultspeed ...` is the VaultSpeed framework, `vdp-vaultspeed` (the vaultspeed-framework workspace);
//! - `vdp release-ui ...` is the release UI's backend, `vdp-release-ui` (the release-ui workspace), whose
//!   `release serve` starts the release hub.
//!
//! `vdp` does not know the arguments of these commands; it replaces itself with the other binary and passes its own
//! arguments on, in the same order, so global options before the command (`vdp --env LDV vaultspeed plan`) arrive as
//! written. The binary is `vdp-vaultspeed vaultspeed plan` for the first, whose command line has a `vaultspeed`
//! command of its own, and `vdp-release-ui release serve` for `vdp release-ui release serve`: the binary *is* the
//! release UI, so the command name is dropped.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::CommandFactory as _;

use crate::args::Cli;

/// A command of `vdp` that another binary of the toolkit runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handoff {
    /// The command after `vdp`: `vdp <command> ...`.
    pub command: &'static str,
    /// The binary that runs it, found next to `vdp` or on `PATH`.
    pub binary: &'static str,
    /// Whether the binary's own command line has a command of the same name (`vdp-vaultspeed vaultspeed ...`), so
    /// the arguments are passed on as they are. When it has not (`vdp-release-ui` is the command), the command name
    /// is dropped from the arguments.
    pub keeps_command: bool,
    /// What the command is, for the message when the binary is missing.
    pub what: &'static str,
    /// The workspace the binary is built from, for the same message.
    pub workspace: &'static str,
}

/// The commands of `vdp` that other binaries run.
pub const HANDOFFS: &[Handoff] = &[
    Handoff {
        command: "vaultspeed",
        binary: "vdp-vaultspeed",
        keeps_command: true,
        what: "the VaultSpeed framework",
        workspace: "vaultspeed-framework",
    },
    Handoff {
        command: "release-ui",
        binary: "vdp-release-ui",
        keeps_command: false,
        what: "the release UI's backend",
        workspace: "release-ui",
    },
];

/// The exit code of a hand-off that could not happen.
const NOT_FOUND: u8 = 2;

/// The hand-off for the external command `name`, if the toolkit knows one.
#[must_use]
pub fn handoff_for(name: &OsStr) -> Option<&'static Handoff> {
    HANDOFFS.iter().find(|handoff| name == handoff.command)
}

/// An external command as `vdp` received it.
#[derive(Debug, Clone, Copy)]
pub struct ExternalCall<'a> {
    /// The command with everything after it, as clap parsed it (`Command::External`): `[subcommand, args...]`.
    pub parsed: &'a [OsString],
    /// The original arguments after the program name, global options before the command included.
    pub original: &'a [OsString],
}

/// The arguments the binary of `handoff` receives: the call's original arguments, without the command name unless
/// [`Handoff::keeps_command`].
///
/// The length of [`ExternalCall::parsed`] locates the command name in [`ExternalCall::original`] however many global
/// options come before it.
#[must_use]
pub fn forwarded_args(handoff: &Handoff, call: &ExternalCall<'_>) -> Vec<OsString> {
    let argv = call.original;
    let mut forwarded = argv.to_vec();
    if !handoff.keeps_command
        && let Some(at) = argv.len().checked_sub(call.parsed.len())
        && argv.get(at).map(OsString::as_os_str) == Some(OsStr::new(handoff.command))
    {
        forwarded.remove(at);
    }
    forwarded
}

/// `binary` in `dir` (the running executable's directory), else on `path` (`$PATH`'s value).
///
/// Only absolute `PATH` entries count (an empty or relative entry would mean the current directory), and on unix only
/// an executable file: a stale, non-executable file earlier in the search does not end it.
#[must_use]
pub fn find_binary(binary: &str, dir: Option<&Path>, path: Option<&OsStr>) -> Option<PathBuf> {
    let file = format!("{binary}{}", std::env::consts::EXE_SUFFIX);
    dir.map(Path::to_path_buf)
        .into_iter()
        .chain(
            path.into_iter()
                .flat_map(std::env::split_paths)
                .filter(|entry| entry.is_absolute()),
        )
        .map(|dir| dir.join(&file))
        .find(|candidate| is_executable(candidate))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;

    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Runs the external command of `call` by handing its original arguments to the command's binary, and returns its
/// exit code. On unix the process is replaced and this only returns when that fails.
///
/// An unknown subcommand is reported the way clap reports one and exits with code 2. A known one whose binary
/// cannot be found says so and returns 2.
pub fn run(call: &ExternalCall<'_>) -> ExitCode {
    let name = call
        .parsed
        .first()
        .map(OsString::as_os_str)
        .unwrap_or_default();
    let Some(handoff) = handoff_for(name) else {
        reject(name)
    };
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let path = std::env::var_os("PATH");
    let Some(found) = find_binary(handoff.binary, exe_dir.as_deref(), path.as_deref()) else {
        eprintln!(
            "vdp: error: `vdp {}` is {}, a separate binary (`{}`, built from the {} workspace); it was not \
             found next to vdp or on PATH",
            handoff.command, handoff.what, handoff.binary, handoff.workspace
        );
        return ExitCode::from(NOT_FOUND);
    };
    hand_over(&found, &forwarded_args(handoff, call))
}

/// A clap error for an unknown subcommand, as clap reports one (it exits the process with code 2).
fn reject(name: &OsStr) -> ! {
    Cli::command()
        .error(
            clap::error::ErrorKind::InvalidSubcommand,
            format!("unrecognized subcommand '{}'", name.to_string_lossy()),
        )
        .exit()
}

#[cfg(unix)]
fn hand_over(binary: &Path, argv: &[OsString]) -> ExitCode {
    use std::os::unix::process::CommandExt as _;

    let error = std::process::Command::new(binary).args(argv).exec();
    eprintln!("vdp: error: cannot run {}: {error}", binary.display());
    ExitCode::from(NOT_FOUND)
}

#[cfg(not(unix))]
fn hand_over(binary: &Path, argv: &[OsString]) -> ExitCode {
    match std::process::Command::new(binary).args(argv).status() {
        Ok(status) => ExitCode::from(u8::try_from(status.code().unwrap_or(1)).unwrap_or(1)),
        Err(error) => {
            eprintln!("vdp: error: cannot run {}: {error}", binary.display());
            ExitCode::from(NOT_FOUND)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn forwarded(handoff: &Handoff, parsed: &[&str], original: &[&str]) -> Vec<OsString> {
        forwarded_args(
            handoff,
            &ExternalCall {
                parsed: &os(parsed),
                original: &os(original),
            },
        )
    }

    #[test]
    fn only_the_commands_of_the_table_are_known() {
        let vaultspeed = handoff_for(OsStr::new("vaultspeed")).unwrap();
        assert_eq!(vaultspeed.binary, "vdp-vaultspeed");
        let release_ui = handoff_for(OsStr::new("release-ui")).unwrap();
        assert_eq!(release_ui.binary, "vdp-release-ui");
        assert_eq!(handoff_for(OsStr::new("sources")), None);
        assert_eq!(handoff_for(OsStr::new("release")), None);
        assert_eq!(handoff_for(OsStr::new("")), None);
    }

    #[test]
    fn the_table_has_unique_commands_and_binaries() {
        for (i, a) in HANDOFFS.iter().enumerate() {
            for b in &HANDOFFS[i + 1..] {
                assert_ne!(a.command, b.command);
                assert_ne!(a.binary, b.binary);
            }
        }
    }

    #[test]
    fn vaultspeed_keeps_its_command_name_and_release_ui_drops_it() {
        let vaultspeed = handoff_for(OsStr::new("vaultspeed")).unwrap();
        let argv = ["--env", "LDV", "vaultspeed", "plan"];
        assert_eq!(
            forwarded(vaultspeed, &["vaultspeed", "plan"], &argv),
            os(&argv)
        );
        let release_ui = handoff_for(OsStr::new("release-ui")).unwrap();
        assert_eq!(
            forwarded(
                release_ui,
                &["release-ui", "release", "serve", "--port", "0"],
                &[
                    "--env",
                    "LDV",
                    "-q",
                    "release-ui",
                    "release",
                    "serve",
                    "--port",
                    "0",
                ],
            ),
            os(&["--env", "LDV", "-q", "release", "serve", "--port", "0"])
        );
        // A global option whose value is the command name is not mistaken for it.
        assert_eq!(
            forwarded(
                release_ui,
                &["release-ui", "--help"],
                &["--target", "release-ui", "release-ui", "--help"]
            ),
            os(&["--target", "release-ui", "--help"])
        );
    }

    /// An empty file that the lookup accepts as a binary (executable on unix).
    fn install(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    #[test]
    fn the_directory_of_vdp_comes_before_path() {
        let near = tempfile::tempdir().unwrap();
        let far = tempfile::tempdir().unwrap();
        let name = format!("vdp-vaultspeed{}", std::env::consts::EXE_SUFFIX);
        install(far.path(), &name);
        let path = std::env::join_paths([far.path()]).unwrap();
        assert_eq!(
            find_binary("vdp-vaultspeed", Some(near.path()), Some(&path)),
            Some(far.path().join(&name))
        );
        install(near.path(), &name);
        assert_eq!(
            find_binary("vdp-vaultspeed", Some(near.path()), Some(&path)),
            Some(near.path().join(&name))
        );
        assert_eq!(find_binary("vdp-vaultspeed", None, None), None);
    }

    /// An empty or relative `PATH` entry is not the current directory, and (on unix) a file that cannot be executed
    /// earlier on `PATH` does not hide the binary after it.
    #[test]
    fn path_entries_that_are_not_absolute_and_files_that_cannot_run_are_passed_over() {
        let name = format!("vdp-vaultspeed{}", std::env::consts::EXE_SUFFIX);
        // Both made in the current directory (the crate's, under cargo test) and removed again.
        let relative = PathBuf::from(format!("vdp-lookup-test-{}", std::process::id()));
        std::fs::create_dir_all(&relative).unwrap();
        install(&relative, &name);
        let binary = format!("vdp-lookup-test-{}-bin", std::process::id());
        let in_cwd = format!("{binary}{}", std::env::consts::EXE_SUFFIX);
        install(Path::new("."), &in_cwd);
        let through_relative = find_binary(
            "vdp-vaultspeed",
            None,
            Some(&std::env::join_paths([relative.clone()]).unwrap()),
        );
        let through_empty = find_binary(
            &binary,
            None,
            Some(&std::env::join_paths([PathBuf::new()]).unwrap()),
        );
        std::fs::remove_dir_all(&relative).unwrap();
        std::fs::remove_file(&in_cwd).unwrap();
        assert_eq!(through_relative, None);
        assert_eq!(through_empty, None);

        #[cfg(unix)]
        {
            let stale = tempfile::tempdir().unwrap();
            let good = tempfile::tempdir().unwrap();
            std::fs::write(stale.path().join(&name), "").unwrap();
            let binary = install(good.path(), &name);
            let path = std::env::join_paths([stale.path(), good.path()]).unwrap();
            assert_eq!(
                find_binary("vdp-vaultspeed", None, Some(&path)),
                Some(binary)
            );
        }
    }
}
