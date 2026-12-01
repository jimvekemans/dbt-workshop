use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use crate::history::NoHistory;
use crate::ledger::{LedgerError, LedgerWriter};
use chrono::{DateTime, Utc};
use thiserror::Error;
use vdp_db::DbError;
use vdp_vaultspeed_domain::{
    AlterOp, ChangeEvent, ChangeOutcome, ChangeRecorder, Decision, GroupReport, LedgerEntry,
    LedgerOutcome, ObjectKey, PlannedGroup, RunId, SkipReason, SourcePlan, Statement,
    StatementKind, StatementOutcome, StatementReport,
};

use crate::executor::{ErrorClassifier, ErrorVerdict, StatementExecutor};

/// What to do when a group fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailurePolicy {
    /// Keep going with the next group (Python parity for DDL/ETL).
    Continue,
    /// Skip the rest of this source, continue with the next source.
    HaltSource,
    /// Stop the whole run (default for PML: generations depend on its objects).
    HaltRun,
}

/// How far a halt reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HaltScope {
    Source,
    Run,
}

/// Why processing stopped early.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Halt {
    pub scope: HaltScope,
    pub reason: String,
}

impl fmt::Display for Halt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scope = match self.scope {
            HaltScope::Source => "source",
            HaltScope::Run => "run",
        };
        write!(f, "{scope} halted: {}", self.reason)
    }
}

/// Details of a failed ledger write during execution, boxed inside [`ExecError::Ledger`].
#[derive(Debug, Error)]
#[error(
    "cannot record {outcome} outcome for {group_id} (`{statement}`) in the ledger, \
     stopping to avoid unrecorded changes: {source}"
)]
pub struct LedgerFailure {
    pub group_id: String,
    pub statement: String,
    pub outcome: String,
    #[source]
    pub source: LedgerError,
}

/// Fatal runner errors. Statement failures are not errors: they are reported.
#[derive(Debug, Error)]
pub enum ExecError {
    #[error(transparent)]
    Ledger(#[from] Box<LedgerFailure>),
}

/// Identity of the run, stamped onto ledger entries.
#[derive(Debug, Clone)]
pub struct RunContext {
    pub run_id: RunId,
    /// The environment name as configured (`LDV`, `dev`, ...), stamped onto change events.
    pub environment: String,
    pub git_sha: Option<String>,
}

/// Result of running one source plan.
#[derive(Debug, Clone)]
pub struct SourceRun {
    pub groups: Vec<GroupReport>,
    pub halt: Option<Halt>,
}

/// Executes plans, recording every outcome in the ledger as it happens.
#[derive(Debug, Clone)]
pub struct PlanRunner {
    executor: Arc<dyn StatementExecutor>,
    classifier: Arc<dyn ErrorClassifier>,
    ledger: Arc<dyn LedgerWriter>,
    history: Arc<dyn ChangeRecorder>,
    skip_dependents: bool,
    default_database: Option<String>,
}

/// What happened to one statement, as far as the object history is concerned.
struct Facts {
    outcome: ChangeOutcome,
    rows_affected: Option<i64>,
    error_code: Option<u16>,
    error_message: Option<String>,
    ledger_sequence: Option<u64>,
    run_time: DateTime<Utc>,
    duration_ms: Option<u64>,
}

impl Facts {
    /// A statement that did not run: the time is the moment the decision was acted on.
    fn idle(outcome: ChangeOutcome) -> Self {
        Self {
            outcome,
            rows_affected: None,
            error_code: None,
            error_message: None,
            ledger_sequence: None,
            run_time: Utc::now(),
            duration_ms: None,
        }
    }
}

/// Where in the plan a statement sits; everything a change event needs besides the statement itself.
struct Site<'a> {
    planned: &'a PlannedGroup,
    plan: &'a SourcePlan,
    ctx: &'a RunContext,
    phase: &'a str,
    decision: &'a str,
}

/// Dependencies for [`PlanRunner::new`].
#[derive(Debug, Clone)]
pub struct PlanRunnerParts {
    pub executor: Arc<dyn StatementExecutor>,
    pub classifier: Arc<dyn ErrorClassifier>,
    pub ledger: Arc<dyn LedgerWriter>,
    pub skip_dependents: bool,
}

impl PlanRunner {
    /// With `parts.skip_dependents`, groups touching an object whose creation failed earlier in
    /// the same source are skipped instead of producing a cascade of errors.
    pub fn new(parts: PlanRunnerParts) -> Self {
        Self {
            executor: parts.executor,
            classifier: parts.classifier,
            ledger: parts.ledger,
            history: Arc::new(NoHistory),
            skip_dependents: parts.skip_dependents,
            default_database: None,
        }
    }

    /// Sets the default database to switch back to before executing each new file.
    #[must_use]
    pub fn with_default_database(mut self, database: impl Into<String>) -> Self {
        let db = database.into();
        self.default_database = (!db.is_empty()).then_some(db);
        self
    }

    /// Reports every statement of every group to `history` (the object history). Without it nothing is
    /// reported. A failing recorder is logged and never fails the run: the history is an audit record, the
    /// ledger decides what runs.
    #[must_use]
    pub fn with_history(mut self, history: Arc<dyn ChangeRecorder>) -> Self {
        self.history = history;
        self
    }

    /// Executes the plan phase by phase, recording every outcome in the ledger and the history as it happens; `policy` says what
    /// a failing group does to the rest.
    ///
    /// # Errors
    ///
    /// [`ExecError::Ledger`] when an entry cannot be recorded in the ledger (the run stops rather than leave changes
    /// unrecorded). A failing statement is not an error: it is in the returned reports.
    pub fn run(
        &self,
        plan: &SourcePlan,
        ctx: &RunContext,
        policy: FailurePolicy,
    ) -> Result<SourceRun, ExecError> {
        let mut groups = Vec::new();
        let halt = self.run_into(plan, ctx, policy, &mut groups)?;
        Ok(SourceRun { groups, halt })
    }

    /// Executes the plan like [`PlanRunner::run`], pushing each finished [`GroupReport`] directly
    /// into `reports`. When an [`ExecError::Ledger`] halts execution mid-group, `reports` already
    /// holds earlier groups plus a partial report showing the statements that ran before the error.
    ///
    /// # Errors
    ///
    /// [`ExecError::Ledger`] when an entry cannot be recorded in the ledger.
    pub fn run_into(
        &self,
        plan: &SourcePlan,
        ctx: &RunContext,
        policy: FailurePolicy,
        reports: &mut Vec<GroupReport>,
    ) -> Result<Option<Halt>, ExecError> {
        let mut halt: Option<Halt> = None;
        let mut failed_objects: HashSet<String> = HashSet::new();
        let mut active_file: Option<String> = None;

        for (phase, planned) in plan.groups() {
            let decision = if halt.is_some() {
                Decision::Skip(SkipReason::Halted)
            } else {
                self.effective_decision(planned, &failed_objects)
            };
            let shown = decision.to_string();
            let site = Site {
                planned,
                plan,
                ctx,
                phase: &phase.name,
                decision: &shown,
            };
            let mut statements = Vec::with_capacity(planned.group.statements.len());
            let exec_result = match &decision {
                Decision::Execute(_) => {
                    self.execute_group(&site, &mut statements, &mut active_file)
                }
                Decision::Skip(SkipReason::Satisfied { evidence }) => {
                    self.record_satisfied(&site, evidence, &mut statements)
                }
                Decision::Skip(_) => {
                    self.idle_group(&site, ChangeOutcome::Skipped);
                    statements = not_run(&planned.group.statements);
                    Ok(())
                }
                // Nothing runs and nothing is recorded; the group fails so a person looks.
                Decision::Refuse { reason } => {
                    self.idle_group(&site, ChangeOutcome::Refused);
                    statements = refused(&planned.group.statements, reason);
                    Ok(())
                }
            };
            let report = GroupReport {
                group_id: planned.group.id.to_string(),
                artifact: planned.group.info.artifact,
                job: planned.group.info.job.to_string(),
                rel_path: planned.group.info.rel_path.to_string(),
                phase: phase.name.clone(),
                decision,
                statements,
            };
            if report.failed() {
                for statement in planned
                    .group
                    .statements
                    .iter()
                    .filter(|s| s.kind.is_create())
                {
                    if let Some(target) = &statement.target {
                        failed_objects.insert(target.qualified_name());
                    }
                }
                if halt.is_none() {
                    halt = halt_for(policy, &report);
                }
            }
            reports.push(report);
            exec_result?;
        }
        Ok(halt)
    }

    fn effective_decision(
        &self,
        planned: &PlannedGroup,
        failed_objects: &HashSet<String>,
    ) -> Decision {
        if self.skip_dependents
            && planned.decision.is_execute()
            && let Some(object) = planned
                .group
                .targets()
                .map(vdp_vaultspeed_domain::ObjectRef::qualified_name)
                .find(|name| failed_objects.contains(name))
        {
            return Decision::Skip(SkipReason::UpstreamFailed { object });
        }
        planned.decision.clone()
    }

    fn ensure_default_database(
        &self,
        site: &Site<'_>,
        reports: &mut Vec<StatementReport>,
        active_file: &mut Option<String>,
    ) -> bool {
        let Some(db) = self.default_database.as_deref() else {
            return true;
        };
        let planned = site.planned;
        let has_work =
            (0..planned.group.statements.len()).any(|i| !planned.skip_statements.contains(&i));
        if !has_work {
            return true;
        }
        let file = rel_path(planned);
        if active_file.as_deref() == Some(file.as_str()) {
            return true;
        }
        match self.executor.use_database(db) {
            Ok(()) => {
                *active_file = Some(file);
                true
            }
            Err(error) => {
                self.record_db_switch_failure(site, db, &error, reports);
                false
            }
        }
    }

    fn record_db_switch_failure(
        &self,
        site: &Site<'_>,
        database: &str,
        error: &DbError,
        reports: &mut Vec<StatementReport>,
    ) {
        let message = format!(
            "failed to switch default database `{database}`: {}",
            error.message
        );
        tracing::error!(
            group = %site.planned.group.id,
            %database,
            %error,
            "database switch failed"
        );
        let mut reported_failure = false;
        for (index, statement) in site.planned.group.statements.iter().enumerate() {
            if site.planned.skip_statements.contains(&index) {
                self.emit(site, index, statement, Facts::idle(ChangeOutcome::Skipped));
                reports.push(report(statement, StatementOutcome::NotRun));
                continue;
            }
            if reported_failure {
                self.emit(site, index, statement, Facts::idle(ChangeOutcome::NotRun));
                reports.push(report(statement, StatementOutcome::NotRun));
            } else {
                reported_failure = true;
                let mut facts = Facts::idle(ChangeOutcome::Failed);
                facts.error_code = error.code;
                facts.error_message = Some(message.clone());
                self.emit(site, index, statement, facts);
                reports.push(report(
                    statement,
                    StatementOutcome::Failed {
                        code: error.code,
                        message: message.clone(),
                    },
                ));
            }
        }
    }

    fn run_statement(
        &self,
        planned: &PlannedGroup,
        statement: &Statement,
    ) -> (StatementOutcome, Facts) {
        let run_time = Utc::now();
        let timer = Instant::now();
        let result = self.executor.execute(&statement.effective);
        let duration_ms = u64::try_from(timer.elapsed().as_millis()).unwrap_or(u64::MAX);
        let mut facts = Facts {
            outcome: ChangeOutcome::Applied,
            rows_affected: None,
            error_code: None,
            error_message: None,
            ledger_sequence: None,
            run_time,
            duration_ms: Some(duration_ms),
        };
        let outcome = match result {
            Ok(rows) => {
                facts.rows_affected = rows;
                StatementOutcome::Applied
            }
            Err(error) => {
                facts.error_code = error.code;
                facts.error_message = Some(error.message.clone());
                match self.classifier.classify(statement, &error) {
                    ErrorVerdict::Satisfied(evidence) => {
                        facts.outcome = ChangeOutcome::Satisfied;
                        StatementOutcome::Satisfied { evidence }
                    }
                    ErrorVerdict::Failure => {
                        facts.outcome = ChangeOutcome::Failed;
                        tracing::error!(group = %planned.group.id, %error, "statement failed");
                        StatementOutcome::Failed {
                            code: error.code,
                            message: error.message,
                        }
                    }
                }
            }
        };
        (outcome, facts)
    }

    fn execute_group(
        &self,
        site: &Site<'_>,
        reports: &mut Vec<StatementReport>,
        active_file: &mut Option<String>,
    ) -> Result<(), ExecError> {
        if !self.ensure_default_database(site, reports, active_file) {
            return Ok(());
        }
        let planned = site.planned;
        let mut failed = false;
        for (index, statement) in planned.group.statements.iter().enumerate() {
            if planned.skip_statements.contains(&index) {
                self.emit(site, index, statement, Facts::idle(ChangeOutcome::Skipped));
                reports.push(report(statement, StatementOutcome::NotRun));
                continue;
            }
            if failed {
                self.emit(site, index, statement, Facts::idle(ChangeOutcome::NotRun));
                reports.push(report(statement, StatementOutcome::NotRun));
                continue;
            }
            let (outcome, mut facts) = self.run_statement(planned, statement);
            if matches!(outcome, StatementOutcome::Failed { .. }) {
                failed = true;
            }
            let recorded = self.record(site, statement, &outcome);
            facts.ledger_sequence = recorded.as_ref().ok().copied().flatten();
            self.emit(site, index, statement, facts);
            reports.push(report(statement, outcome));
            if let Err(err) = recorded {
                fill_not_run(planned, index + 1, reports);
                return Err(err);
            }
        }
        Ok(())
    }

    fn record_satisfied(
        &self,
        site: &Site<'_>,
        evidence: &vdp_vaultspeed_domain::Evidence,
        reports: &mut Vec<StatementReport>,
    ) -> Result<(), ExecError> {
        let outcome = StatementOutcome::Satisfied {
            evidence: evidence.clone(),
        };
        for (index, statement) in site.planned.group.statements.iter().enumerate() {
            if site.planned.skip_statements.contains(&index) {
                self.emit(site, index, statement, Facts::idle(ChangeOutcome::Skipped));
                reports.push(report(statement, StatementOutcome::NotRun));
                continue;
            }
            let mut facts = Facts::idle(ChangeOutcome::Satisfied);
            let recorded = self.record(site, statement, &outcome);
            facts.ledger_sequence = recorded.as_ref().ok().copied().flatten();
            self.emit(site, index, statement, facts);
            reports.push(report(statement, outcome.clone()));
            if let Err(err) = recorded {
                fill_not_run(site.planned, index + 1, reports);
                return Err(err);
            }
        }
        Ok(())
    }

    /// Reports the statements of a group that did not run (skipped, refused) to the history.
    fn idle_group(&self, site: &Site<'_>, outcome: ChangeOutcome) {
        for (index, statement) in site.planned.group.statements.iter().enumerate() {
            self.emit(site, index, statement, Facts::idle(outcome));
        }
    }

    /// Records the statement in the ledger; returns the sequence of the entry (`None` when nothing was
    /// recorded).
    fn record(
        &self,
        site: &Site<'_>,
        statement: &Statement,
        outcome: &StatementOutcome,
    ) -> Result<Option<u64>, ExecError> {
        let (outcome, detail, outcome_name) = match outcome {
            StatementOutcome::Applied => (LedgerOutcome::Applied, None, "applied"),
            StatementOutcome::Satisfied { evidence } => (
                LedgerOutcome::Satisfied,
                Some(evidence.to_string()),
                "satisfied",
            ),
            StatementOutcome::Failed { code, message } => (
                LedgerOutcome::Failed,
                Some(code.map_or_else(|| message.clone(), |c| format!("({c}) {message}"))),
                "failed",
            ),
            StatementOutcome::NotRun => return Ok(None),
        };
        let recorded = self
            .ledger
            .record(LedgerEntry {
                sequence: 0,
                run_id: site.ctx.run_id.clone(),
                recorded_at: Utc::now(),
                source: site.plan.source.label().to_owned(),
                job: site.planned.group.info.job.to_string(),
                rel_path: rel_path(site.planned),
                object_key: statement.object_key().map(|k| k.to_string()),
                statement_kind: statement.kind.label(),
                raw_fp: Some(statement.raw_fp),
                effective_fp: statement.effective_fp,
                outcome,
                detail,
                git_sha: site.ctx.git_sha.clone(),
                renamed_to: renamed_to(statement),
            })
            .map_err(|source| {
                ExecError::Ledger(Box::new(LedgerFailure {
                    group_id: site.planned.group.id.to_string(),
                    statement: summarize_sql(&statement.effective, 120),
                    outcome: outcome_name.to_owned(),
                    source,
                }))
            })?;
        Ok(Some(recorded.sequence))
    }

    fn emit(&self, site: &Site<'_>, index: usize, statement: &Statement, facts: Facts) {
        let event = ChangeEvent {
            run_id: site.ctx.run_id.clone(),
            environment: site.ctx.environment.clone(),
            source: site.plan.source.label().to_owned(),
            job: site.planned.group.info.job.to_string(),
            rel_path: rel_path(site.planned),
            group_id: site.planned.group.id.to_string(),
            phase: site.phase.to_owned(),
            statement_index: u32::try_from(index).unwrap_or(u32::MAX),
            kind: statement.kind.clone(),
            target: statement.target.clone(),
            raw_sql: statement.raw.clone(),
            effective_sql: statement.effective.clone(),
            raw_fp: statement.raw_fp,
            effective_fp: statement.effective_fp,
            applied_rules: statement.applied_rules.clone(),
            decision: site.decision.to_owned(),
            outcome: facts.outcome,
            rows_affected: facts.rows_affected,
            error_code: facts.error_code,
            error_message: facts.error_message,
            ledger_sequence: facts.ledger_sequence,
            run_time: facts.run_time,
            duration_ms: facts.duration_ms,
            git_sha: site.ctx.git_sha.clone(),
        };
        if let Err(error) = self.history.record(&event) {
            tracing::warn!(%error, group = %site.planned.group.id, "object history could not record a change");
        }
    }
}

/// `<artifact>/<path>`, as the ledger keeps it.
fn rel_path(planned: &PlannedGroup) -> String {
    format!(
        "{}/{}",
        planned.group.info.artifact, planned.group.info.rel_path
    )
}

/// The definition key of a rename's new name.
fn renamed_to(statement: &Statement) -> Option<String> {
    match &statement.kind {
        StatementKind::Alter {
            op: AlterOp::Rename { to },
            ..
        } => Some(ObjectKey::definition(to.clone()).to_string()),
        _ => None,
    }
}

fn summarize_sql(sql: &str, max_chars: usize) -> String {
    let mut collapsed = String::new();
    for word in sql.split_whitespace() {
        if !collapsed.is_empty() {
            collapsed.push(' ');
        }
        collapsed.push_str(word);
        if collapsed.chars().count() > max_chars {
            break;
        }
    }
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let mut out: String = collapsed.chars().take(max_chars).collect();
    out.push_str("...");
    out
}

fn fill_not_run(planned: &PlannedGroup, from_index: usize, reports: &mut Vec<StatementReport>) {
    for statement in planned.group.statements.iter().skip(from_index) {
        reports.push(report(statement, StatementOutcome::NotRun));
    }
}

fn halt_for(policy: FailurePolicy, report: &GroupReport) -> Option<Halt> {
    let scope = match policy {
        FailurePolicy::Continue => return None,
        FailurePolicy::HaltSource => HaltScope::Source,
        FailurePolicy::HaltRun => HaltScope::Run,
    };
    Some(Halt {
        scope,
        reason: format!("{} ({}) failed", report.job, report.rel_path),
    })
}

fn report(statement: &Statement, outcome: StatementOutcome) -> StatementReport {
    StatementReport {
        kind: statement.kind.label(),
        target: statement
            .target
            .as_ref()
            .map(vdp_vaultspeed_domain::ObjectRef::qualified_name),
        raw_fp: statement.raw_fp,
        effective_sql: statement.effective.clone(),
        outcome,
    }
}

fn refused(statements: &[Statement], reason: &str) -> Vec<StatementReport> {
    statements
        .iter()
        .enumerate()
        .map(|(index, s)| {
            let outcome = if index == 0 {
                StatementOutcome::Failed {
                    code: None,
                    message: format!("refused by planner: {reason}"),
                }
            } else {
                StatementOutcome::NotRun
            };
            report(s, outcome)
        })
        .collect()
}

fn not_run(statements: &[Statement]) -> Vec<StatementReport> {
    statements
        .iter()
        .map(|s| report(s, StatementOutcome::NotRun))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use vdp_vaultspeed_domain::{
        ArtifactKind, GroupId, JobInfo, JobName, Layer, OrderKey, PlanPhase, RelPath, SourceKind,
        StatementGroup,
    };
    use vdp_vaultspeed_sql::{ArtifactPipeline, NoRewrite};

    use super::*;
    use crate::executor::NoClassification;
    use crate::history::MemoryHistory;
    use crate::ledger::{LedgerReader, MemoryLedger};

    /// Fails statements containing `BOOM`, reports 3 rows for inserts and nothing otherwise.
    #[derive(Debug)]
    struct Fake;

    impl StatementExecutor for Fake {
        fn execute(&self, sql: &str) -> Result<Option<i64>, DbError> {
            if sql.contains("BOOM") {
                Err(DbError {
                    code: Some(1064),
                    message: "syntax".into(),
                })
            } else if sql.starts_with("INSERT") {
                Ok(Some(3))
            } else {
                Ok(None)
            }
        }
    }

    fn group(sql: &str, ordinal: usize) -> StatementGroup {
        let statements = ArtifactPipeline::new(
            Arc::new(vdp_vaultspeed_sql::WholeFileSplitter),
            vec![],
            Arc::new(NoRewrite),
        )
        .statements(sql)
        .unwrap();
        StatementGroup {
            id: GroupId::new("PML", &RelPath::new("t.sql"), ordinal),
            info: JobInfo {
                artifact: ArtifactKind::Ddl,
                job: JobName::from_file_stem("T"),
                rel_path: RelPath::new("t.sql"),
                layer: Layer::NotApplicable,
                order: OrderKey::new(vec![1]),
            },
            ordinal,
            statements,
        }
    }

    #[test]
    fn every_statement_of_every_group_becomes_one_event() {
        let ledger = Arc::new(MemoryLedger::new());
        let history = Arc::new(MemoryHistory::new());
        let runner = PlanRunner::new(PlanRunnerParts {
            executor: Arc::new(Fake),
            classifier: Arc::new(NoClassification),
            ledger: ledger.clone(),
            skip_dependents: false,
        })
        .with_history(history.clone());

        // WholeFileSplitter keeps a script as one statement, so every group is built from one-statement
        // scripts joined by hand.
        let mut running = group("INSERT INTO s.t SELECT 1", 0);
        running
            .statements
            .extend(group("SELECT BOOM FROM s.t", 0).statements);
        running
            .statements
            .extend(group("INSERT INTO s.t SELECT 2", 0).statements);
        let planned = vec![
            PlannedGroup {
                group: running,
                decision: Decision::Execute(vdp_vaultspeed_domain::ExecuteReason::New),
                skip_statements: Vec::new(),
            },
            PlannedGroup {
                group: group("CREATE TABLE s.u (a INT)", 1),
                decision: Decision::Skip(SkipReason::AlreadyApplied { sequence: 9 }),
                skip_statements: Vec::new(),
            },
            PlannedGroup {
                group: group("CREATE TABLE s.v (a INT)", 2),
                decision: Decision::Refuse {
                    reason: "no".into(),
                },
                skip_statements: Vec::new(),
            },
        ];
        let plan = SourcePlan {
            source: SourceKind::Pml,
            phases: vec![PlanPhase {
                name: "phase one".into(),
                groups: planned,
            }],
        };
        let ctx = RunContext {
            run_id: RunId::from_string("r1"),
            environment: "LDV".into(),
            git_sha: Some("abc".into()),
        };
        let run = runner.run(&plan, &ctx, FailurePolicy::Continue).unwrap();
        assert_eq!(run.groups.len(), 3);

        let events = history.events();
        let outcomes: Vec<_> = events.iter().map(|e| e.outcome).collect();
        assert_eq!(
            outcomes,
            vec![
                ChangeOutcome::Applied,
                ChangeOutcome::Failed,
                ChangeOutcome::NotRun,
                ChangeOutcome::Skipped,
                ChangeOutcome::Refused,
            ]
        );

        let applied = &events[0];
        assert_eq!(applied.rows_affected, Some(3));
        assert_eq!(applied.ledger_sequence, Some(1));
        assert!(applied.duration_ms.is_some());
        assert_eq!(applied.environment, "LDV");
        assert_eq!(applied.phase, "phase one");
        assert_eq!(applied.statement_index, 0);
        assert_eq!(applied.decision, "execute: new");
        assert_eq!(applied.git_sha.as_deref(), Some("abc"));
        assert_eq!(applied.target.as_ref().unwrap().qualified_name(), "s.t");

        let failed = &events[1];
        assert_eq!(failed.error_code, Some(1064));
        assert_eq!(failed.error_message.as_deref(), Some("syntax"));
        assert_eq!(
            failed.ledger_sequence,
            Some(2),
            "failures are recorded for audit"
        );
        assert_eq!(failed.statement_index, 1);

        let not_run = &events[2];
        assert_eq!(not_run.ledger_sequence, None);
        assert_eq!(not_run.duration_ms, None);
        assert_eq!(not_run.statement_index, 2);

        let skipped = &events[3];
        assert_eq!(skipped.decision, "skip: already applied (ledger #9)");
        assert_eq!((skipped.ledger_sequence, skipped.duration_ms), (None, None));

        let refused = &events[4];
        assert_eq!(refused.decision, "refused: no");
        assert_eq!(refused.group_id, "PML:t.sql#2");

        // The ledger saw exactly the statements that ran.
        assert_eq!(ledger.entries().unwrap().len(), 2);
    }

    #[test]
    fn a_failing_recorder_never_fails_the_run() {
        #[derive(Debug)]
        struct Broken;
        impl ChangeRecorder for Broken {
            fn record(&self, _: &ChangeEvent) -> Result<(), vdp_vaultspeed_domain::HistoryError> {
                Err(vdp_vaultspeed_domain::HistoryError::new("disk full"))
            }
        }
        let runner = PlanRunner::new(PlanRunnerParts {
            executor: Arc::new(Fake),
            classifier: Arc::new(NoClassification),
            ledger: Arc::new(MemoryLedger::new()),
            skip_dependents: false,
        })
        .with_history(Arc::new(Broken));
        let plan = SourcePlan {
            source: SourceKind::Pml,
            phases: vec![PlanPhase {
                name: "p".into(),
                groups: vec![PlannedGroup {
                    group: group("INSERT INTO s.t SELECT 1", 0),
                    decision: Decision::Execute(vdp_vaultspeed_domain::ExecuteReason::New),
                    skip_statements: Vec::new(),
                }],
            }],
        };
        let ctx = RunContext {
            run_id: RunId::from_string("r"),
            environment: "LDV".into(),
            git_sha: None,
        };
        let run = runner.run(&plan, &ctx, FailurePolicy::HaltRun).unwrap();
        assert!(!run.groups[0].failed());
    }

    fn group_in(path: &str, sql: &str, ordinal: usize) -> StatementGroup {
        let statements = ArtifactPipeline::new(
            Arc::new(vdp_vaultspeed_sql::RoutineAwareSplitter),
            vec![],
            Arc::new(NoRewrite),
        )
        .statements(sql)
        .unwrap();
        let rel = RelPath::new(path);
        StatementGroup {
            id: GroupId::new("PML", &rel, ordinal),
            info: JobInfo {
                artifact: ArtifactKind::Ddl,
                job: JobName::from_file_stem(path),
                rel_path: rel,
                layer: Layer::NotApplicable,
                order: OrderKey::new(vec![1]),
            },
            ordinal,
            statements,
        }
    }

    #[test]
    fn switches_default_database_once_per_file_and_stops_file_when_use_fails() {
        #[derive(Debug)]
        struct LogExec {
            fail_use: bool,
            log: Mutex<Vec<String>>,
        }
        impl StatementExecutor for LogExec {
            fn execute(&self, sql: &str) -> Result<Option<i64>, DbError> {
                self.log.lock().unwrap().push(format!("EXEC:{sql}"));
                Ok(None)
            }
            fn use_database(&self, database: &str) -> Result<(), DbError> {
                self.log.lock().unwrap().push(format!("USE:{database}"));
                if self.fail_use {
                    Err(DbError {
                        code: Some(1049),
                        message: "Unknown database".into(),
                    })
                } else {
                    Ok(())
                }
            }
        }

        let exec = Arc::new(LogExec {
            fail_use: false,
            log: Mutex::new(Vec::new()),
        });
        let runner = PlanRunner::new(PlanRunnerParts {
            executor: exec.clone(),
            classifier: Arc::new(NoClassification),
            ledger: Arc::new(MemoryLedger::new()),
            skip_dependents: false,
        })
        .with_default_database("edw");

        let plan = SourcePlan {
            source: SourceKind::Pml,
            phases: vec![PlanPhase {
                name: "p".into(),
                groups: vec![
                    PlannedGroup {
                        group: group_in("a.sql", "INSERT INTO s.t SELECT 1;", 0),
                        decision: Decision::Execute(vdp_vaultspeed_domain::ExecuteReason::New),
                        skip_statements: Vec::new(),
                    },
                    PlannedGroup {
                        group: group_in("a.sql", "INSERT INTO s.t SELECT 2;", 1),
                        decision: Decision::Execute(vdp_vaultspeed_domain::ExecuteReason::New),
                        skip_statements: Vec::new(),
                    },
                    PlannedGroup {
                        group: group_in("skip.sql", "INSERT INTO s.t SELECT 3;", 0),
                        decision: Decision::Skip(SkipReason::AlreadyApplied { sequence: 1 }),
                        skip_statements: Vec::new(),
                    },
                    PlannedGroup {
                        group: group_in("b.sql", "INSERT INTO s.t SELECT 4;", 0),
                        decision: Decision::Execute(vdp_vaultspeed_domain::ExecuteReason::New),
                        skip_statements: Vec::new(),
                    },
                ],
            }],
        };
        let ctx = RunContext {
            run_id: RunId::from_string("r-db"),
            environment: "LDV".into(),
            git_sha: None,
        };
        let run = runner.run(&plan, &ctx, FailurePolicy::HaltRun).unwrap();
        assert!(run.halt.is_none());
        assert_eq!(
            *exec.log.lock().unwrap(),
            vec![
                "USE:edw",
                "EXEC:INSERT INTO s.t SELECT 1",
                "EXEC:INSERT INTO s.t SELECT 2",
                "USE:edw",
                "EXEC:INSERT INTO s.t SELECT 4",
            ]
        );

        let failing_exec = Arc::new(LogExec {
            fail_use: true,
            log: Mutex::new(Vec::new()),
        });
        let fail_ledger = Arc::new(MemoryLedger::new());
        let fail_runner = PlanRunner::new(PlanRunnerParts {
            executor: failing_exec.clone(),
            classifier: Arc::new(NoClassification),
            ledger: fail_ledger.clone(),
            skip_dependents: false,
        })
        .with_default_database("missing_db");
        let run = fail_runner
            .run(&plan, &ctx, FailurePolicy::HaltRun)
            .unwrap();
        assert!(run.halt.is_some());
        assert!(run.groups[0].failed());
        assert_eq!(*failing_exec.log.lock().unwrap(), vec!["USE:missing_db"]);
        assert!(fail_ledger.entries().unwrap().is_empty());
    }

    #[test]
    fn skips_listed_statement_indices_when_executing_and_recording_satisfied() {
        #[derive(Debug, Default)]
        struct Exec(Mutex<Vec<String>>);
        impl StatementExecutor for Exec {
            fn execute(&self, sql: &str) -> Result<Option<i64>, DbError> {
                self.0.lock().unwrap().push(sql.to_owned());
                Ok(None)
            }
        }
        let exec = Arc::new(Exec::default());
        let ledger = Arc::new(MemoryLedger::new());
        let history = Arc::new(MemoryHistory::new());
        let runner = PlanRunner::new(PlanRunnerParts {
            executor: exec.clone(),
            classifier: Arc::new(NoClassification),
            ledger: ledger.clone(),
            skip_dependents: false,
        })
        .with_history(history.clone());

        let plan = SourcePlan {
            source: SourceKind::Pml,
            phases: vec![PlanPhase {
                name: "ddl".into(),
                groups: vec![
                    PlannedGroup {
                        group: group_in(
                            "a.sql",
                            "DROP TABLE IF EXISTS s.t;\nCREATE TABLE s.t (a INT);",
                            0,
                        ),
                        decision: Decision::Execute(vdp_vaultspeed_domain::ExecuteReason::New),
                        skip_statements: vec![0],
                    },
                    PlannedGroup {
                        group: group_in(
                            "b.sql",
                            "DROP TABLE IF EXISTS s.u;\nCREATE TABLE s.u (a INT);",
                            0,
                        ),
                        decision: Decision::Skip(SkipReason::Satisfied {
                            evidence: vdp_vaultspeed_domain::Evidence::TablePresent {
                                table: "s.u".into(),
                            },
                        }),
                        skip_statements: vec![0],
                    },
                ],
            }],
        };
        let ctx = RunContext {
            run_id: RunId::from_string("r-skip"),
            environment: "LDV".into(),
            git_sha: None,
        };
        let run = runner.run(&plan, &ctx, FailurePolicy::Continue).unwrap();
        assert_eq!(*exec.0.lock().unwrap(), vec!["CREATE TABLE s.t (a INT)"]);
        assert_eq!(
            run.groups[0].statements[0].outcome,
            StatementOutcome::NotRun
        );
        assert_eq!(
            run.groups[0].statements[1].outcome,
            StatementOutcome::Applied
        );
        assert_eq!(
            run.groups[1].statements[0].outcome,
            StatementOutcome::NotRun
        );
        assert!(matches!(
            run.groups[1].statements[1].outcome,
            StatementOutcome::Satisfied { .. }
        ));
        let entries = ledger.entries().unwrap();
        assert_eq!(entries.len(), 2);
        let outcomes: Vec<_> = history.events().iter().map(|e| e.outcome).collect();
        assert_eq!(
            outcomes,
            vec![
                ChangeOutcome::Skipped,
                ChangeOutcome::Applied,
                ChangeOutcome::Skipped,
                ChangeOutcome::Satisfied,
            ]
        );
    }

    #[test]
    fn ledger_failure_preserves_partial_group_report_and_names_failing_statement() {
        #[derive(Debug)]
        struct FailAfterOne(Mutex<usize>);
        impl LedgerWriter for FailAfterOne {
            fn record(&self, mut entry: LedgerEntry) -> Result<LedgerEntry, LedgerError> {
                let mut count = self.0.lock().unwrap();
                *count += 1;
                if *count >= 2 {
                    return Err(LedgerError::MalformedRow("disk full".into()));
                }
                entry.sequence = *count as u64;
                Ok(entry)
            }
        }
        let runner = PlanRunner::new(PlanRunnerParts {
            executor: Arc::new(Fake),
            classifier: Arc::new(NoClassification),
            ledger: Arc::new(FailAfterOne(Mutex::new(0))),
            skip_dependents: false,
        });
        let plan = SourcePlan {
            source: SourceKind::Pml,
            phases: vec![PlanPhase {
                name: "p".into(),
                groups: vec![PlannedGroup {
                    group: group_in(
                        "t.sql",
                        "INSERT INTO s.t SELECT 1;\nINSERT INTO s.t SELECT 2;\nINSERT INTO s.t SELECT 3;",
                        0,
                    ),
                    decision: Decision::Execute(vdp_vaultspeed_domain::ExecuteReason::New),
                    skip_statements: Vec::new(),
                }],
            }],
        };
        let ctx = RunContext {
            run_id: RunId::from_string("r-err"),
            environment: "LDV".into(),
            git_sha: None,
        };
        let mut reports = Vec::new();
        let err = runner
            .run_into(&plan, &ctx, FailurePolicy::HaltRun, &mut reports)
            .unwrap_err();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].statements.len(), 3);
        assert_eq!(reports[0].statements[0].outcome, StatementOutcome::Applied);
        assert_eq!(reports[0].statements[1].outcome, StatementOutcome::Applied);
        assert_eq!(reports[0].statements[2].outcome, StatementOutcome::NotRun);
        let msg = err.to_string();
        assert!(msg.contains("PML:t.sql#0"), "{msg}");
        assert!(msg.contains("applied"), "{msg}");
        assert!(msg.contains("INSERT INTO s.t SELECT 2"), "{msg}");
    }
}
