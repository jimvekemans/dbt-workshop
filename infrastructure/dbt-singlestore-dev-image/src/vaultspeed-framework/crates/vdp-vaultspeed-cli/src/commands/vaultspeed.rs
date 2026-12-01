//! `vdp-vaultspeed vaultspeed deploy|plan|ledger|rules|dags|history`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use similar::TextDiff;
use vdp_core::{Context, Environment, Outcome};
use vdp_vaultspeed::ledger::LegacyImporter;
use vdp_vaultspeed::report::{ConsoleVerbosity, ReportSink};
use vdp_vaultspeed::sources::{SourceFile, load_path};
use vdp_vaultspeed::wiring::{
    self, EngineInputs, LedgerOptions, Project, ReportSinkOptions, RunOptions,
};
use vdp_vaultspeed_dags::{DagDocument, DagNamer, VaultSpeedDagNamer};
use vdp_vaultspeed_domain::{
    ChangeRecorder, NoHistory, ObjectRef, RelPath, RunId, RunMode, RunReport,
};
use vdp_vaultspeed_history::DuckDbHistory;

use vdp_cli::args::GlobalArgs;

use super::{history, write_stdout};
use crate::args::{
    RuleArtifact, VaultspeedArgs, VaultspeedCommand, VaultspeedCommonRunArgs,
    VaultspeedDagsCommand, VaultspeedLedgerCommand, VaultspeedRulesCommand,
};
use crate::bootstrap::{self as infra, AirflowNeed, Connectivity, VaultUse};

/// Environment selected before `vdp_cli::bootstrap::context` runs, recording whether `$TARGET_BRANCH`
/// supplied it so an unknown environment error names `$TARGET_BRANCH` instead of `--env`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvOverride {
    pub environment: Option<Environment>,
    pub from_target_branch: Option<String>,
}

/// `--env` wins; otherwise `$TARGET_BRANCH`, which the framework's CI sets to the environment branch.
///
/// # Errors
///
/// An error when `$TARGET_BRANCH` is set but is not a syntactically valid environment name.
pub fn environment_override(global: &GlobalArgs) -> Result<EnvOverride> {
    if global.environment.is_some() {
        return Ok(EnvOverride {
            environment: global.environment,
            from_target_branch: None,
        });
    }
    match std::env::var("TARGET_BRANCH") {
        Ok(value) if !value.trim().is_empty() => Ok(EnvOverride {
            environment: Some(
                value
                    .parse()
                    .with_context(|| format!("$TARGET_BRANCH (`{value}`)"))?,
            ),
            from_target_branch: Some(value),
        }),
        _ => Ok(EnvOverride {
            environment: None,
            from_target_branch: None,
        }),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImportForce {
    RefuseNonEmpty,
    OverwriteExisting,
}

#[derive(Debug, Clone, Copy)]
struct DeployRequest<'a> {
    mode: RunMode,
    connectivity: Connectivity,
    vault: VaultUse,
    common: &'a VaultspeedCommonRunArgs,
}

fn connectivity(offline: bool) -> Connectivity {
    if offline {
        Connectivity::Offline
    } else {
        Connectivity::Online
    }
}

/// Runs a `vaultspeed` command in a context made for the environment [`environment_override`] gave.
///
/// # Errors
///
/// An error when dbt-only flags are passed, the framework checkout cannot be set up, the
/// infrastructure cannot be reached, report writing fails, or the command fails. A run that applies
/// with failures is not an error: it is the [`Outcome`].
pub fn run(ctx: &Context, global: &GlobalArgs, args: &VaultspeedArgs) -> Result<Outcome> {
    if global.target.is_some() || global.profiles_dir.is_some() {
        bail!("--target and --profiles-dir are dbt options and cannot be used with `vaultspeed`");
    }
    if let VaultspeedCommand::History(history_args) = &args.command {
        return history::run(ctx, args.framework_dir.as_deref(), history_args);
    }
    let project = infra::project(ctx, args.framework_dir.as_deref())?;
    let vault = if global.no_vault {
        VaultUse::Skip
    } else {
        VaultUse::Login
    };
    let environment = ctx.environment();
    match &args.command {
        VaultspeedCommand::Deploy(run) => deploy(
            ctx,
            &project,
            DeployRequest {
                mode: if run.preview {
                    RunMode::Preview
                } else {
                    RunMode::Apply
                },
                connectivity: connectivity(run.offline),
                vault,
                common: &run.common,
            },
        ),
        VaultspeedCommand::Plan(run) => deploy(
            ctx,
            &project,
            DeployRequest {
                mode: RunMode::Preview,
                connectivity: connectivity(run.offline),
                vault,
                common: &run.common,
            },
        ),
        VaultspeedCommand::Ledger(VaultspeedLedgerCommand::Import { offline, force }) => {
            let force = if *force {
                ImportForce::OverwriteExisting
            } else {
                ImportForce::RefuseNonEmpty
            };
            ledger_import(
                ctx,
                &project,
                environment,
                connectivity(*offline),
                vault,
                force,
            )
        }
        VaultspeedCommand::Ledger(VaultspeedLedgerCommand::Stats { offline }) => {
            ledger_stats(ctx, &project, environment, connectivity(*offline), vault)
        }
        VaultspeedCommand::Rules(VaultspeedRulesCommand::Test { file, artifact }) => {
            rules_test(&project, environment, &ctx.cwd().join(file), *artifact)
        }
        VaultspeedCommand::Dags(VaultspeedDagsCommand::Render { path, host }) => {
            dags_render(&project, &ctx.cwd().join(path), environment, host.clone())
        }
        VaultspeedCommand::History(_) => unreachable!("handled above"),
    }
}

fn deploy_infrastructure_options(
    environment: Environment,
    connectivity: Connectivity,
    vault: VaultUse,
    mode: RunMode,
) -> infra::InfrastructureOptions {
    let airflow = match (connectivity, mode) {
        (Connectivity::Online, RunMode::Apply) => AirflowNeed::Use,
        _ => AirflowNeed::Skip,
    };
    infra::InfrastructureOptions {
        environment,
        connectivity,
        vault,
        mode,
        airflow,
    }
}

fn build_report_sinks(
    ctx: &Context,
    project: &Project,
    common: &VaultspeedCommonRunArgs,
) -> Vec<Box<dyn ReportSink>> {
    wiring::report_sinks(
        project,
        ReportSinkOptions {
            verbosity: if common.explain {
                ConsoleVerbosity::Explain
            } else {
                ConsoleVerbosity::Summary
            },
            report_out: common.report_out.as_ref().map(|p| ctx.cwd().join(p)),
            junit: common.junit.as_ref().map(|p| ctx.cwd().join(p)),
            sql_out: common.sql_out.as_ref().map(|p| ctx.cwd().join(p)),
        },
    )
}

fn deploy(ctx: &Context, project: &Project, request: DeployRequest<'_>) -> Result<Outcome> {
    let DeployRequest {
        mode,
        connectivity,
        vault,
        common,
    } = request;
    let environment = ctx.environment();
    if connectivity == Connectivity::Offline && !mode.is_preview() {
        bail!("--offline cannot apply changes; use `vdp vaultspeed plan` or `--preview`");
    }
    let resolved = infra::infrastructure(
        ctx,
        project,
        deploy_infrastructure_options(environment, connectivity, vault, mode),
    )?;
    let options = RunOptions {
        environment,
        mode,
        only: common.files.clone(),
        git_sha: std::env::var("CI_COMMIT_SHA").ok(),
    };
    let engine = wiring::engine_with_history(
        project,
        EngineInputs {
            options: &options,
            infra: &resolved.infra,
            history: open_history(project, mode, connectivity),
        },
    )?;
    let mut report = engine.new_report();
    let run_result = engine.run_into(&mut report);
    let write_result = write_reports(&report, &build_report_sinks(ctx, project, common));
    if let Err(run_err) = run_result {
        return Err(run_err.into());
    }
    write_result?;
    Ok(if report.has_failures() {
        Outcome::Failures
    } else {
        Outcome::Success
    })
}

/// The object history of an applying run: the DuckDB file when `[vaultspeed.history].enabled`. A preview or an
/// offline run records nothing, and a history that cannot be opened is a warning: it never blocks a deployment.
fn open_history(
    project: &Project,
    mode: RunMode,
    connectivity: Connectivity,
) -> Arc<dyn ChangeRecorder> {
    if mode.is_preview() || connectivity == Connectivity::Offline || !project.config.history.enabled
    {
        return Arc::new(NoHistory);
    }
    let path = project.history_path();
    match DuckDbHistory::open(&path) {
        Ok(history) => Arc::new(history),
        Err(error) => {
            tracing::warn!(
                path = %path.display(),
                error = %vdp_core::display_chain(&error),
                "object history unavailable; continuing without it"
            );
            Arc::new(NoHistory)
        }
    }
}

fn write_reports(report: &RunReport, sinks: &[Box<dyn ReportSink>]) -> Result<()> {
    let mut failures = Vec::new();
    for sink in sinks {
        match sink.write(report) {
            Ok(paths) => paths
                .iter()
                .for_each(|p| tracing::info!(path = %p.display(), "report written")),
            Err(error) => {
                let chain = vdp_core::display_chain(&error);
                tracing::error!(error = %chain, "could not write report");
                failures.push(chain);
            }
        }
    }
    if !failures.is_empty() {
        bail!("writing reports failed: {}", failures.join("; "));
    }
    Ok(())
}

fn ledger_import(
    ctx: &Context,
    project: &Project,
    environment: Environment,
    connectivity: Connectivity,
    vault: VaultUse,
    force: ImportForce,
) -> Result<Outcome> {
    let resolved = infra::infrastructure(
        ctx,
        project,
        infra::InfrastructureOptions {
            environment,
            connectivity,
            vault,
            mode: RunMode::Apply,
            airflow: AirflowNeed::Skip,
        },
    )?;
    let ledger = &resolved.infra.ledger;
    let existing = ledger.last_sequence()?;
    if existing > 0 && force == ImportForce::RefuseNonEmpty {
        bail!(
            "the {environment} ledger already has {existing} entries; pass --force to import anyway"
        );
    }
    let default_db = project.config.environment(environment).database;
    let stats = LegacyImporter::default()
        .with_default_database(default_db)
        .import(
            &project.layout.deployed_dir(),
            &RunId::from_string(format!("legacy-import-{}", RunId::generate())),
            ledger.as_ref(),
        )?;
    let mut out = String::new();
    for (artifact, files) in &stats.files {
        let _ = writeln!(
            out,
            "{artifact}: {files} files, {} statements imported",
            stats.statements.get(artifact).unwrap_or(&0)
        );
    }
    let _ = write_stdout(&out)?;
    Ok(Outcome::Success)
}

fn ledger_stats(
    ctx: &Context,
    project: &Project,
    environment: Environment,
    connectivity: Connectivity,
    vault: VaultUse,
) -> Result<Outcome> {
    let ledger: Arc<dyn vdp_vaultspeed::ledger::Ledger> = match connectivity {
        Connectivity::Offline => wiring::ledger(
            project,
            LedgerOptions {
                environment,
                session: None,
                mode: RunMode::Preview,
            },
        )?,
        Connectivity::Online => {
            infra::infrastructure(
                ctx,
                project,
                infra::InfrastructureOptions {
                    environment,
                    connectivity,
                    vault,
                    mode: RunMode::Preview,
                    airflow: AirflowNeed::Skip,
                },
            )?
            .infra
            .ledger
        }
    };
    let entries = ledger.entries()?;
    let mut by_outcome: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_source: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in &entries {
        *by_outcome.entry(entry.outcome.as_str()).or_default() += 1;
        *by_source.entry(entry.source.as_str()).or_default() += 1;
    }
    let mut out = format!(
        "{environment} ledger: {} entries (last sequence {})\n",
        entries.len(),
        ledger.last_sequence()?
    );
    for (outcome, count) in by_outcome {
        let _ = writeln!(out, "  {outcome:<10} {count}");
    }
    out.push_str("by source:\n");
    for (source, count) in by_source {
        let _ = writeln!(out, "  {source:<24} {count}");
    }
    let _ = write_stdout(&out)?;
    Ok(Outcome::Success)
}

fn rules_test(
    project: &Project,
    environment: Environment,
    file: &Path,
    artifact: RuleArtifact,
) -> Result<Outcome> {
    let pipelines = wiring::pipelines_for(project, environment)?;
    let pipeline = match artifact {
        RuleArtifact::Ddl => &pipelines.ddl,
        RuleArtifact::Etl => &pipelines.etl,
    };
    let bytes = fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "input.sql".into());
    let rel = RelPath::try_new(&name).unwrap_or_else(|_| RelPath::new("input.sql"));
    let decoded = SourceFile::decode(rel, &bytes);
    for (index, statement) in pipeline.statements(&decoded.content)?.iter().enumerate() {
        let diff = TextDiff::from_lines(statement.raw.as_str(), statement.effective.as_str());
        let chunk = format!(
            "#{index} {} {} rules: [{}] raw {}\n{}",
            statement.kind.label(),
            statement
                .target
                .as_ref()
                .map(ObjectRef::qualified_name)
                .unwrap_or_default(),
            statement.applied_rules.join(", "),
            statement.raw_fp.short(),
            diff.unified_diff().header("raw", "effective")
        );
        if !write_stdout(&chunk)? {
            break;
        }
    }
    Ok(Outcome::Success)
}

fn dags_render(
    project: &Project,
    path: &Path,
    environment: Environment,
    host: Option<String>,
) -> Result<Outcome> {
    let files = load_path(path)?;
    let host = host.unwrap_or_else(|| format!("singlestore-rel1{}.invalid", environment.lower()));
    let pipeline = wiring::dag_pipeline(project)?;
    let context = wiring::dag_context(project, environment, &host)?;
    let namer = Arc::new(VaultSpeedDagNamer);
    let mut failed = false;
    for file in files.iter().filter(|f| f.path.has_extension("py")) {
        let name = file.path.file_name();
        match DagDocument::parse(name, &file.content).and_then(|doc| pipeline.render(doc, &context))
        {
            Ok(rendered) => {
                let target = namer.target_name(name);
                let diff = TextDiff::from_lines(file.content.as_str(), rendered.document.text());
                let chunk = format!(
                    "# {name} -> {target} [{}]\n{}",
                    rendered.applied.join(", "),
                    diff.unified_diff().header(name, &target)
                );
                if !write_stdout(&chunk)? {
                    break;
                }
            }
            Err(error) => {
                failed = true;
                tracing::error!("# {name}: {}", vdp_core::display_chain(&error));
            }
        }
    }
    Ok(if failed {
        Outcome::Failures
    } else {
        Outcome::Success
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deploy_options_map_each_field_from_its_own_source() {
        let offline_no_vault = deploy_infrastructure_options(
            Environment::PRD,
            Connectivity::Offline,
            VaultUse::Skip,
            RunMode::Preview,
        );
        assert_eq!(offline_no_vault.environment, Environment::PRD);
        assert_eq!(offline_no_vault.connectivity, Connectivity::Offline);
        assert_eq!(offline_no_vault.vault, VaultUse::Skip);
        assert_eq!(offline_no_vault.mode, RunMode::Preview);
        assert_eq!(offline_no_vault.airflow, AirflowNeed::Skip);

        let online_vault = deploy_infrastructure_options(
            Environment::LDV,
            Connectivity::Online,
            VaultUse::Login,
            RunMode::Apply,
        );
        assert_eq!(online_vault.environment, Environment::LDV);
        assert_eq!(online_vault.connectivity, Connectivity::Online);
        assert_eq!(online_vault.vault, VaultUse::Login);
        assert_eq!(online_vault.mode, RunMode::Apply);
        assert_eq!(online_vault.airflow, AirflowNeed::Use);
    }
}
