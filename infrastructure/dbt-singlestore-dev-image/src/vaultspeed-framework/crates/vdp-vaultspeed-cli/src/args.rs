//! Command line of `vdp-vaultspeed`: `vdp`'s global options and commands, plus `vaultspeed`.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::{ArgMatches, Args, FromArgMatches, Parser, Subcommand};
use vdp_cli::args::Command as CoreCommand;
use vdp_cli::args::GlobalArgs;
use vdp_cli::runtime::LogProfile;

use crate::help;

const VAULTSPEED: &str = "vaultspeed";

/// The `vdp-vaultspeed` command line: the [`GlobalArgs`] every command shares, and one [`Command`].
#[derive(Debug, Parser)]
#[command(
    name = "vdp-vaultspeed",
    version,
    about = "The vdp toolkit plus `vaultspeed`: VaultSpeed deployments, history and releases",
    long_about = help::ROOT_LONG_ABOUT,
    after_long_help = help::ROOT_AFTER_LONG_HELP
)]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalArgs,

    #[command(subcommand)]
    pub command: Command,
}

impl Cli {
    /// `dbt` output is the engine's own: the wrapper logs less.
    pub const fn is_wrapper(&self) -> bool {
        matches!(&self.command, Command::Core(CoreCommand::Dbt { .. }))
    }

    /// How this command logs: [`LogProfile::Wrapper`] for `dbt`, whose output is dbt's own.
    pub const fn log_profile(&self) -> LogProfile {
        if self.is_wrapper() {
            LogProfile::Wrapper
        } else {
            LogProfile::Command
        }
    }

    /// Parses `argv` (program name first) so that everything after the `dbt` command reaches dbt exactly as typed
    /// (see [`vdp_cli::args::parse_faithful`]).
    ///
    /// # Errors
    ///
    /// clap's error for arguments it refuses.
    pub fn try_parse_faithful<I, T>(argv: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        vdp_cli::args::parse_faithful(argv, |cli: &mut Self| match &mut cli.command {
            Command::Core(core) => core.dbt_args_mut(),
            Command::Vaultspeed(_) => None,
        })
    }
}

/// `vaultspeed`, or any command of `vdp`.
///
/// Written out instead of `#[command(flatten)]`: `vdp`'s command enum ends in an external subcommand (the hand-off
/// of `vdp vaultspeed ...`), and clap's derive for a flattened enum would route every subcommand name into
/// that fallback, including `vaultspeed`.
#[derive(Debug)]
pub enum Command {
    /// VaultSpeed deployments: PML and generations to SingleStore and Airflow
    Vaultspeed(VaultspeedArgs),
    /// Every command of `vdp`. The release hub (`release serve`, with the VaultSpeed extension) is `vdp-release-ui`'s.
    Core(CoreCommand),
}

impl FromArgMatches for Command {
    fn from_arg_matches(matches: &ArgMatches) -> Result<Self, clap::Error> {
        Self::from_arg_matches_mut(&mut matches.clone())
    }

    fn from_arg_matches_mut(matches: &mut ArgMatches) -> Result<Self, clap::Error> {
        if matches.subcommand_name() == Some(VAULTSPEED)
            && let Some((_, mut sub)) = matches.remove_subcommand()
        {
            return VaultspeedArgs::from_arg_matches_mut(&mut sub).map(Self::Vaultspeed);
        }
        CoreCommand::from_arg_matches_mut(matches).map(Self::Core)
    }

    fn update_from_arg_matches(&mut self, matches: &ArgMatches) -> Result<(), clap::Error> {
        *self = Self::from_arg_matches(matches)?;
        Ok(())
    }
}

impl Subcommand for Command {
    fn augment_subcommands(command: clap::Command) -> clap::Command {
        CoreCommand::augment_subcommands(command)
            .subcommand(VaultspeedArgs::augment_args(clap::Command::new(VAULTSPEED)))
    }

    fn augment_subcommands_for_update(command: clap::Command) -> clap::Command {
        Self::augment_subcommands(command)
    }

    fn has_subcommand(name: &str) -> bool {
        name == VAULTSPEED || CoreCommand::has_subcommand(name)
    }
}

// `vdp-vaultspeed vaultspeed ...`. The environment is `--env`, else `$TARGET_BRANCH` (set by the framework's
// CI), else the usual `$DBT_DEPLOY_TARGET`/default. A plain comment, not a doc comment: the doc comment of an
// `Args` struct is the command's `about`, and it would replace the one set here.
#[derive(Debug, Args)]
#[command(
    about = help::VAULTSPEED_ABOUT,
    long_about = help::VAULTSPEED_LONG_ABOUT
)]
pub struct VaultspeedArgs {
    /// The framework checkout directory
    #[arg(
        long,
        global = true,
        env = "VDP_VAULTSPEED_DIR",
        hide_env_values = true,
        value_name = "DIR",
        long_help = help::FRAMEWORK_DIR_LONG
    )]
    pub framework_dir: Option<PathBuf>,

    #[command(subcommand)]
    pub command: VaultspeedCommand,
}

/// `vdp-vaultspeed vaultspeed ...`: what the VaultSpeed module adds.
#[derive(Debug, Subcommand)]
pub enum VaultspeedCommand {
    /// Deploy everything staged: PML first, then generations in numeric order
    #[command(
        long_about = help::DEPLOY_LONG_ABOUT,
        after_long_help = help::DEPLOY_AFTER_LONG_HELP
    )]
    Deploy(VaultspeedDeployArgs),
    /// Show what `deploy` would do, changing nothing (same as `deploy --preview`)
    #[command(
        long_about = help::PLAN_LONG_ABOUT,
        after_long_help = help::PLAN_AFTER_LONG_HELP
    )]
    Plan(VaultspeedPlanArgs),
    /// Ledger maintenance
    #[command(subcommand, long_about = help::LEDGER_LONG_ABOUT)]
    Ledger(VaultspeedLedgerCommand),
    /// Rewrite-rule tooling
    #[command(subcommand, long_about = help::RULES_LONG_ABOUT)]
    Rules(VaultspeedRulesCommand),
    /// DAG tooling
    #[command(subcommand, long_about = help::DAGS_LONG_ABOUT)]
    Dags(VaultspeedDagsCommand),
    /// Read the local object history of tables, views and procedures
    #[command(long_about = help::HISTORY_LONG_ABOUT)]
    History(VaultspeedHistoryArgs),
}

/// Options shared by `deploy` and `plan`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct VaultspeedCommonRunArgs {
    /// Only these generations; staged PML always runs
    #[arg(long, num_args = 1.., value_name = "GENERATION", long_help = help::RUN_FILES_LONG)]
    pub files: Option<Vec<String>>,

    /// Print every group's decision and every DAG diff
    #[arg(long, long_help = help::RUN_EXPLAIN_LONG)]
    pub explain: bool,

    /// Also write the full report (the plan, in preview) to this JSON file
    #[arg(long, value_name = "FILE", long_help = help::RUN_REPORT_OUT_LONG)]
    pub report_out: Option<PathBuf>,

    /// Also write a JUnit XML report (for GitLab test reports)
    #[arg(long, value_name = "FILE", long_help = help::RUN_JUNIT_LONG)]
    pub junit: Option<PathBuf>,

    /// Also write the statements that would run to this SQL file
    #[arg(long, value_name = "FILE", long_help = help::RUN_SQL_OUT_LONG)]
    pub sql_out: Option<PathBuf>,
}

/// The options of `deploy`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct VaultspeedDeployArgs {
    /// Use only the JSONL ledger and no database or Vault (needs --preview)
    #[arg(long, requires = "preview", long_help = help::RUN_OFFLINE_LONG)]
    pub offline: bool,

    /// Plan and render without changing anything
    #[arg(long, visible_alias = "dry-run", long_help = help::RUN_PREVIEW_LONG)]
    pub preview: bool,

    #[command(flatten)]
    pub common: VaultspeedCommonRunArgs,
}

/// The options of `plan`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct VaultspeedPlanArgs {
    /// Use only the JSONL ledger and no database or Vault
    #[arg(long, long_help = help::PLAN_OFFLINE_LONG)]
    pub offline: bool,

    #[command(flatten)]
    pub common: VaultspeedCommonRunArgs,
}

/// `vaultspeed ledger ...`: ledger maintenance.
#[derive(Debug, Subcommand)]
pub enum VaultspeedLedgerCommand {
    /// Seed the ledger from the legacy `vaultspeed/deployed` files
    #[command(
        long_about = help::LEDGER_IMPORT_LONG_ABOUT,
        after_long_help = help::LEDGER_IMPORT_AFTER_LONG_HELP
    )]
    Import {
        /// Use only the JSONL ledger and no database or Vault
        #[arg(long, long_help = help::LEDGER_IMPORT_OFFLINE_LONG)]
        offline: bool,
        /// Import even when the ledger already has entries
        #[arg(long, long_help = help::LEDGER_IMPORT_FORCE_LONG)]
        force: bool,
    },
    /// Summarise the ledger
    #[command(
        long_about = help::LEDGER_STATS_LONG_ABOUT,
        after_long_help = help::LEDGER_STATS_AFTER_LONG_HELP
    )]
    Stats {
        /// Use only the JSONL ledger and no database or Vault
        #[arg(long, long_help = help::LEDGER_STATS_OFFLINE_LONG)]
        offline: bool,
    },
}

/// Which kind of artifact the rewrite rules are tried on.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum RuleArtifact {
    /// Data definition: split, comments stripped (unless SHARD KEY hints), DDL rules
    Ddl,
    /// Load procedures and views: split, ETL rules
    Etl,
}

/// `vaultspeed rules ...`: rewrite-rule tooling.
#[derive(Debug, Subcommand)]
pub enum VaultspeedRulesCommand {
    /// Show how the pipeline splits, rewrites and classifies a SQL file
    #[command(
        long_about = help::RULES_TEST_LONG_ABOUT,
        after_long_help = help::RULES_TEST_AFTER_LONG_HELP
    )]
    Test {
        /// The SQL file to run through the pipeline
        #[arg(value_name = "FILE", long_help = help::RULES_TEST_FILE_LONG)]
        file: PathBuf,
        /// Pipeline and rules to use
        #[arg(
            long,
            value_enum,
            default_value = "ddl",
            long_help = help::RULES_TEST_ARTIFACT_LONG
        )]
        artifact: RuleArtifact,
    },
}

/// `vaultspeed dags ...`: DAG tooling.
#[derive(Debug, Subcommand)]
pub enum VaultspeedDagsCommand {
    /// Render the DAGs of an FMC zip, a directory or a `.py` file and print the diffs
    #[command(
        long_about = help::DAGS_RENDER_LONG_ABOUT,
        after_long_help = help::DAGS_RENDER_AFTER_LONG_HELP
    )]
    Render {
        /// An FMC zip, a directory or a `.py` file
        #[arg(value_name = "PATH", long_help = help::DAGS_RENDER_PATH_LONG)]
        path: PathBuf,
        /// SingleStore host for the dataset URIs
        #[arg(
            long,
            env = "SINGLESTORE_HOST",
            hide_env_values = true,
            value_name = "HOST",
            long_help = help::DAGS_RENDER_HOST_LONG
        )]
        host: Option<String>,
    },
}

/// `vaultspeed history ...`: reads the DuckDB file of the selected environment's objects.
#[derive(Debug, Args)]
pub struct VaultspeedHistoryArgs {
    /// The history file to read
    #[arg(long, global = true, value_name = "FILE", long_help = help::HISTORY_PATH_LONG)]
    pub path: Option<PathBuf>,

    /// Print JSON instead of a table
    #[arg(long, global = true, long_help = help::HISTORY_JSON_LONG)]
    pub json: bool,

    #[command(subcommand)]
    pub command: VaultspeedHistoryCommand,
}

/// `vaultspeed history ...`: reading the object history.
#[derive(Debug, Subcommand)]
pub enum VaultspeedHistoryCommand {
    /// The statements that changed an object, oldest first
    #[command(
        long_about = help::HISTORY_OBJECT_LONG_ABOUT,
        after_long_help = help::HISTORY_OBJECT_AFTER_LONG_HELP
    )]
    Object {
        /// `database.name`
        #[arg(value_name = "IDENTIFIER", long_help = help::HISTORY_OBJECT_IDENTIFIER_LONG)]
        identifier: String,
        /// List every lifespan that used the name
        #[arg(long, long_help = help::HISTORY_OBJECT_ALL_LONG)]
        all: bool,
    },
    /// The objects of the environment
    #[command(
        long_about = help::HISTORY_OBJECTS_LONG_ABOUT,
        after_long_help = help::HISTORY_OBJECTS_AFTER_LONG_HELP
    )]
    Objects {
        /// Only live or only dropped objects
        #[arg(long, value_enum, long_help = help::HISTORY_OBJECTS_STATUS_LONG)]
        status: Option<StatusFilter>,
    },
}

/// Which objects `history objects` lists: only live or only dropped ones.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum StatusFilter {
    /// Objects that exist
    Live,
    /// Objects that were dropped
    Dropped,
}

#[cfg(test)]
mod tests {
    use vdp_core::Environment;

    use super::*;

    #[test]
    fn parses_existing_and_new_global_flags_before_and_after_subcommand() {
        let vs_before = Cli::try_parse_from([
            "vdp-vaultspeed",
            "--env",
            "ABT",
            "--no-vault",
            "-v",
            "--log-json",
            "/tmp/vs.json",
            "vaultspeed",
            "deploy",
            "--preview",
        ])
        .unwrap();
        assert_eq!(vs_before.global.environment, Some(Environment::ABT));
        assert!(vs_before.global.no_vault);
        assert!(vs_before.global.verbose);
        assert_eq!(
            vs_before.global.log_json,
            Some(PathBuf::from("/tmp/vs.json"))
        );
        assert!(matches!(vs_before.command, Command::Vaultspeed(_)));

        let vs_after = Cli::try_parse_from([
            "vdp-vaultspeed",
            "vaultspeed",
            "--framework-dir",
            "/tmp/fw",
            "plan",
            "-q",
            "--log-json",
            "/tmp/after.json",
            "--env",
            "CBT",
        ])
        .unwrap();
        assert_eq!(vs_after.global.environment, Some(Environment::CBT));
        assert!(vs_after.global.quiet);
        assert_eq!(
            vs_after.global.log_json,
            Some(PathBuf::from("/tmp/after.json"))
        );
        let Command::Vaultspeed(vs) = vs_after.command else {
            panic!("expected Vaultspeed subcommand");
        };
        assert_eq!(vs.framework_dir, Some(PathBuf::from("/tmp/fw")));

        let core_after = Cli::try_parse_from([
            "vdp-vaultspeed",
            "env",
            "show",
            "-v",
            "--log-json",
            "/tmp/core.json",
        ])
        .unwrap();
        assert!(core_after.global.verbose);
        assert_eq!(
            core_after.global.log_json,
            Some(PathBuf::from("/tmp/core.json"))
        );
        assert!(matches!(core_after.command, Command::Core(_)));
    }

    #[test]
    fn runtime_exit_maps_outcomes_for_vaultspeed_binary() {
        assert_eq!(
            vdp_cli::runtime::exit_code("vdp-vaultspeed", Ok(vdp_core::Outcome::Success)),
            0
        );
        assert_eq!(
            vdp_cli::runtime::exit_code("vdp-vaultspeed", Ok(vdp_core::Outcome::Failures)),
            1
        );
        assert_eq!(
            vdp_cli::runtime::exit_code("vdp-vaultspeed", Err(anyhow::anyhow!("boom"))),
            2
        );
    }

    /// Everything after `dbt` is dbt's, exactly as typed (also options `vdp` knows, such as `--target`); options
    /// before it are `vdp`'s. Other commands parse as before.
    #[test]
    fn dbt_gets_its_arguments_as_typed() {
        let cli = Cli::try_parse_faithful([
            "vdp-vaultspeed",
            "--env",
            "ABT",
            "dbt",
            "--target",
            "prd",
            "-q",
            "build",
        ])
        .unwrap();
        assert_eq!(cli.global.environment, Some(Environment::ABT));
        assert!(!cli.global.quiet, "-q after dbt is dbt's");
        assert_eq!(cli.log_profile(), LogProfile::Wrapper);
        let Command::Core(CoreCommand::Dbt { args }) = cli.command else {
            panic!("expected dbt");
        };
        assert_eq!(args, ["--target", "prd", "-q", "build"]);

        let vs = Cli::try_parse_faithful(["vdp-vaultspeed", "vaultspeed", "plan", "--env", "CBT"])
            .unwrap();
        assert_eq!(vs.global.environment, Some(Environment::CBT));
        assert_eq!(vs.log_profile(), LogProfile::Command);
        assert!(matches!(vs.command, Command::Vaultspeed(_)));
    }

    #[test]
    fn deploy_dry_run_is_alias_of_preview_and_shown_in_help() {
        use clap::CommandFactory;

        let dry_run = Cli::try_parse_from(["vdp-vaultspeed", "vaultspeed", "deploy", "--dry-run"])
            .expect("--dry-run parses");
        let preview = Cli::try_parse_from(["vdp-vaultspeed", "vaultspeed", "deploy", "--preview"])
            .expect("--preview parses");

        let Command::Vaultspeed(VaultspeedArgs {
            command: VaultspeedCommand::Deploy(dry_run_args),
            ..
        }) = dry_run.command
        else {
            panic!("expected vaultspeed deploy command");
        };
        let Command::Vaultspeed(VaultspeedArgs {
            command: VaultspeedCommand::Deploy(preview_args),
            ..
        }) = preview.command
        else {
            panic!("expected vaultspeed deploy command");
        };
        assert!(dry_run_args.preview);
        assert_eq!(dry_run_args, preview_args);

        let mut cmd = Cli::command();
        let deploy = cmd
            .find_subcommand_mut("vaultspeed")
            .expect("vaultspeed subcommand")
            .find_subcommand_mut("deploy")
            .expect("deploy subcommand");
        let help = deploy.render_long_help().to_string();
        assert!(
            help.contains("--preview"),
            "help missing --preview:\n{help}"
        );
        assert!(
            help.contains("[alias: --dry-run]"),
            "help missing visible alias:\n{help}"
        );
    }

    #[test]
    fn discovery_error_renders_path_and_cause_once_under_alternate() {
        let discovery =
            vdp_vaultspeed::engine::EngineError::from(vdp_vaultspeed::sources::SourceError::Io {
                path: PathBuf::from("/restricted/01_init.sql"),
                source: std::io::Error::from_raw_os_error(13),
            });
        assert_eq!(
            format!("{:#}", anyhow::Error::new(discovery)),
            "source discovery failed: /restricted/01_init.sql: Permission denied (os error 13)"
        );
    }
    /// Every command of the built command tree, with the path that names it in a failure.
    fn walk<'a>(
        command: &'a clap::Command,
        path: &str,
        visit: &mut impl FnMut(&str, &'a clap::Command),
    ) {
        visit(path, command);
        for sub in command.get_subcommands() {
            if sub.is_hide_set() || sub.get_name() == "help" {
                continue;
            }
            walk(sub, &format!("{path} {}", sub.get_name()), visit);
        }
    }

    fn built() -> clap::Command {
        use clap::CommandFactory as _;

        let mut command = Cli::command();
        command.build();
        command
    }

    #[test]
    fn the_command_tree_is_valid() {
        use clap::CommandFactory as _;

        Cli::command().debug_assert();
    }

    #[test]
    fn every_command_and_option_has_help_text() {
        let root = built();
        let mut problems = std::collections::BTreeSet::new();
        walk(&root, "vdp-vaultspeed", &mut |path, command| {
            if command.get_about().is_none() {
                problems.insert(format!("`{path}` has no about"));
            }
            if command.get_long_about().is_none() {
                problems.insert(format!("`{path}` has no long_about"));
            }
            let leaf = !command.has_subcommands();
            let examples = command
                .get_after_long_help()
                .is_some_and(|text| text.to_string().contains("Examples:"));
            if leaf && !examples {
                problems.insert(format!("`{path}` has no \"Examples:\" in after_long_help"));
            }
            for arg in command.get_arguments() {
                let builtin = matches!(arg.get_id().as_str(), "help" | "version");
                if !arg.is_hide_set() && !builtin && arg.get_help().is_none() {
                    problems.insert(format!("`{path}`: `{}` has no help", arg.get_id()));
                }
            }
        });
        assert!(
            problems.is_empty(),
            "help text is missing:\n{}",
            problems.into_iter().collect::<Vec<_>>().join("\n")
        );
    }

    #[test]
    fn help_lines_stay_within_100_columns() {
        let root = built();
        let mut wide = Vec::new();
        walk(&root, "vdp-vaultspeed", &mut |path, command| {
            for (kind, text) in [
                ("-h", command.clone().render_help().to_string()),
                ("--help", command.clone().render_long_help().to_string()),
            ] {
                for line in text.lines().filter(|l| l.chars().count() > 100) {
                    wide.push(format!("`{path} {kind}`: {line}"));
                }
            }
        });
        assert!(
            wide.is_empty(),
            "lines over 100 columns:\n{}",
            wide.join("\n")
        );
    }

    #[test]
    fn the_vaultspeed_command_keeps_its_own_about() {
        let root = built();
        let vaultspeed = root
            .find_subcommand(VAULTSPEED)
            .expect("vaultspeed command");
        let about = vaultspeed.get_about().expect("about").to_string();
        assert!(about.starts_with("VaultSpeed deployments"), "{about}");
        let long = vaultspeed.get_long_about().expect("long_about").to_string();
        assert!(long.contains("$TARGET_BRANCH"), "{long}");
    }

    #[test]
    fn deploy_offline_requires_preview_and_plan_rejects_preview() {
        assert!(
            Cli::try_parse_from(["vdp-vaultspeed", "vaultspeed", "deploy", "--offline"]).is_err(),
            "deploy --offline without --preview must be rejected"
        );
        assert!(
            Cli::try_parse_from(["vdp-vaultspeed", "vaultspeed", "plan", "--preview"]).is_err(),
            "plan --preview must be rejected"
        );
        let deploy = Cli::try_parse_from([
            "vdp-vaultspeed",
            "vaultspeed",
            "deploy",
            "--offline",
            "--preview",
            "--sql-out",
            "out.sql",
        ])
        .unwrap();
        let Command::Vaultspeed(VaultspeedArgs {
            command: VaultspeedCommand::Deploy(args),
            ..
        }) = deploy.command
        else {
            panic!("expected deploy");
        };
        assert!(args.offline);
        assert!(args.preview);
        assert_eq!(args.common.sql_out, Some(PathBuf::from("out.sql")));

        let plan = Cli::try_parse_from([
            "vdp-vaultspeed",
            "vaultspeed",
            "plan",
            "--offline",
            "--sql-out",
            "plan.sql",
        ])
        .unwrap();
        let Command::Vaultspeed(VaultspeedArgs {
            command: VaultspeedCommand::Plan(args),
            ..
        }) = plan.command
        else {
            panic!("expected plan");
        };
        assert!(args.offline);
        assert_eq!(args.common.sql_out, Some(PathBuf::from("plan.sql")));
    }

    #[test]
    fn sensitive_env_args_hide_env_values() {
        let root = built();
        let vs = root.find_subcommand(VAULTSPEED).unwrap();
        let framework_dir = vs
            .get_arguments()
            .find(|a| a.get_id() == "framework_dir")
            .unwrap();
        assert!(framework_dir.is_hide_env_values_set());
        let render = vs
            .find_subcommand("dags")
            .unwrap()
            .find_subcommand("render")
            .unwrap();
        let host = render
            .get_arguments()
            .find(|a| a.get_id() == "host")
            .unwrap();
        assert!(host.is_hide_env_values_set());
    }
}
