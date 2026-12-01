//! `vaultspeed history object|objects`: reads the DuckDB object history.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, SecondsFormat, Utc};
use vdp_core::present::Table;
use vdp_core::{Context, Outcome};
use vdp_vaultspeed::VaultspeedSettings;
use vdp_vaultspeed_history::{DuckDbHistory, ObjectRow, ObjectStatus, StatementRow};

use super::write_stdout;
use crate::args::{StatusFilter, VaultspeedHistoryArgs, VaultspeedHistoryCommand};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObjectScope {
    Latest,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Table,
    Json,
}

/// The history file: `--path`, else `[vaultspeed.history].path` in the framework checkout (`--framework-dir`,
/// else `[vaultspeed].project_dir`), relative to the current directory.
///
/// # Errors
///
/// An error when the `[vaultspeed]` configuration section is invalid.
pub fn history_path(
    ctx: &Context,
    framework_dir: Option<&Path>,
    explicit: Option<&Path>,
) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return Ok(ctx.cwd().join(path));
    }
    let settings: VaultspeedSettings = ctx.config().section(VaultspeedSettings::SECTION)?;
    let root = ctx
        .cwd()
        .join(framework_dir.unwrap_or(&settings.project_dir));
    Ok(root.join(&settings.history.path))
}

/// Runs a `vaultspeed history` command against the DuckDB file of the selected environment.
///
/// # Errors
///
/// An error when the configuration is invalid, there is no history file yet (it is written by applying `deploy` runs),
/// the file cannot be opened, or the query fails.
pub fn run(
    ctx: &Context,
    framework_dir: Option<&Path>,
    args: &VaultspeedHistoryArgs,
) -> Result<Outcome> {
    let path = history_path(ctx, framework_dir, args.path.as_deref())?;
    if !path.is_file() {
        bail!(
            "no object history at {} (it is written by applying `vaultspeed deploy` runs; --path names another file)",
            path.display()
        );
    }
    let history = DuckDbHistory::open_read_only(&path)
        .with_context(|| format!("opening the object history {}", path.display()))?;
    let environment = ctx.environment().to_string();
    let format = if args.json {
        OutputFormat::Json
    } else {
        OutputFormat::Table
    };
    match &args.command {
        VaultspeedHistoryCommand::Object { identifier, all } => {
            let scope = if *all {
                ObjectScope::All
            } else {
                ObjectScope::Latest
            };
            object(&history, &environment, identifier, scope, format)
        }
        VaultspeedHistoryCommand::Objects { status } => {
            objects(&history, &environment, *status, format)
        }
    }
}

fn object(
    history: &DuckDbHistory,
    environment: &str,
    identifier: &str,
    scope: ObjectScope,
    format: OutputFormat,
) -> Result<Outcome> {
    if scope == ObjectScope::All {
        let lifespans = history.lifespans(environment, identifier)?;
        print_objects(&lifespans, format)?;
        return Ok(found(!lifespans.is_empty(), environment, identifier));
    }
    let statements = history.lifespan(environment, identifier)?;
    let rendered = match format {
        OutputFormat::Json => format!("{}\n", serde_json::to_string_pretty(&statements)?),
        OutputFormat::Table if !statements.is_empty() => statements_table(&statements),
        OutputFormat::Table => String::new(),
    };
    if !rendered.is_empty() {
        let _ = write_stdout(&rendered)?;
    }
    Ok(found(!statements.is_empty(), environment, identifier))
}

fn found(any: bool, environment: &str, identifier: &str) -> Outcome {
    if any {
        return Outcome::Success;
    }
    tracing::warn!("no object named {identifier} in the {environment} history");
    Outcome::Failures
}

fn objects(
    history: &DuckDbHistory,
    environment: &str,
    status: Option<StatusFilter>,
    format: OutputFormat,
) -> Result<Outcome> {
    let status = status.map(|s| match s {
        StatusFilter::Live => ObjectStatus::Live,
        StatusFilter::Dropped => ObjectStatus::Dropped,
    });
    print_objects(&history.objects(environment, status)?, format)?;
    Ok(Outcome::Success)
}

fn print_objects(objects: &[ObjectRow], format: OutputFormat) -> Result<()> {
    let rendered = match format {
        OutputFormat::Json => format!("{}\n", serde_json::to_string_pretty(objects)?),
        OutputFormat::Table if !objects.is_empty() => objects_table(objects),
        OutputFormat::Table => return Ok(()),
    };
    let _ = write_stdout(&rendered)?;
    Ok(())
}

fn time(value: Option<DateTime<Utc>>) -> String {
    value.map_or_else(
        || "-".to_owned(),
        |t| t.to_rfc3339_opts(SecondsFormat::Secs, true),
    )
}

fn statements_table(statements: &[StatementRow]) -> String {
    let rows = statements.iter().map(|s| {
        [
            time(Some(s.run_time)),
            format!("{}/{}", s.operation, s.statement_kind),
            s.identifier.clone().unwrap_or_else(|| "-".into()),
            s.outcome.clone(),
            s.rows_affected
                .map_or_else(|| "-".into(), |n| n.to_string()),
            s.duration_ms
                .map_or_else(|| "-".into(), |n| format!("{n} ms")),
        ]
    });
    Table::new([
        "run_time",
        "operation",
        "identifier",
        "outcome",
        "rows",
        "duration",
    ])
    .rows(rows)
    .render()
}

fn objects_table(objects: &[ObjectRow]) -> String {
    let rows = objects.iter().map(|o| {
        [
            o.object_id.to_string(),
            o.object_type.clone(),
            o.identifier.clone(),
            o.first_identifier.clone(),
            o.status.clone(),
            o.origin.clone(),
            time(o.created_at),
            time(o.ended_at),
        ]
    });
    Table::new([
        "id",
        "type",
        "identifier",
        "first_identifier",
        "status",
        "origin",
        "created",
        "ended",
    ])
    .rows(rows)
    .render()
}
