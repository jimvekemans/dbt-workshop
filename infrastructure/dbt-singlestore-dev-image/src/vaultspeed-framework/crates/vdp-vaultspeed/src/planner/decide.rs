use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::ledger::LedgerReader;
use vdp_vaultspeed_domain::{
    Decision, ExecuteReason, Fingerprint, GroupId, PlanPhase, PlannedGroup, SkipReason, SourceKind,
    SourcePlan, Statement, StatementGroup,
};

use crate::planner::{
    DecisionContext, ExecutionGuard, GroupNature, IdempotencyPolicy, PhaseStrategy, PlanError,
    PolicyVerdict,
};

/// Builds the plan for one source.
#[derive(Debug, Clone)]
pub struct Planner {
    policies: Vec<Arc<dyn IdempotencyPolicy>>,
    guards: Vec<Arc<dyn ExecutionGuard>>,
    phasing: Arc<dyn PhaseStrategy>,
}

impl Planner {
    /// `policies` are consulted in order and the first verdict wins; `guards` may then
    /// veto an `Execute` verdict.
    pub fn new(
        policies: Vec<Arc<dyn IdempotencyPolicy>>,
        guards: Vec<Arc<dyn ExecutionGuard>>,
        phasing: Arc<dyn PhaseStrategy>,
    ) -> Self {
        Self {
            policies,
            guards,
            phasing,
        }
    }

    /// Plans `source`: orders `groups` into phases, decides every group and skips repeats of statements an earlier group of the
    /// plan already executes.
    ///
    /// # Errors
    ///
    /// [`PlanError::Ledger`] when the ledger cannot be read; [`PlanError::Probe`] when the catalog probe fails;
    /// [`PlanError::Undecided`] when no policy decided a group.
    pub fn plan(
        &self,
        source: &SourceKind,
        groups: Vec<StatementGroup>,
        ledger: &dyn LedgerReader,
    ) -> Result<SourcePlan, PlanError> {
        let ordered = self.phasing.phases(groups);
        let mut remaining_counts: HashMap<Fingerprint, usize> = HashMap::new();
        for (_, phase_groups) in &ordered {
            for group in phase_groups {
                for statement in &group.statements {
                    *remaining_counts.entry(statement.raw_fp).or_default() += 1;
                    *remaining_counts.entry(statement.effective_fp).or_default() += 1;
                }
            }
        }

        let mut executed_by: HashMap<Fingerprint, GroupId> = HashMap::new();
        let mut planned_writes: Vec<Statement> = Vec::new();
        let mut phases = Vec::with_capacity(ordered.len());
        for (name, groups) in ordered {
            let mut planned = Vec::with_capacity(groups.len());
            for group in groups {
                remove_group_fingerprints(&group, &mut remaining_counts);
                let later_in_plan: HashSet<Fingerprint> =
                    remaining_counts.keys().copied().collect();
                let ctx = DecisionContext {
                    source,
                    ledger,
                    later_in_plan: &later_in_plan,
                    planned_writes: &planned_writes,
                };
                let mut verdict = self.decide(&group, ctx)?;
                if let Some(first) = duplicate_of(&group, &verdict.decision, &executed_by) {
                    verdict = PolicyVerdict::from(Decision::Skip(SkipReason::DuplicateInPlan {
                        group: first.to_string(),
                    }));
                } else if verdict.decision.is_execute() {
                    for (idx, statement) in group.statements.iter().enumerate() {
                        if !verdict.skip_statements.contains(&idx) {
                            executed_by
                                .entry(statement.raw_fp)
                                .or_insert_with(|| group.id.clone());
                            planned_writes.push(statement.clone());
                        }
                    }
                }
                planned.push(PlannedGroup {
                    group,
                    decision: verdict.decision,
                    skip_statements: verdict.skip_statements,
                });
            }
            phases.push(PlanPhase {
                name,
                groups: planned,
            });
        }
        Ok(SourcePlan {
            source: source.clone(),
            phases,
        })
    }

    fn decide(
        &self,
        group: &StatementGroup,
        ctx: DecisionContext<'_>,
    ) -> Result<PolicyVerdict, PlanError> {
        let mut verdict = None;
        for policy in &self.policies {
            if let Some(found) = policy.decide(group, ctx)? {
                verdict = Some(found);
                break;
            }
        }
        let verdict = verdict.ok_or_else(|| PlanError::Undecided(group.id.to_string()))?;
        if verdict.decision.is_execute() {
            for guard in &self.guards {
                if let Some(reason) = guard.veto(group, &verdict.decision, ctx)? {
                    return Ok(PolicyVerdict::from(Decision::Refuse {
                        reason: format!("{}: {reason}", guard.name()),
                    }));
                }
            }
        }
        Ok(verdict)
    }
}

fn remove_group_fingerprints(group: &StatementGroup, counts: &mut HashMap<Fingerprint, usize>) {
    for statement in &group.statements {
        for fp in [statement.raw_fp, statement.effective_fp] {
            if let Some(count) = counts.get_mut(&fp) {
                if *count <= 1 {
                    counts.remove(&fp);
                } else {
                    *count -= 1;
                }
            }
        }
    }
}

/// A run-once group whose every statement an earlier group of this plan already
/// executes (the same ALTER in two jobs of one COMP, the same seed INSERT twice). Running
/// it again would at best fail and at worst duplicate rows or wipe a fresh table.
/// Replaceable redefinitions and staged PML are exempt: re-running them is harmless or
/// intended.
fn duplicate_of<'a>(
    group: &StatementGroup,
    decision: &Decision,
    executed_by: &'a HashMap<Fingerprint, GroupId>,
) -> Option<&'a GroupId> {
    let Decision::Execute(
        ExecuteReason::New | ExecuteReason::Stale { .. } | ExecuteReason::Vanished { .. },
    ) = decision
    else {
        return None;
    };
    if GroupNature::of(group) != GroupNature::OnceOnly {
        return None;
    }
    let mut first = None;
    for statement in &group.statements {
        let earlier = executed_by.get(&statement.raw_fp)?;
        first.get_or_insert(earlier);
    }
    first
}
