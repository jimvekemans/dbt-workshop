use vdp_vaultspeed_domain::{AlterOp, ObjectKey, ObjectType, StatementGroup, StatementKind};

/// How a group behaves when it is applied again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupNature {
    /// Redefines an object wholesale without data loss; re-run when its definition
    /// differs from the last applied version.
    Replaceable(ObjectKey),
    /// Must run at most once (DDL on tables, DML, or multi-object scripts).
    OnceOnly,
}

impl GroupNature {
    /// - `CREATE OR REPLACE VIEW|PROCEDURE|FUNCTION` (alone or paired only with `DROP` of the same object)
    /// - `CREATE VIEW|PROCEDURE|FUNCTION x` preceded in the group only by `DROP ... x`
    /// - single-statement `ALTER TABLE ... COMMENT`
    ///
    /// A multi-object script (two views, or a view plus trailing DML) is treated as `OnceOnly` so every
    /// statement in the group is checked individually.
    pub fn of(group: &StatementGroup) -> Self {
        let head = group.head();
        let replaceable = match &head.kind {
            StatementKind::Create {
                object, or_replace, ..
            } if object.is_replaceable() => {
                (*or_replace || dropped_before_create(group)) && every_statement_targets_head(group)
            }
            StatementKind::Alter {
                object: ObjectType::Table,
                op: AlterOp::Comment,
            } => group.statements.len() == 1,
            _ => false,
        };
        match head.object_key() {
            Some(key) if replaceable => Self::Replaceable(key),
            _ => Self::OnceOnly,
        }
    }
}

fn dropped_before_create(group: &StatementGroup) -> bool {
    let head = group.head();
    let Some(target) = &head.target else {
        return false;
    };
    group
        .statements
        .iter()
        .any(|s| s.kind.is_drop() && s.target.as_ref().is_some_and(|t| t.same_name(target)))
}

fn every_statement_targets_head(group: &StatementGroup) -> bool {
    let head = group.head();
    let Some(head_target) = &head.target else {
        return false;
    };
    group.statements.iter().all(|s| {
        std::ptr::eq(s, head)
            || (s.kind.is_drop() && s.target.as_ref().is_some_and(|t| t.same_name(head_target)))
    })
}
