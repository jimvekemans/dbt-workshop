//! "It ran" is not "it is still in effect".
//!
//! A ledger entry proves a statement executed once. Its effect can be undone later by
//! another change to the same state: the column was dropped, the table renamed away or
//! rebuilt, the rows wiped by a rebuild. This module finds such later changes.

use std::collections::HashSet;

use crate::ledger::LedgerReader;
use vdp_vaultspeed_domain::{
    AlterOp, Facet, Fingerprint, LedgerEntry, RecordedKind, Statement, StatementGroup,
    StatementKind, current_lifespan,
};

use crate::planner::PlanError;

/// Fingerprints of a group's own statements; entries matching them never supersede the
/// group (the DROP of a DROP + CREATE pair is followed by its own CREATE).
pub(crate) fn own_fingerprints(group: &StatementGroup) -> HashSet<Fingerprint> {
    group
        .statements
        .iter()
        .flat_map(|s| [s.raw_fp, s.effective_fp])
        .collect()
}

pub(crate) fn matches_any_fingerprint(entry: &LedgerEntry, fps: &HashSet<Fingerprint>) -> bool {
    entry.raw_fp.is_some_and(|fp| fps.contains(&fp)) || fps.contains(&entry.effective_fp)
}

/// The sequence of the later change that replaced the state `applied` produced for
/// `statement`, or `None` when the effect still stands.
///
/// Two histories are consulted:
/// - the statement's own state key, where every later entry is inspected so an intermediate
///   change (e.g. a `TRUNCATE` followed by a newer `INSERT`) is not hidden;
/// - for anything but the definition itself, the object's definition: a later `CREATE`,
///   `DROP` or `RENAME` of the table voids its columns, comment and rows.
///
/// Entries whose fingerprint belongs to `own` (this group) or `later_in_plan` (a group
/// later in the same plan) are ignored so retrying a source never undoes its own earlier groups.
/// Only ordered entries (from real runs) can supersede.
pub(crate) fn superseded_since(
    ledger: &dyn LedgerReader,
    statement: &Statement,
    applied: &LedgerEntry,
    own: &HashSet<Fingerprint>,
    later_in_plan: &HashSet<Fingerprint>,
) -> Result<Option<u64>, PlanError> {
    let Some(own_key) = statement.object_key() else {
        return Ok(None);
    };
    let mut keys = vec![(own_key.to_string(), false)];
    if !own_key.is_definition() {
        keys.extend(statement.definition_key().map(|k| (k.to_string(), true)));
    }
    for (key, is_definition_of_target) in keys {
        let history = ledger.object_history(&key)?;
        let relevant = |entry: &&LedgerEntry| {
            entry.sequence > applied.sequence
                && entry.is_ordered()
                && !matches_any_fingerprint(entry, own)
                && !matches_any_fingerprint(entry, later_in_plan)
        };
        if is_definition_of_target {
            if let Some(latest) = history.iter().rev().find(relevant)
                && !same_object_since(ledger, &key, applied, later_in_plan)?
            {
                return Ok(Some(latest.sequence));
            }
            continue;
        }
        if let Some(entry) = history
            .iter()
            .rev()
            .filter(relevant)
            .find(|entry| undoes(entry, &own_key.facet, &statement.kind))
        {
            return Ok(Some(entry.sequence));
        }
    }
    Ok(None)
}

/// Whether the object living under definition key `key` now is the one `applied` acted on: its lifespan
/// began (by a known CREATE) no later than `applied`. Renames carry an object's columns, comment and rows
/// along, so a round trip (`x` → `y` → `x`) after a seed INSERT into `x` leaves the rows in place; only a
/// drop or a re-creation starts a new object. An unknown origin proves nothing, so it counts as replaced.
fn same_object_since(
    ledger: &dyn LedgerReader,
    key: &str,
    applied: &LedgerEntry,
    later_in_plan: &HashSet<Fingerprint>,
) -> Result<bool, PlanError> {
    let lifespan = current_lifespan::<PlanError>(key, &mut |k| {
        Ok(ledger
            .object_history(k)?
            .into_iter()
            .filter(|e| !matches_any_fingerprint(e, later_in_plan))
            .collect())
    })?;
    Ok(lifespan.lives
        && lifespan
            .origin
            .is_some_and(|origin| origin.sequence <= applied.sequence))
}

/// Whether a later change on the same state key undoes `earlier`.
///
/// - Definition and comment hold one value: any different later change replaces it.
/// - A column: `ADD`/`CHANGE` are undone by `DROP COLUMN`; `DROP` by `ADD`/`CHANGE`;
///   `MODIFY` by any later change to the column (its type was redefined again).
/// - Rows accumulate: only `TRUNCATE` (or replacing the table) undoes an `INSERT`.
/// - Other alterations (indexes, ...) accumulate.
pub(crate) fn undoes(later: &LedgerEntry, facet: &Facet, earlier: &StatementKind) -> bool {
    undoes_kind(later.recorded_kind(), facet, earlier)
}

/// Typed version shared between ledger entries and in-plan earlier executed statements.
pub(crate) fn undoes_kind(later: RecordedKind, facet: &Facet, earlier: &StatementKind) -> bool {
    match facet {
        Facet::Definition | Facet::Comment => true,
        Facet::Column(_) => match earlier {
            StatementKind::Alter {
                op: AlterOp::DropColumn { .. },
                ..
            } => matches!(later, RecordedKind::AddColumn | RecordedKind::ChangeColumn),
            StatementKind::Alter {
                op: AlterOp::ModifyColumn { .. },
                ..
            } => true,
            _ => matches!(later, RecordedKind::DropColumn | RecordedKind::ChangeColumn),
        },
        Facet::Data => later == RecordedKind::Truncate,
        Facet::Alteration => false,
    }
}

/// Whether executing `earlier_stmt` earlier in the same plan supersedes `later_stmt`.
pub(crate) fn earlier_write_supersedes(earlier_stmt: &Statement, later_stmt: &Statement) -> bool {
    let Some(own_key) = later_stmt.object_key() else {
        return false;
    };
    if !own_key.is_definition()
        && let (Some(e_def), Some(l_def)) =
            (earlier_stmt.definition_key(), later_stmt.definition_key())
        && e_def == l_def
        && matches!(
            earlier_stmt.kind,
            StatementKind::Create { .. }
                | StatementKind::Drop { .. }
                | StatementKind::Alter {
                    op: AlterOp::Rename { .. },
                    ..
                }
        )
    {
        return true;
    }
    if earlier_stmt.object_key().as_ref() == Some(&own_key) {
        return undoes_kind(
            RecordedKind::parse(&earlier_stmt.kind.label()),
            &own_key.facet,
            &later_stmt.kind,
        );
    }
    false
}
