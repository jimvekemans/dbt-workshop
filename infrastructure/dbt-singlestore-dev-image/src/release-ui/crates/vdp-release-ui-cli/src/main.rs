use std::process::ExitCode;

use clap::CommandFactory as _;
use vdp_cli::args::Command as Core;
use vdp_cli::runtime;
use vdp_core::Outcome;
use vdp_release_ui_cli::args::{Cli, Command};
use vdp_release_ui_cli::vaultspeed;

fn main() -> ExitCode {
    // Not `Cli::parse()`: clap would take options after `dbt` (`--target prd`) as this binary's global options.
    let cli = Cli::try_parse_faithful(std::env::args_os()).unwrap_or_else(|error| error.exit());
    let global = cli.global.clone();
    let log_profile = cli.log_profile();
    runtime::run(
        runtime::RunContext {
            program: "vdp-release-ui",
            global: &global,
            log_profile,
        },
        || run(cli),
    )
}

fn run(cli: Cli) -> anyhow::Result<Outcome> {
    let Cli {
        global, command, ..
    } = cli;
    match command {
        // `vdp`'s hand-offs to other binaries (`vdp vaultspeed ...`) are not commands here.
        Command::Core(Core::External(external)) => Cli::command()
            .error(
                clap::error::ErrorKind::InvalidSubcommand,
                format!(
                    "unrecognized subcommand '{}'",
                    external
                        .first()
                        .map_or_else(String::new, |a| a.to_string_lossy().into_owned())
                ),
            )
            .exit(),
        command => vdp_release_ui_cli::run_command(&global, command, &vaultspeed::extensions),
    }
}
