use std::process::ExitCode;

use clap::CommandFactory as _;
use vdp_cli::args::Command as Core;
use vdp_cli::{bootstrap, runtime};
use vdp_core::Outcome;
use vdp_vaultspeed_cli::args::{Cli, Command};
use vdp_vaultspeed_cli::commands::vaultspeed;

fn main() -> ExitCode {
    let cli = Cli::try_parse_faithful(std::env::args_os()).unwrap_or_else(|error| error.exit());
    let global = cli.global.clone();
    let log_profile = cli.log_profile();
    runtime::run(
        runtime::RunContext {
            program: "vdp-vaultspeed",
            global: &global,
            log_profile,
        },
        || run(cli),
    )
}

fn run(cli: Cli) -> anyhow::Result<Outcome> {
    let Cli {
        mut global,
        command,
        ..
    } = cli;
    match command {
        Command::Vaultspeed(args) => {
            // `$TARGET_BRANCH` (the framework's CI) names the environment when `--env` does not.
            let env_override = vaultspeed::environment_override(&global)?;
            global.environment = env_override.environment;
            let ctx = bootstrap::context(&global, &std::env::current_dir()?).map_err(|error| {
                if let Some(raw) = &env_override.from_target_branch
                    && error.chain().any(|cause| {
                        matches!(
                            cause.downcast_ref::<vdp_core::CoreError>(),
                            Some(vdp_core::CoreError::UnknownEnvironment { .. })
                        )
                    })
                {
                    error.context(format!("$TARGET_BRANCH (`{raw}`)"))
                } else {
                    error
                }
            })?;
            vaultspeed::run(&ctx, &global, &args)
        }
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
        // Every other command is `vdp`'s own.
        Command::Core(command) => vdp_cli::commands::run_command(&global, command),
    }
}
