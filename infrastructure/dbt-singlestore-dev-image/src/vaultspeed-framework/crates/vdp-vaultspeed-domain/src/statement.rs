use serde::{Deserialize, Serialize};

use crate::{Facet, Fingerprint, ObjectKey, ObjectRef, ObjectType};

const fn default_alter_object() -> ObjectType {
    ObjectType::Table
}

/// What a single SQL statement does, as far as idempotency is concerned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StatementKind {
    Create {
        object: ObjectType,
        or_replace: bool,
        if_not_exists: bool,
    },
    Drop {
        object: ObjectType,
        if_exists: bool,
    },
    Alter {
        #[serde(default = "default_alter_object")]
        object: ObjectType,
        op: AlterOp,
    },
    Truncate,
    Insert,
    Update,
    Delete,
    Merge,
    Replace,
    Call,
    Set,
    Select,
    Use,
    Other,
}

/// The single operation performed by an `ALTER TABLE`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AlterOp {
    AddColumn {
        column: String,
        data_type: String,
    },
    ModifyColumn {
        column: String,
        data_type: String,
    },
    ChangeColumn {
        column: String,
    },
    DropColumn {
        column: String,
    },
    Rename {
        to: ObjectRef,
    },
    Comment,
    /// Several comma-separated operations in one statement.
    Multiple,
    Other,
}

impl StatementKind {
    /// Rank used to order statements of one job: DROP < CREATE < ALTER < rest (in file order).
    pub const fn rank(&self) -> u8 {
        match self {
            Self::Drop { .. } => 0,
            Self::Create { .. } => 10,
            Self::Alter { .. } => 20,
            _ => 30,
        }
    }

    /// Whether the statement is a DROP.
    pub const fn is_drop(&self) -> bool {
        matches!(self, Self::Drop { .. })
    }

    /// Whether the statement is a CREATE.
    pub const fn is_create(&self) -> bool {
        matches!(self, Self::Create { .. })
    }

    /// Human readable label, e.g. `CREATE OR REPLACE PROCEDURE` or `ALTER TABLE ADD COLUMN`.
    pub fn label(&self) -> String {
        match self {
            Self::Create {
                object, or_replace, ..
            } => format!(
                "CREATE {}{}",
                if *or_replace { "OR REPLACE " } else { "" },
                object.as_str().to_uppercase()
            ),
            Self::Drop { object, .. } => format!("DROP {}", object.as_str().to_uppercase()),
            Self::Alter { object, op } => {
                let suffix = match op {
                    AlterOp::AddColumn { .. } => " ADD COLUMN",
                    AlterOp::ModifyColumn { .. } => " MODIFY COLUMN",
                    AlterOp::ChangeColumn { .. } => " CHANGE COLUMN",
                    AlterOp::DropColumn { .. } => " DROP COLUMN",
                    AlterOp::Rename { .. } => " RENAME",
                    AlterOp::Comment => " COMMENT",
                    AlterOp::Multiple => " (MULTIPLE)",
                    AlterOp::Other => "",
                };
                format!("ALTER {}{suffix}", object.as_str().to_uppercase())
            }
            Self::Truncate => "TRUNCATE".into(),
            Self::Insert => "INSERT".into(),
            Self::Update => "UPDATE".into(),
            Self::Delete => "DELETE".into(),
            Self::Merge => "MERGE".into(),
            Self::Replace => "REPLACE".into(),
            Self::Call => "CALL".into(),
            Self::Set => "SET".into(),
            Self::Select => "SELECT".into(),
            Self::Use => "USE".into(),
            Self::Other => "OTHER".into(),
        }
    }
}

/// One executable SQL statement with its provenance and identities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Statement {
    /// Text exactly as `VaultSpeed` (or the PML author) wrote it.
    pub raw: String,
    /// Text after preprocessing and rewrite rules; this is what gets executed.
    pub effective: String,
    pub kind: StatementKind,
    pub target: Option<ObjectRef>,
    /// Identity used for decisions: stable when rewrite rules change.
    pub raw_fp: Fingerprint,
    /// Identity of what actually ran; used for audit and for legacy state that only
    /// recorded executed SQL.
    pub effective_fp: Fingerprint,
    /// Ids of the rewrite rules that changed this statement.
    pub applied_rules: Vec<String>,
}

impl Statement {
    /// The ledger key of the state this statement changes (see [`Facet`]). Statements
    /// that change no tracked state (`CALL`, `SET`, `SELECT`, ...) have none.
    pub fn object_key(&self) -> Option<ObjectKey> {
        let object = self.target.clone()?;
        let facet = match &self.kind {
            StatementKind::Create { .. } | StatementKind::Drop { .. } => Facet::Definition,
            StatementKind::Alter { op, .. } => match op {
                AlterOp::Comment => Facet::Comment,
                AlterOp::AddColumn { column, .. }
                | AlterOp::ModifyColumn { column, .. }
                | AlterOp::ChangeColumn { column }
                | AlterOp::DropColumn { column } => Facet::Column(column.clone()),
                AlterOp::Rename { .. } => Facet::Definition,
                AlterOp::Multiple | AlterOp::Other => Facet::Alteration,
            },
            StatementKind::Insert
            | StatementKind::Update
            | StatementKind::Delete
            | StatementKind::Merge
            | StatementKind::Replace
            | StatementKind::Truncate => Facet::Data,
            StatementKind::Call
            | StatementKind::Set
            | StatementKind::Select
            | StatementKind::Use
            | StatementKind::Other => return None,
        };
        Some(ObjectKey { object, facet })
    }

    /// The definition key of the object this statement targets. Everything recorded
    /// about an object (columns, rows, comment) is void once its definition is replaced.
    pub fn definition_key(&self) -> Option<ObjectKey> {
        self.target.clone().map(ObjectKey::definition)
    }
}

/// Typed classification parsed back from a ledger entry's `statement_kind` label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordedKind {
    Create,
    Drop,
    Rename,
    AddColumn,
    ModifyColumn,
    ChangeColumn,
    DropColumn,
    Comment,
    Truncate,
    Other,
}

impl RecordedKind {
    /// Parses a stored `StatementKind::label()` string into its semantic kind.
    pub fn parse(label: &str) -> Self {
        if label == "CREATE" || label.starts_with("CREATE ") {
            Self::Create
        } else if label == "DROP" || label.starts_with("DROP ") {
            Self::Drop
        } else if label == "TRUNCATE" {
            Self::Truncate
        } else if let Some(rest) = label.strip_prefix("ALTER ") {
            if rest.ends_with(" RENAME") {
                Self::Rename
            } else if rest.ends_with(" ADD COLUMN") {
                Self::AddColumn
            } else if rest.ends_with(" MODIFY COLUMN") {
                Self::ModifyColumn
            } else if rest.ends_with(" CHANGE COLUMN") {
                Self::ChangeColumn
            } else if rest.ends_with(" DROP COLUMN") {
                Self::DropColumn
            } else if rest.ends_with(" COMMENT") {
                Self::Comment
            } else {
                Self::Other
            }
        } else {
            Self::Other
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alter_labels_use_their_object_type() {
        let view_alter = StatementKind::Alter {
            object: ObjectType::View,
            op: AlterOp::Other,
        };
        assert_eq!(view_alter.label(), "ALTER VIEW");
        let table_rename = StatementKind::Alter {
            object: ObjectType::Table,
            op: AlterOp::Rename {
                to: ObjectRef::new(ObjectType::Table, Some("s"), "t2"),
            },
        };
        assert_eq!(table_rename.label(), "ALTER TABLE RENAME");
    }

    #[test]
    fn recorded_kind_round_trips_from_labels() {
        let cases = [
            (
                StatementKind::Create {
                    object: ObjectType::Table,
                    or_replace: false,
                    if_not_exists: true,
                },
                RecordedKind::Create,
            ),
            (
                StatementKind::Create {
                    object: ObjectType::View,
                    or_replace: true,
                    if_not_exists: false,
                },
                RecordedKind::Create,
            ),
            (
                StatementKind::Drop {
                    object: ObjectType::View,
                    if_exists: true,
                },
                RecordedKind::Drop,
            ),
            (
                StatementKind::Alter {
                    object: ObjectType::Table,
                    op: AlterOp::Rename {
                        to: ObjectRef::new(ObjectType::Table, None, "t2"),
                    },
                },
                RecordedKind::Rename,
            ),
            (
                StatementKind::Alter {
                    object: ObjectType::Table,
                    op: AlterOp::AddColumn {
                        column: "c".into(),
                        data_type: "int".into(),
                    },
                },
                RecordedKind::AddColumn,
            ),
            (
                StatementKind::Alter {
                    object: ObjectType::Table,
                    op: AlterOp::ModifyColumn {
                        column: "c".into(),
                        data_type: "bigint".into(),
                    },
                },
                RecordedKind::ModifyColumn,
            ),
            (
                StatementKind::Alter {
                    object: ObjectType::Table,
                    op: AlterOp::ChangeColumn { column: "c".into() },
                },
                RecordedKind::ChangeColumn,
            ),
            (
                StatementKind::Alter {
                    object: ObjectType::Table,
                    op: AlterOp::DropColumn { column: "c".into() },
                },
                RecordedKind::DropColumn,
            ),
            (
                StatementKind::Alter {
                    object: ObjectType::Table,
                    op: AlterOp::Comment,
                },
                RecordedKind::Comment,
            ),
            (
                StatementKind::Alter {
                    object: ObjectType::View,
                    op: AlterOp::Other,
                },
                RecordedKind::Other,
            ),
            (StatementKind::Truncate, RecordedKind::Truncate),
            (StatementKind::Insert, RecordedKind::Other),
        ];
        for (kind, expected) in cases {
            assert_eq!(RecordedKind::parse(&kind.label()), expected);
        }
    }

    #[test]
    fn non_ddl_statements_share_same_rank_to_preserve_file_order() {
        assert!(
            StatementKind::Drop {
                object: ObjectType::Table,
                if_exists: true,
            }
            .rank()
                < StatementKind::Create {
                    object: ObjectType::Table,
                    or_replace: false,
                    if_not_exists: false,
                }
                .rank()
        );
        assert_eq!(StatementKind::Truncate.rank(), StatementKind::Insert.rank());
        assert_eq!(StatementKind::Delete.rank(), StatementKind::Insert.rank());
    }
}
