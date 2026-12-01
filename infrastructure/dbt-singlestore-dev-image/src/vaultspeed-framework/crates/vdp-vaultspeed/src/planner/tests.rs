//! Planner decisions end to end: SQL text is classified by the real pipeline, applied through the real
//! runner into a [`MemoryLedger`], and planned again, so the ledger entries are exactly what a run writes.

use std::sync::Arc;

use vdp_db::DbError;
use vdp_vaultspeed_domain::{
    ArtifactKind, Decision, ExecuteReason, JobInfo, JobName, Layer, ObjectRef, OrderKey, RelPath,
    RunId, SkipReason, SourceKind, Statement, StatementGroup,
};
use vdp_vaultspeed_sql::{ArtifactPipeline, NoRewrite, RoutineAwareSplitter};

use crate::config::{StandaloneDropsSetting, VaultspeedSettings};
use crate::executor::{
    FailurePolicy, NoClassification, PlanRunner, PlanRunnerParts, RunContext, StatementExecutor,
};
use crate::ledger::{LedgerReader, MemoryLedger};
use crate::planner::{CatalogProbe, Planner, ProbeError, ProbeVerdict};
use crate::sources::{DropCreatePairing, GroupingStrategy};
use crate::wiring;

#[derive(Debug)]
struct Succeeds;

impl StatementExecutor for Succeeds {
    fn execute(&self, _: &str) -> Result<Option<i64>, DbError> {
        Ok(None)
    }
}

#[derive(Debug)]
struct Catalog(Option<bool>);

impl CatalogProbe for Catalog {
    fn verify(&self, _: &Statement) -> Result<ProbeVerdict, ProbeError> {
        Ok(ProbeVerdict::Unknown)
    }

    fn exists(&self, _: &ObjectRef) -> Result<Option<bool>, ProbeError> {
        Ok(self.0)
    }
}

struct Lab {
    ledger: Arc<MemoryLedger>,
    pipeline: ArtifactPipeline,
    planner: Planner,
}

impl Lab {
    fn new(database: &str, probe: Option<Catalog>) -> Self {
        let mut settings = VaultspeedSettings::default();
        settings.planning.standalone_drops = StandaloneDropsSetting::Execute;
        let probe = probe.map(|catalog| Arc::new(catalog) as Arc<dyn CatalogProbe>);
        Self {
            ledger: Arc::new(MemoryLedger::new()),
            pipeline: ArtifactPipeline::new(
                Arc::new(RoutineAwareSplitter),
                vec![],
                Arc::new(NoRewrite),
            )
            .with_default_database(database),
            planner: wiring::planner(&settings, probe),
        }
    }

    fn groups(&self, sql: &str, order: u32) -> Vec<StatementGroup> {
        let statements = self.pipeline.statements(sql).unwrap();
        DropCreatePairing
            .group(statements)
            .into_iter()
            .enumerate()
            .map(|(ordinal, statements)| StatementGroup {
                id: vdp_vaultspeed_domain::GroupId::new("PML", &RelPath::new("t.sql"), ordinal),
                info: JobInfo {
                    artifact: ArtifactKind::Ddl,
                    job: JobName::from_file_stem("T"),
                    rel_path: RelPath::new("t.sql"),
                    layer: Layer::NotApplicable,
                    order: OrderKey::new(vec![order]),
                },
                ordinal,
                statements,
            })
            .collect()
    }

    fn plan(&self, sql: &str, order: u32) -> Vec<Decision> {
        let plan = self
            .planner
            .plan(
                &SourceKind::Pml,
                self.groups(sql, order),
                self.ledger.as_ref(),
            )
            .unwrap();
        plan.groups().map(|(_, p)| p.decision.clone()).collect()
    }

    /// Plans and runs the script; what the planner decided to execute lands in the ledger.
    fn deploy(&self, sql: &str) {
        let plan = self
            .planner
            .plan(&SourceKind::Pml, self.groups(sql, 1), self.ledger.as_ref())
            .unwrap();
        let runner = PlanRunner::new(PlanRunnerParts {
            executor: Arc::new(Succeeds),
            classifier: Arc::new(NoClassification),
            ledger: self.ledger.clone(),
            skip_dependents: false,
        });
        let ctx = RunContext {
            run_id: RunId::from_string("lab"),
            environment: "LDV".into(),
            git_sha: None,
        };
        runner.run(&plan, &ctx, FailurePolicy::Continue).unwrap();
    }

    fn with_settings(settings: &VaultspeedSettings, probe: Option<Catalog>) -> Self {
        let probe = probe.map(|catalog| Arc::new(catalog) as Arc<dyn CatalogProbe>);
        Self {
            ledger: Arc::new(MemoryLedger::new()),
            pipeline: ArtifactPipeline::new(
                Arc::new(RoutineAwareSplitter),
                vec![],
                Arc::new(NoRewrite),
            ),
            planner: wiring::planner(settings, probe),
        }
    }

    fn group(
        &self,
        artifact: ArtifactKind,
        rel_path: &str,
        layer: &Layer,
        order: u32,
        sql: &str,
    ) -> Vec<StatementGroup> {
        let statements = self.pipeline.statements(sql).unwrap();
        let raw_groups = if artifact == ArtifactKind::Ddl {
            DropCreatePairing.group(statements)
        } else {
            vec![statements]
        };
        let stem = rel_path
            .rsplit('/')
            .next()
            .unwrap_or(rel_path)
            .strip_suffix(".sql")
            .unwrap_or(rel_path);
        raw_groups
            .into_iter()
            .enumerate()
            .map(|(ordinal, statements)| StatementGroup {
                id: vdp_vaultspeed_domain::GroupId::new("TEST", &RelPath::new(rel_path), ordinal),
                info: JobInfo {
                    artifact,
                    job: JobName::from_file_stem(stem),
                    rel_path: RelPath::new(rel_path),
                    layer: layer.clone(),
                    order: OrderKey::new(vec![order]),
                },
                ordinal,
                statements,
            })
            .collect()
    }

    fn run_groups(&self, source: &SourceKind, groups: Vec<StatementGroup>) {
        let plan = self
            .planner
            .plan(source, groups, self.ledger.as_ref())
            .unwrap();
        let runner = PlanRunner::new(PlanRunnerParts {
            executor: Arc::new(Succeeds),
            classifier: Arc::new(NoClassification),
            ledger: self.ledger.clone(),
            skip_dependents: false,
        });
        let ctx = RunContext {
            run_id: RunId::from_string("lab"),
            environment: "LDV".into(),
            git_sha: None,
        };
        runner.run(&plan, &ctx, FailurePolicy::Continue).unwrap();
    }

    fn only(&self, sql: &str) -> Decision {
        let mut decisions = self.plan(sql, 1);
        assert_eq!(decisions.len(), 1, "{decisions:?}");
        decisions.remove(0)
    }
}

const CREATE_X: &str = "CREATE TABLE s.x (a INT)";

#[test]
fn a_create_after_its_table_was_renamed_away_runs_again() {
    let lab = Lab::new("", None);
    lab.deploy(CREATE_X);
    lab.deploy("ALTER TABLE s.x RENAME TO s.x_old");
    assert_eq!(
        lab.only(CREATE_X),
        Decision::Execute(ExecuteReason::Stale { since: 2 })
    );
    // The renamed table itself is what lives under the new name.
    let history = lab.ledger.object_history("relation:s.x_old").unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].renamed_to.as_deref(), Some("relation:s.x_old"));
}

#[test]
fn a_rename_round_trip_leaves_the_create_applied() {
    let lab = Lab::new("", None);
    lab.deploy(CREATE_X);
    lab.deploy("ALTER TABLE s.x RENAME TO s.y");
    lab.deploy("ALTER TABLE s.y RENAME TO s.x");
    assert_eq!(
        lab.only(CREATE_X),
        Decision::Skip(SkipReason::AlreadyApplied { sequence: 1 })
    );
}

#[test]
fn a_create_after_a_drop_runs_again_and_standing_creates_skip() {
    let lab = Lab::new("", None);
    lab.deploy(CREATE_X);
    assert_eq!(
        lab.only(CREATE_X),
        Decision::Skip(SkipReason::AlreadyApplied { sequence: 1 })
    );
    lab.deploy("DROP TABLE s.x");
    assert_eq!(
        lab.only(CREATE_X),
        Decision::Execute(ExecuteReason::Stale { since: 2 })
    );
}

#[test]
fn a_drop_and_create_pair_that_stands_is_skipped_as_a_whole() {
    let lab = Lab::new("", None);
    let pair = "DROP TABLE IF EXISTS s.x; CREATE TABLE s.x (a INT)";
    lab.deploy(pair);
    lab.deploy("ALTER TABLE s.x RENAME TO s.y");
    lab.deploy("ALTER TABLE s.y RENAME TO s.x");
    assert_eq!(
        lab.only(pair),
        Decision::Skip(SkipReason::AlreadyApplied { sequence: 2 })
    );
}

#[test]
fn a_rebuild_of_a_table_that_came_from_a_rename_is_refused() {
    let lab = Lab::new("", None);
    lab.deploy("CREATE TABLE s.a (a INT)");
    lab.deploy("ALTER TABLE s.a RENAME TO s.y");
    // Order number 5 is protected: DROP + CREATE with another definition would destroy a's data.
    let decisions = lab.plan("DROP TABLE IF EXISTS s.y; CREATE TABLE s.y (b INT)", 5);
    let [Decision::Refuse { reason }] = decisions.as_slice() else {
        panic!("expected a refusal, got {decisions:?}");
    };
    assert!(reason.starts_with("rebuild-guard"), "{reason}");
}

#[test]
fn unqualified_pml_renames_use_the_environments_database() {
    let lab = Lab::new("edw", None);
    lab.deploy("CREATE TABLE edw.x (a INT)");
    lab.deploy("ALTER TABLE x RENAME TO x_old");
    assert_eq!(
        lab.only("CREATE TABLE edw.x (a INT)"),
        Decision::Execute(ExecuteReason::Stale { since: 2 })
    );
    // Without the default database the two spellings stay different objects (the old bug).
    let blind = Lab::new("", None);
    blind.deploy("CREATE TABLE edw.x (a INT)");
    blind.deploy("ALTER TABLE x RENAME TO x_old");
    assert!(matches!(
        blind.only("CREATE TABLE edw.x (a INT)"),
        Decision::Skip(SkipReason::AlreadyApplied { .. })
    ));
}

#[test]
fn a_probe_that_misses_the_table_makes_an_applied_create_run_again() {
    let lab = Lab::new("", Some(Catalog(Some(false))));
    lab.deploy(CREATE_X);
    let decision = lab.only(CREATE_X);
    let Decision::Execute(ExecuteReason::Vanished { detail }) = decision else {
        panic!("expected vanished, got {decision:?}");
    };
    assert!(detail.contains("s.x"), "{detail}");

    // Present, or unknown to the probe: the ledger stands.
    for answer in [Some(true), None] {
        let lab = Lab::new("", Some(Catalog(answer)));
        lab.deploy(CREATE_X);
        assert!(matches!(
            lab.only(CREATE_X),
            Decision::Skip(SkipReason::AlreadyApplied { .. })
        ));
    }
}

#[test]
fn rows_and_columns_travel_with_a_rename_round_trip() {
    let lab = Lab::new("", None);
    lab.deploy(CREATE_X);
    lab.deploy("INSERT INTO s.x VALUES (1)");
    lab.deploy("ALTER TABLE s.x ADD COLUMN b INT");
    lab.deploy("ALTER TABLE s.x RENAME TO s.y");
    lab.deploy("ALTER TABLE s.y RENAME TO s.x");
    // Same table, same rows: re-running the seed would duplicate them.
    assert!(matches!(
        lab.only("INSERT INTO s.x VALUES (1)"),
        Decision::Skip(SkipReason::AlreadyApplied { .. })
    ));
    assert!(matches!(
        lab.only("ALTER TABLE s.x ADD COLUMN b INT"),
        Decision::Skip(SkipReason::AlreadyApplied { .. })
    ));
}

#[test]
fn rows_of_a_dropped_and_recreated_table_are_stale() {
    let lab = Lab::new("", None);
    lab.deploy(CREATE_X);
    lab.deploy("INSERT INTO s.x VALUES (1)");
    lab.deploy("DROP TABLE s.x");
    lab.deploy("CREATE TABLE s.x (a INT, b INT)");
    assert!(matches!(
        lab.only("INSERT INTO s.x VALUES (1)"),
        Decision::Execute(ExecuteReason::Stale { .. })
    ));
}

#[test]
fn exclusion_and_always_run_policies_apply_first() {
    let settings = VaultspeedSettings::default();
    let lab = Lab::with_settings(&settings, None);
    let src = SourceKind::Generation("100_DDL".parse().unwrap());

    let mut groups = Vec::new();
    groups.extend(lab.group(
        ArtifactKind::Ddl,
        "10_DDL_SCHEMAS_INIT.sql",
        &Layer::NotApplicable,
        1,
        "CREATE TABLE s.a (id INT)",
    ));
    groups.extend(lab.group(
        ArtifactKind::Ddl,
        "MIGR/20_move.sql",
        &Layer::NotApplicable,
        1,
        "CREATE TABLE s.b (id INT)",
    ));
    groups.extend(lab.group(
        ArtifactKind::Ddl,
        "30_drop_view.sql",
        &Layer::NotApplicable,
        1,
        "DROP VIEW IF EXISTS s.v",
    ));
    let plan = lab.planner.plan(&src, groups, lab.ledger.as_ref()).unwrap();
    let by_path: std::collections::BTreeMap<_, _> = plan
        .groups()
        .map(|(_, p)| {
            (
                p.group.info.rel_path.as_str().to_owned(),
                p.decision.clone(),
            )
        })
        .collect();
    assert!(matches!(
        &by_path["10_DDL_SCHEMAS_INIT.sql"],
        Decision::Skip(SkipReason::Excluded { rule }) if rule.contains("DDL_SCHEMAS")
    ));
    assert!(matches!(
        &by_path["MIGR/20_move.sql"],
        Decision::Skip(SkipReason::Excluded { rule }) if rule.contains("/MIGR/")
    ));
    assert!(matches!(
        &by_path["30_drop_view.sql"],
        Decision::Skip(SkipReason::Excluded { rule }) if rule.contains("standalone")
    ));

    // PML always runs even when identical SQL was previously applied.
    let pml_group = lab.group(
        ArtifactKind::Pml,
        "01_seed.sql",
        &Layer::NotApplicable,
        1,
        "INSERT INTO s.x VALUES (1)",
    );
    lab.run_groups(&SourceKind::Pml, pml_group.clone());
    let plan_again = lab
        .planner
        .plan(&SourceKind::Pml, pml_group, lab.ledger.as_ref())
        .unwrap();
    let pml_decisions: Vec<_> = plan_again.groups().map(|(_, p)| &p.decision).collect();
    assert_eq!(
        pml_decisions,
        [&Decision::Execute(ExecuteReason::AlwaysRun)]
    );

    // standalone_drops = Execute runs standalone DROPs.
    let mut exec_drops = settings;
    exec_drops.planning.standalone_drops = StandaloneDropsSetting::Execute;
    let exec_lab = Lab::with_settings(&exec_drops, None);
    let drop_group = exec_lab.group(
        ArtifactKind::Ddl,
        "30_drop_view.sql",
        &Layer::NotApplicable,
        1,
        "DROP VIEW IF EXISTS s.v",
    );
    let drop_plan = exec_lab
        .planner
        .plan(&src, drop_group, exec_lab.ledger.as_ref())
        .unwrap();
    let drop_decisions: Vec<_> = drop_plan.groups().map(|(_, p)| &p.decision).collect();
    assert_eq!(drop_decisions, [&Decision::Execute(ExecuteReason::New)]);
}

#[test]
fn replaceable_policy_handles_view_changes_and_non_latest_staleness() {
    let settings = VaultspeedSettings::default();
    let lab = Lab::with_settings(&settings, None);
    let src = SourceKind::Generation("100_COMP".parse().unwrap());

    let view_v1 = lab.group(
        ArtifactKind::Etl,
        "v_item.sql",
        &Layer::NotApplicable,
        1,
        "CREATE OR REPLACE VIEW s.v AS SELECT 1",
    );
    lab.run_groups(&src, view_v1.clone());
    let same = lab
        .planner
        .plan(&src, view_v1, lab.ledger.as_ref())
        .unwrap();
    assert!(matches!(
        same.groups().next().unwrap().1.decision,
        Decision::Skip(SkipReason::AlreadyApplied { .. })
    ));

    let view_v2 = lab.group(
        ArtifactKind::Etl,
        "v_item.sql",
        &Layer::NotApplicable,
        1,
        "CREATE OR REPLACE VIEW s.v AS SELECT 2",
    );
    let changed = lab
        .planner
        .plan(&src, view_v2.clone(), lab.ledger.as_ref())
        .unwrap();
    assert!(matches!(
        changed.groups().next().unwrap().1.decision,
        Decision::Execute(ExecuteReason::Changed { .. })
    ));

    // A -> B -> A must be Changed, not skipped via stale v1 ledger row.
    lab.run_groups(&src, view_v2);
    let view_back_to_v1 = lab.group(
        ArtifactKind::Etl,
        "v_item.sql",
        &Layer::NotApplicable,
        1,
        "CREATE OR REPLACE VIEW s.v AS SELECT 1",
    );
    let revert = lab
        .planner
        .plan(&src, view_back_to_v1, lab.ledger.as_ref())
        .unwrap();
    assert!(
        matches!(
            revert.groups().next().unwrap().1.decision,
            Decision::Execute(ExecuteReason::Changed { .. })
        ),
        "reverting a view from v2 back to v1 must not skip on stale v1 ledger row"
    );
}

#[test]
fn once_only_skips_partial_group_statements_and_rechecks_planned_writes() {
    use crate::ledger::LedgerWriter as _;
    use vdp_vaultspeed_domain::{LedgerEntry, LedgerOutcome};

    let settings = VaultspeedSettings::default();
    let lab = Lab::with_settings(&settings, None);
    let src = SourceKind::Generation("100_COMP".parse().unwrap());

    // Multi-statement group ending with INSERT is handled by OnceOnlyPolicy with skip_statements.
    let multi = lab.group(
        ArtifactKind::Etl,
        "multi.sql",
        &Layer::NotApplicable,
        2,
        "CREATE OR REPLACE VIEW s.mv AS SELECT 1; INSERT INTO s.log VALUES ('v1');",
    );
    lab.ledger
        .record(LedgerEntry {
            sequence: 0,
            run_id: RunId::from_string("partial"),
            source: "100_COMP".into(),
            job: "multi".into(),
            rel_path: "multi.sql".into(),
            statement_kind: "CREATE VIEW".into(),
            object_key: multi[0].statements[0].object_key().map(|k| k.to_string()),
            renamed_to: None,
            raw_fp: Some(multi[0].statements[0].raw_fp),
            effective_fp: multi[0].statements[0].effective_fp,
            outcome: LedgerOutcome::Applied,
            detail: None,
            recorded_at: chrono::Utc::now(),
            git_sha: None,
        })
        .unwrap();
    let resume_plan = lab.planner.plan(&src, multi, lab.ledger.as_ref()).unwrap();
    let planned = resume_plan.groups().next().unwrap().1;
    assert_eq!(planned.decision, Decision::Execute(ExecuteReason::New));
    assert_eq!(planned.skip_statements, vec![0]);

    // 01_drop_late runs before 02_create_late so earlier_write_supersedes makes 02_create_late run.
    let mut later_settings = settings;
    later_settings.planning.standalone_drops = StandaloneDropsSetting::Execute;
    let later_lab = Lab::with_settings(&later_settings, None);
    let initial = later_lab.group(
        ArtifactKind::Ddl,
        "02_create_late.sql",
        &Layer::NotApplicable,
        2,
        "CREATE TABLE s.late (id INT)",
    );
    later_lab.run_groups(&src, initial);
    let mut multi_plan = later_lab.group(
        ArtifactKind::Ddl,
        "01_drop_late.sql",
        &Layer::NotApplicable,
        1,
        "DROP TABLE s.late",
    );
    multi_plan.extend(later_lab.group(
        ArtifactKind::Ddl,
        "02_create_late.sql",
        &Layer::NotApplicable,
        2,
        "CREATE TABLE s.late (id INT)",
    ));
    let later_plan = later_lab
        .planner
        .plan(&src, multi_plan, later_lab.ledger.as_ref())
        .unwrap();
    let later_decisions: Vec<_> = later_plan
        .groups()
        .map(|(_, p)| p.decision.clone())
        .collect();
    assert_eq!(later_decisions[0], Decision::Execute(ExecuteReason::New));
    assert_eq!(later_decisions[1], Decision::Execute(ExecuteReason::New));
}

#[test]
fn downgrade_and_rebuild_guards_enforce_constraints() {
    let settings = VaultspeedSettings::default();
    let lab = Lab::with_settings(&settings, None);
    let newer = SourceKind::Generation("200_DDL".parse().unwrap());
    let older = SourceKind::Generation("100_DDL".parse().unwrap());

    let g200 = lab.group(
        ArtifactKind::Ddl,
        "05_hist_tbl.sql",
        &Layer::NotApplicable,
        5,
        "CREATE TABLE s.hist_tbl (a INT)",
    );
    lab.run_groups(&newer, g200);

    let g100 = lab.group(
        ArtifactKind::Ddl,
        "05_hist_tbl.sql",
        &Layer::NotApplicable,
        5,
        "CREATE TABLE s.hist_tbl (a INT, b INT)",
    );
    let refused_plan = lab.planner.plan(&older, g100, lab.ledger.as_ref()).unwrap();
    assert!(matches!(
        &refused_plan.groups().next().unwrap().1.decision,
        Decision::Refuse { reason } if reason.starts_with("downgrade-guard")
    ));

    let mut rollback_settings = settings;
    rollback_settings.planning.allow_downgrades = true;
    let rollback_lab = Lab::with_settings(&rollback_settings, None);
    rollback_lab.run_groups(
        &newer,
        rollback_lab.group(
            ArtifactKind::Ddl,
            "05_hist_tbl.sql",
            &Layer::NotApplicable,
            5,
            "CREATE TABLE s.hist_tbl (a INT)",
        ),
    );
    let rollback_plan = rollback_lab
        .planner
        .plan(
            &older,
            rollback_lab.group(
                ArtifactKind::Ddl,
                "05_alter.sql",
                &Layer::NotApplicable,
                5,
                "ALTER TABLE s.hist_tbl ADD COLUMN b INT",
            ),
            rollback_lab.ledger.as_ref(),
        )
        .unwrap();
    assert_eq!(
        rollback_plan.groups().next().unwrap().1.decision,
        Decision::Execute(ExecuteReason::New)
    );

    // Unprotected order number allows DROP + CREATE rebuilds.
    lab.run_groups(
        &older,
        lab.group(
            ArtifactKind::Ddl,
            "02_stage_tbl.sql",
            &Layer::NotApplicable,
            2,
            "CREATE TABLE s.stage_tbl (a INT)",
        ),
    );
    let unprotected_plan = lab
        .planner
        .plan(
            &newer,
            lab.group(
                ArtifactKind::Ddl,
                "02_stage_tbl.sql",
                &Layer::NotApplicable,
                2,
                "DROP TABLE IF EXISTS s.stage_tbl; CREATE TABLE s.stage_tbl (b INT)",
            ),
            lab.ledger.as_ref(),
        )
        .unwrap();
    assert_eq!(
        unprotected_plan.groups().next().unwrap().1.decision,
        Decision::Execute(ExecuteReason::New)
    );
}

#[test]
fn phasing_orders_ddl_and_etl_layers() {
    let settings = VaultspeedSettings::default();
    let lab = Lab::with_settings(&settings, None);
    let mut mixed = Vec::new();
    mixed.extend(lab.group(
        ArtifactKind::Etl,
        "EXT/01_other.sql",
        &Layer::Other("EXT".into()),
        1,
        "INSERT INTO s.t VALUES (1)",
    ));
    mixed.extend(lab.group(
        ArtifactKind::Ddl,
        "05_rdv.sql",
        &Layer::NotApplicable,
        5,
        "CREATE TABLE s.rdv_t (id INT)",
    ));
    mixed.extend(lab.group(
        ArtifactKind::Etl,
        "BUSINESS_VAULT_LAYER/01_bv.sql",
        &Layer::BusinessVault,
        1,
        "INSERT INTO s.bv VALUES (1)",
    ));
    mixed.extend(lab.group(
        ArtifactKind::Ddl,
        "01_src.sql",
        &Layer::NotApplicable,
        1,
        "CREATE TABLE s.src_t (id INT)",
    ));
    mixed.extend(lab.group(
        ArtifactKind::Etl,
        "DELTA_FIREWALL_LAYER/01_df.sql",
        &Layer::DeltaFirewall,
        1,
        "INSERT INTO s.df VALUES (1)",
    ));
    let comp = SourceKind::Generation("300_COMP".parse().unwrap());
    let phased = lab.planner.plan(&comp, mixed, lab.ledger.as_ref()).unwrap();
    let phase_names: Vec<_> = phased.phases.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        phase_names,
        [
            "ddl:non-rdv",
            "ddl:rdv",
            "etl:delta-firewall",
            "etl:business-vault",
            "etl:remaining"
        ]
    );
}
