use std::collections::HashSet;
use std::fmt::Debug;
use std::sync::Arc;

use crate::ledger::LedgerReader;
use vdp_vaultspeed_domain::{
    ArtifactKind, Decision, ExecuteReason, Fingerprint, ObjectType, SkipReason, SourceKind,
    Statement, StatementGroup, StatementKind,
};

use crate::planner::lifespan::{DefinitionVerdict, definition_verdict};
use crate::planner::staleness::{
    earlier_write_supersedes, matches_any_fingerprint, own_fingerprints, superseded_since,
};
use crate::planner::{CatalogProbe, GroupNature, PlanError, ProbeVerdict};

/// What a policy may consult.
#[derive(Debug, Clone, Copy)]
pub struct DecisionContext<'a> {
    pub source: &'a SourceKind,
    pub ledger: &'a dyn LedgerReader,
    /// Fingerprints of statements in groups appearing *after* the current group in the plan.
    pub later_in_plan: &'a HashSet<Fingerprint>,
    /// Statements belonging to earlier groups of this plan that were already decided `Execute`.
    pub planned_writes: &'a [Statement],
}

impl DecisionContext<'_> {
    fn earlier_write_supersedes(&self, statement: &Statement) -> bool {
        self.planned_writes
            .iter()
            .any(|prev| earlier_write_supersedes(prev, statement))
    }
}

/// A policy's verdict for a group, including any already-applied statement indices to skip
/// when a partially completed group re-runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyVerdict {
    pub decision: Decision,
    pub skip_statements: Vec<usize>,
}

impl From<Decision> for PolicyVerdict {
    fn from(decision: Decision) -> Self {
        Self {
            decision,
            skip_statements: Vec::new(),
        }
    }
}

/// One rule of the decision chain. Returns `None` when it has no opinion.
pub trait IdempotencyPolicy: Send + Sync + Debug {
    /// The policy's name.
    fn name(&self) -> &'static str;
    /// The verdict for `group`, `None` when the policy has no opinion.
    ///
    /// # Errors
    ///
    /// [`PlanError::Ledger`] when the ledger cannot be read; [`PlanError::Probe`] when the catalog probe fails.
    fn decide(
        &self,
        group: &StatementGroup,
        ctx: DecisionContext<'_>,
    ) -> Result<Option<PolicyVerdict>, PlanError>;
}

/// What to do with a DDL `DROP` that is not followed by a `CREATE` of the same object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandaloneDrops {
    /// Skip, visibly. The Python implementation silently discarded these statements
    /// (e.g. the "drop dependent views" section of ALTER jobs); executing them would
    /// drop views nothing recreates, so parity is the safe default.
    Skip,
    Execute,
}

/// Configured exclusions; always first in the chain.
#[derive(Debug, Clone)]
pub struct ExclusionPolicy {
    job_substrings: Vec<String>,
    path_substrings: Vec<String>,
    standalone_drops: StandaloneDrops,
}

impl ExclusionPolicy {
    /// Creates the policy: skip jobs whose name contains one of `job_substrings`, files whose path contains one of
    /// `path_substrings`, and standalone drops as `standalone_drops` says.
    pub const fn new(
        job_substrings: Vec<String>,
        path_substrings: Vec<String>,
        standalone_drops: StandaloneDrops,
    ) -> Self {
        Self {
            job_substrings,
            path_substrings,
            standalone_drops,
        }
    }
}

impl IdempotencyPolicy for ExclusionPolicy {
    fn name(&self) -> &'static str {
        "exclusion"
    }

    fn decide(
        &self,
        group: &StatementGroup,
        _: DecisionContext<'_>,
    ) -> Result<Option<PolicyVerdict>, PlanError> {
        let excluded = |rule: String| {
            Ok(Some(PolicyVerdict::from(Decision::Skip(
                SkipReason::Excluded { rule },
            ))))
        };
        if let Some(needle) = self
            .job_substrings
            .iter()
            .find(|n| group.info.job.as_str().contains(n.as_str()))
        {
            return excluded(format!("job name contains `{needle}`"));
        }
        let path = format!("/{}", group.info.rel_path);
        if let Some(needle) = self
            .path_substrings
            .iter()
            .find(|n| path.contains(n.as_str()))
        {
            return excluded(format!("path contains `{needle}`"));
        }
        let standalone_drop = group.info.artifact == ArtifactKind::Ddl
            && group.statements.len() == 1
            && group.statements[0].kind.is_drop();
        if standalone_drop && self.standalone_drops == StandaloneDrops::Skip {
            return excluded(
                "standalone DDL DROP (planning.standalone_drops = \"skip\")".to_owned(),
            );
        }
        Ok(None)
    }
}

/// Artifacts whose staging is the trigger: they run every time they are present.
#[derive(Debug, Clone)]
pub struct AlwaysRunPolicy {
    artifacts: Vec<ArtifactKind>,
}

impl AlwaysRunPolicy {
    /// Creates the policy: groups of these artifact kinds run whenever they are present.
    pub const fn new(artifacts: Vec<ArtifactKind>) -> Self {
        Self { artifacts }
    }
}

impl IdempotencyPolicy for AlwaysRunPolicy {
    fn name(&self) -> &'static str {
        "always-run"
    }

    fn decide(
        &self,
        group: &StatementGroup,
        _: DecisionContext<'_>,
    ) -> Result<Option<PolicyVerdict>, PlanError> {
        Ok(self
            .artifacts
            .contains(&group.info.artifact)
            .then(|| Decision::Execute(ExecuteReason::AlwaysRun).into()))
    }
}

/// A group that the ledger says is applied, while the catalog shows its table or view is gone (renamed
/// or dropped outside the framework): run it again. Only asked when a probe is configured.
fn vanished(
    probe: Option<&Arc<dyn CatalogProbe>>,
    head: &Statement,
) -> Result<Option<Decision>, PlanError> {
    let (Some(probe), StatementKind::Create { object, .. }, Some(target)) =
        (probe, &head.kind, &head.target)
    else {
        return Ok(None);
    };
    if !matches!(object, ObjectType::Table | ObjectType::View) {
        return Ok(None);
    }
    Ok((probe.exists(target)? == Some(false)).then(|| {
        Decision::Execute(ExecuteReason::Vanished {
            detail: format!("{target} is not in the catalog"),
        })
    }))
}

/// Views, procedures, functions and table comments: run when the definition changed.
#[derive(Debug, Clone, Default)]
pub struct ReplaceablePolicy {
    probe: Option<Arc<dyn CatalogProbe>>,
}

impl ReplaceablePolicy {
    /// Creates the policy; with a `probe`, a group the ledger knows is run again when its table or view has vanished.
    pub const fn new(probe: Option<Arc<dyn CatalogProbe>>) -> Self {
        Self { probe }
    }
}

impl IdempotencyPolicy for ReplaceablePolicy {
    fn name(&self) -> &'static str {
        "replaceable"
    }

    fn decide(
        &self,
        group: &StatementGroup,
        ctx: DecisionContext<'_>,
    ) -> Result<Option<PolicyVerdict>, PlanError> {
        let GroupNature::Replaceable(key) = GroupNature::of(group) else {
            return Ok(None);
        };
        let head = group.head();
        let key_text = key.to_string();
        let latest = ctx
            .ledger
            .object_history(&key_text)?
            .into_iter()
            .rev()
            .find(|e| !matches_any_fingerprint(e, ctx.later_in_plan));
        if ctx.earlier_write_supersedes(head) {
            let previous = latest.as_ref().map(|e| e.raw_fp.unwrap_or(e.effective_fp));
            return Ok(Some(
                Decision::Execute(ExecuteReason::Changed { previous }).into(),
            ));
        }
        // The object this very definition created is gone (dropped, renamed away): bring it back.
        if let Some(DefinitionVerdict::Ended { since }) =
            definition_verdict(ctx.ledger, head, ctx.later_in_plan)?
        {
            return Ok(Some(
                Decision::Execute(ExecuteReason::Stale { since }).into(),
            ));
        }
        let decision = match latest {
            None => Decision::Execute(ExecuteReason::New),
            Some(latest) if latest.ends_definition_of(&key_text) => {
                Decision::Execute(ExecuteReason::Changed { previous: None })
            }
            Some(latest) => {
                let same_raw = latest.raw_fp.is_some_and(|fp| fp == head.raw_fp);
                if !(same_raw || latest.effective_fp == head.effective_fp) {
                    Decision::Execute(ExecuteReason::Changed {
                        previous: Some(latest.raw_fp.unwrap_or(latest.effective_fp)),
                    })
                } else if let Some(since) = superseded_since(
                    ctx.ledger,
                    head,
                    &latest,
                    &own_fingerprints(group),
                    ctx.later_in_plan,
                )? {
                    // e.g. an unchanged table comment after the table was rebuilt.
                    Decision::Execute(ExecuteReason::Stale { since })
                } else {
                    Decision::Skip(SkipReason::AlreadyApplied {
                        sequence: latest.sequence,
                    })
                }
            }
        };
        if matches!(decision, Decision::Skip(SkipReason::AlreadyApplied { .. }))
            && let Some(gone) = vanished(self.probe.as_ref(), head)?
        {
            return Ok(Some(gone.into()));
        }
        Ok(Some(decision.into()))
    }
}

/// Fallback for everything else: a group runs unless every statement is in the ledger
/// or, optionally, the catalog proves every missing statement is already in effect.
#[derive(Debug, Clone, Default)]
pub struct OnceOnlyPolicy {
    probe: Option<Arc<dyn CatalogProbe>>,
}

impl OnceOnlyPolicy {
    /// Creates the policy; with a `probe`, the catalog can prove a missing statement is already in effect.
    pub const fn new(probe: Option<Arc<dyn CatalogProbe>>) -> Self {
        Self { probe }
    }
}

struct OnceOnlyScan<'a> {
    latest_sequence: u64,
    stale_since: Option<u64>,
    never_applied: bool,
    already_applied: Vec<usize>,
    missing: Vec<(usize, &'a Statement)>,
}

impl IdempotencyPolicy for OnceOnlyPolicy {
    fn name(&self) -> &'static str {
        "once-only"
    }

    fn decide(
        &self,
        group: &StatementGroup,
        ctx: DecisionContext<'_>,
    ) -> Result<Option<PolicyVerdict>, PlanError> {
        let scan = scan_once_only(group, ctx)?;
        if scan.missing.is_empty() {
            for statement in &group.statements {
                if let Some(gone) = vanished(self.probe.as_ref(), statement)? {
                    return Ok(Some(gone.into()));
                }
            }
            return Ok(Some(
                Decision::Skip(SkipReason::AlreadyApplied {
                    sequence: scan.latest_sequence,
                })
                .into(),
            ));
        }

        let skip_statements =
            compute_skip_statements(&group.statements, &scan.already_applied, &scan.missing);
        let rebuild = group
            .statements
            .iter()
            .any(|s| matches!(s.kind, StatementKind::Drop { .. }));
        if let (Some(probe), false) = (&self.probe, rebuild)
            && let Some(decision) = probe_missing(probe.as_ref(), &scan.missing)?
        {
            return Ok(Some(PolicyVerdict {
                decision,
                skip_statements,
            }));
        }
        let reason = match scan.stale_since {
            Some(since) if !scan.never_applied => ExecuteReason::Stale { since },
            _ => ExecuteReason::New,
        };
        Ok(Some(PolicyVerdict {
            decision: Decision::Execute(reason),
            skip_statements,
        }))
    }
}

fn scan_once_only<'a>(
    group: &'a StatementGroup,
    ctx: DecisionContext<'_>,
) -> Result<OnceOnlyScan<'a>, PlanError> {
    let own = own_fingerprints(group);
    let verdicts = group
        .statements
        .iter()
        .map(|s| definition_verdict(ctx.ledger, s, ctx.later_in_plan))
        .collect::<Result<Vec<_>, _>>()?;
    let standing_creates: Vec<_> = group
        .statements
        .iter()
        .zip(&verdicts)
        .filter_map(|(s, v)| match v {
            Some(DefinitionVerdict::Standing { sequence }) if !ctx.earlier_write_supersedes(s) => {
                s.target.as_ref().map(|t| (t, *sequence))
            }
            _ => None,
        })
        .collect();

    let mut scan = OnceOnlyScan {
        latest_sequence: 0,
        stale_since: None,
        never_applied: false,
        already_applied: Vec::new(),
        missing: Vec::new(),
    };
    for (idx, (statement, verdict)) in group.statements.iter().zip(&verdicts).enumerate() {
        classify_statement(
            idx,
            statement,
            *verdict,
            &standing_creates,
            &own,
            ctx,
            &mut scan,
        )?;
    }
    Ok(scan)
}

fn classify_statement<'a>(
    idx: usize,
    statement: &'a Statement,
    verdict: Option<DefinitionVerdict>,
    standing_creates: &[(&vdp_vaultspeed_domain::ObjectRef, u64)],
    own: &HashSet<Fingerprint>,
    ctx: DecisionContext<'_>,
    scan: &mut OnceOnlyScan<'a>,
) -> Result<(), PlanError> {
    let paired_drop = statement
        .kind
        .is_drop()
        .then(|| {
            standing_creates
                .iter()
                .find(|(target, _)| {
                    statement
                        .target
                        .as_ref()
                        .is_some_and(|t| t.same_name(target))
                })
                .map(|(_, seq)| *seq)
        })
        .flatten();
    if !ctx.earlier_write_supersedes(statement) {
        match (verdict, paired_drop) {
            (Some(DefinitionVerdict::Standing { sequence }), _) | (_, Some(sequence)) => {
                scan.latest_sequence = scan.latest_sequence.max(sequence);
                scan.already_applied.push(idx);
                return Ok(());
            }
            (Some(DefinitionVerdict::Ended { since }), _) => {
                scan.stale_since = Some(scan.stale_since.map_or(since, |s| s.max(since)));
                scan.missing.push((idx, statement));
                return Ok(());
            }
            (None, None) => {}
        }
    }
    if let Some(entry) = ctx
        .ledger
        .find_applied(Some(&statement.raw_fp), &statement.effective_fp)?
    {
        if ctx.earlier_write_supersedes(statement) {
            scan.never_applied = true;
            scan.missing.push((idx, statement));
        } else if let Some(since) =
            superseded_since(ctx.ledger, statement, &entry, own, ctx.later_in_plan)?
        {
            scan.stale_since = Some(scan.stale_since.map_or(since, |s| s.max(since)));
            scan.missing.push((idx, statement));
        } else {
            scan.latest_sequence = scan.latest_sequence.max(entry.sequence);
            scan.already_applied.push(idx);
        }
    } else {
        scan.never_applied = true;
        scan.missing.push((idx, statement));
    }
    Ok(())
}

fn compute_skip_statements(
    statements: &[Statement],
    already_applied: &[usize],
    missing: &[(usize, &Statement)],
) -> Vec<usize> {
    already_applied
        .iter()
        .copied()
        .filter(|&idx| {
            !missing
                .iter()
                .any(|&(m, m_stmt)| m < idx && earlier_write_supersedes(m_stmt, &statements[idx]))
        })
        .collect()
}

fn probe_missing(
    probe: &dyn CatalogProbe,
    missing: &[(usize, &Statement)],
) -> Result<Option<Decision>, PlanError> {
    let mut evidence = Vec::with_capacity(missing.len());
    for &(_, statement) in missing {
        match probe.verify(statement)? {
            ProbeVerdict::Holds(found) => evidence.push(found),
            ProbeVerdict::Contradicts(detail) => {
                return Ok(Some(Decision::Refuse {
                    reason: format!("{}: {detail}", statement.kind.label()),
                }));
            }
            ProbeVerdict::Unknown => return Ok(None),
        }
    }
    Ok(evidence
        .into_iter()
        .next()
        .map(|evidence| Decision::Skip(SkipReason::Satisfied { evidence })))
}
