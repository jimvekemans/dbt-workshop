//! Generated `sources_<database>.yml` files: one source per database, named after it, tables sorted.
//!
//! The toolkit owns these files and rewrites them, but keeps what people added to tables and columns
//! (descriptions, tests, meta, config): the Python utilities dropped all of that on every rewrite.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::doc::Doc;
use crate::editor::{Columns, TableEntry};
use crate::files::SourceFiles;
use crate::{SourceTarget, SourcesError, tree};

/// The generated file of `database` in `generated_dir` (`sources_<database>.yml`).
pub fn path(generated_dir: &Path, database: &str) -> PathBuf {
    generated_dir.join(format!("sources_{database}.yml"))
}

/// Whether `file` is one of the generated files.
pub fn is_generated(generated_dir: &Path, file: &Path) -> bool {
    file.parent() == Some(generated_dir)
        && file.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            n.starts_with("sources_")
                && Path::new(n)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("yml"))
        })
}

/// Reads a generated file; `None` when it does not exist or is empty.
///
/// # Errors
///
/// [`SourcesError::Io`] when the file cannot be read; [`SourcesError::Yaml`] when it is not valid YAML the toolkit
/// supports, or not shaped like a source file (a mapping whose `sources:` is a list of mappings with a `name`, each
/// with a list of `tables:`, each a mapping with a `name` and maybe a list of `columns:`).
pub fn load(file: &Path) -> Result<Option<Doc>, SourcesError> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(SourcesError::Io {
                path: file.to_owned(),
                source,
            });
        }
    };
    let yaml_error = |detail: String| SourcesError::Yaml {
        path: file.to_owned(),
        detail,
    };
    let Some(node) = tree::parse(&text).map_err(yaml_error)? else {
        return Ok(None);
    };
    let doc = Doc::from_node(&node).map_err(yaml_error)?;
    check_shape(&doc).map_err(yaml_error)?;
    Ok(Some(doc))
}

/// `doc` as the text of `file`, read back and compared with `doc` first.
///
/// # Errors
///
/// [`SourcesError::Render`] naming `file` when the text would not read back as `doc`.
pub fn render(file: &Path, doc: &Doc) -> Result<String, SourcesError> {
    doc.emit_checked().map_err(|detail| SourcesError::Render {
        path: file.to_owned(),
        detail,
    })
}

/// Writes `doc` to `file` through `files` ([`render`], then [`SourceFiles::write`]).
///
/// # Errors
///
/// [`SourcesError::Render`] when the text would not read back as `doc` (nothing is written); [`SourcesError::Io`] when
/// the directory or the file cannot be written.
pub fn write(files: &dyn SourceFiles, file: &Path, doc: &Doc) -> Result<(), SourcesError> {
    files.write(file, &render(file, doc)?)
}

/// What the toolkit needs of a source file before it changes one: see [`load`].
fn check_shape(doc: &Doc) -> Result<(), String> {
    let Doc::Map(_) = doc else {
        return Err(
            "the file is not a mapping (a source file starts with `version: 2` and `sources:`)"
                .into(),
        );
    };
    let Some(sources) = doc.get("sources") else {
        return Ok(());
    };
    let Doc::Seq(sources) = sources else {
        return Err("`sources:` is not a list".into());
    };
    for (index, source) in sources.iter().enumerate() {
        let name = named_map(source, || format!("entry {} of `sources:`", index + 1))?;
        let Some(tables) = source.get("tables") else {
            continue;
        };
        let Doc::Seq(tables) = tables else {
            return Err(format!("`tables:` of source `{name}` is not a list"));
        };
        for (index, table) in tables.iter().enumerate() {
            let table_name = named_map(table, || {
                format!("entry {} of `tables:` of source `{name}`", index + 1)
            })?;
            if let Some(columns) = table.get("columns")
                && !matches!(columns, Doc::Seq(_))
            {
                return Err(format!(
                    "`columns:` of table `{table_name}` of source `{name}` is not a list"
                ));
            }
        }
    }
    Ok(())
}

/// The `name` of a mapping, or why `what` is not a mapping with a name.
fn named_map(doc: &Doc, what: impl Fn() -> String) -> Result<&str, String> {
    match doc {
        Doc::Map(_) => doc
            .name()
            .ok_or_else(|| format!("{} has no `name:`", what())),
        _ => Err(format!("{} is not a mapping", what())),
    }
}

fn empty(target: &SourceTarget) -> Doc {
    Doc::map(vec![
        (
            "version",
            Doc::Scalar {
                text: "2".into(),
                plain: true,
            },
        ),
        ("sources", Doc::Seq(vec![new_source(target)])),
    ])
}

fn new_source(target: &SourceTarget) -> Doc {
    Doc::map(vec![
        ("name", Doc::str(target.name.as_str())),
        ("database", Doc::str(target.database.as_str())),
        ("schema", Doc::str(target.database.as_str())),
        ("tables", Doc::Seq(Vec::new())),
    ])
}

/// The tables of the source named `target.name` (the source and its list are created when missing).
fn tables_mut<'a>(doc: &'a mut Doc, target: &SourceTarget) -> Result<&'a mut Vec<Doc>, String> {
    if doc.get("sources").is_none() {
        doc.set("sources", Doc::Seq(Vec::new()));
    }
    let sources = doc
        .get_mut("sources")
        .and_then(Doc::items_mut)
        .ok_or("`sources:` is not a list")?;
    let index = match sources
        .iter()
        .position(|s| s.name() == Some(target.name.as_str()))
    {
        Some(index) => index,
        None => {
            sources.push(new_source(target));
            sources.len() - 1
        }
    };
    let source = &mut sources[index];
    if source.get("tables").is_none() {
        source.set("tables", Doc::Seq(Vec::new()));
    }
    source
        .get_mut("tables")
        .and_then(Doc::items_mut)
        .ok_or_else(|| format!("`tables:` of source `{}` is not a list", target.name))
}

/// The new column list: existing column entries (with their metadata) for columns that still exist, plain
/// `{name}` entries for new ones, in catalog order.
fn merge_columns(existing: Option<&Doc>, columns: &[String]) -> Doc {
    let mut old: BTreeMap<String, Doc> = BTreeMap::new();
    if let Some(Doc::Seq(items)) = existing {
        for item in items {
            if let Some(name) = item.name() {
                old.insert(name.to_owned(), item.clone());
            }
        }
    }
    Doc::Seq(
        columns
            .iter()
            .map(|c| {
                old.remove(c)
                    .unwrap_or_else(|| Doc::map(vec![("name", Doc::str(c.clone()))]))
            })
            .collect(),
    )
}

fn same(database: &str) -> SourceTarget {
    SourceTarget {
        name: database.to_owned(),
        database: database.to_owned(),
    }
}

/// Table entries and whether to write their columns, for [`upsert`], [`upsert_target`], [`replace_all`], and
/// [`replace_all_target`].
#[derive(Debug, Clone, Copy)]
pub struct TablesUpdate<'a> {
    pub tables: &'a [TableEntry],
    pub columns: Columns,
}

/// Adds or refreshes tables in the source of `database` (named after it); returns which tables were new.
///
/// # Errors
///
/// A message saying what is wrong when `doc` is not shaped like a source file (see [`load`]).
pub fn upsert(
    doc: Option<Doc>,
    database: &str,
    update: TablesUpdate<'_>,
) -> Result<(Doc, Vec<String>), String> {
    upsert_target(doc, &same(database), update)
}

/// [`upsert`] for a source whose name and database differ (`[sources.database_prefix]`).
///
/// # Errors
///
/// As [`upsert`].
pub fn upsert_target(
    doc: Option<Doc>,
    target: &SourceTarget,
    update: TablesUpdate<'_>,
) -> Result<(Doc, Vec<String>), String> {
    let mut doc = doc.unwrap_or_else(|| empty(target));
    check_shape(&doc)?;
    let list = tables_mut(&mut doc, target)?;
    let mut added = Vec::new();
    for table in update.tables {
        match list
            .iter_mut()
            .find(|t| t.name() == Some(table.name.as_str()))
        {
            Some(existing) => {
                if update.columns == Columns::Include {
                    let merged = merge_columns(existing.get("columns"), &table.columns);
                    existing.set("columns", merged);
                }
            }
            None => {
                list.push(table.to_doc(update.columns));
                added.push(table.name.clone());
            }
        }
    }
    list.sort_by(|a, b| a.name().cmp(&b.name()));
    Ok((doc, added))
}

/// Replaces the tables of the source of `database` with exactly `update.tables` (keeping metadata of survivors).
///
/// # Errors
///
/// As [`upsert`].
pub fn replace_all(
    doc: Option<Doc>,
    database: &str,
    update: TablesUpdate<'_>,
) -> Result<Doc, String> {
    replace_all_target(doc, &same(database), update)
}

/// [`replace_all`] for a source whose name and database differ (`[sources.database_prefix]`).
///
/// # Errors
///
/// As [`upsert`].
pub fn replace_all_target(
    doc: Option<Doc>,
    target: &SourceTarget,
    update: TablesUpdate<'_>,
) -> Result<Doc, String> {
    let keep: BTreeSet<&str> = update.tables.iter().map(|t| t.name.as_str()).collect();
    let mut doc = doc.unwrap_or_else(|| empty(target));
    check_shape(&doc)?;
    tables_mut(&mut doc, target)?.retain(|t| t.name().is_some_and(|n| keep.contains(n)));
    Ok(upsert_target(Some(doc), target, update)?.0)
}

/// Keeps only the referenced tables of each source; returns `None` when nothing is left.
///
/// # Errors
///
/// As [`upsert`] (a malformed file is never "nothing left").
pub fn trim(mut doc: Doc, referenced: &BTreeSet<(String, String)>) -> Result<Option<Doc>, String> {
    check_shape(&doc)?;
    let Some(sources) = doc.get_mut("sources").and_then(Doc::items_mut) else {
        return Ok(None);
    };
    for source in sources.iter_mut() {
        let name = source.name().unwrap_or_default().to_owned();
        if let Some(list) = source.get_mut("tables").and_then(Doc::items_mut) {
            list.retain(|t| {
                t.name()
                    .is_some_and(|table| referenced.contains(&(name.clone(), table.to_owned())))
            });
        }
    }
    sources.retain(|s| matches!(s.get("tables"), Some(Doc::Seq(items)) if !items.is_empty()));
    Ok((!sources.is_empty()).then_some(doc))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(name: &str, columns: &[&str]) -> TableEntry {
        TableEntry {
            name: name.into(),
            columns: columns.iter().map(|c| (*c).to_owned()).collect(),
        }
    }

    #[test]
    fn upsert_keeps_metadata_and_sorts() {
        let text = "version: 2\nsources:\n  - name: db\n    database: db\n    schema: db\n    tables:\n      - name: b\n        description: keep me\n        columns:\n          - name: id\n            tests: [not_null]\n          - name: gone\n";
        let doc = Doc::from_node(&tree::parse(text).unwrap().unwrap()).unwrap();
        let (doc, added) = upsert(
            Some(doc),
            "db",
            TablesUpdate {
                tables: &[table("b", &["id", "new"]), table("a", &["x"])],
                columns: Columns::Include,
            },
        )
        .unwrap();
        assert_eq!(added, ["a"]);
        assert_eq!(
            doc.emit(),
            "version: 2\nsources:\n  - name: db\n    database: db\n    schema: db\n    tables:\n      - name: a\n        columns:\n          - name: x\n      - name: b\n        description: keep me\n        columns:\n          - name: id\n            tests: [not_null]\n          - name: new\n"
                .replace("tests: [not_null]", "tests:\n              - not_null")
        );
    }

    #[test]
    fn trim_drops_unreferenced_tables_and_empty_files() {
        let (doc, _) = upsert(
            None,
            "db",
            TablesUpdate {
                tables: &[table("a", &[]), table("b", &[])],
                columns: Columns::Omit,
            },
        )
        .unwrap();
        let keep: BTreeSet<(String, String)> = [("db".to_owned(), "b".to_owned())].into();
        let trimmed = trim(doc.clone(), &keep).unwrap().unwrap();
        assert!(trimmed.emit().contains("- name: b") && !trimmed.emit().contains("- name: a"));
        assert!(trim(doc, &BTreeSet::new()).unwrap().is_none());
    }

    /// Hand-edited generated files that are YAML but not shaped like a source file: an error naming the file and what
    /// is wrong, never a panic (and never "nothing left", which would delete the file).
    #[test]
    fn malformed_generated_files_are_errors_that_say_what_is_wrong() {
        let cases = [
            (
                "sources:\n  - name: db\n    tables:\n",
                "`tables:` of source `db` is not a list",
            ),
            (
                "sources:\n  - name: db\n    tables: {a: 1}\n",
                "`tables:` of source `db` is not a list",
            ),
            ("version: 2\nsources:\n", "`sources:` is not a list"),
            ("sources: db\n", "`sources:` is not a list"),
            ("- a\n- b\n", "the file is not a mapping"),
            ("just text\n", "the file is not a mapping"),
            (
                "sources:\n  - db\n",
                "entry 1 of `sources:` is not a mapping",
            ),
            (
                "sources:\n  - database: db\n",
                "entry 1 of `sources:` has no `name:`",
            ),
            (
                "sources:\n  - name: db\n    tables:\n      - name: a\n      - t\n",
                "entry 2 of `tables:` of source `db` is not a mapping",
            ),
            (
                "sources:\n  - name: db\n    tables:\n      - name: a\n        columns: id\n",
                "`columns:` of table `a` of source `db` is not a list",
            ),
        ];
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sources_db.yml");
        let update = TablesUpdate {
            tables: &[table("t", &["id"])],
            columns: Columns::Include,
        };
        for (text, expected) in cases {
            std::fs::write(&file, text).unwrap();
            let error = load(&file).unwrap_err();
            assert!(
                matches!(&error, SourcesError::Yaml { path, detail } if *path == file && detail.contains(expected)),
                "{text:?}: {error}"
            );
            // The pure functions refuse the same shapes on their own.
            let doc = Doc::from_node(&tree::parse(text).unwrap().unwrap()).unwrap();
            for result in [
                upsert(Some(doc.clone()), "db", update).map(|_| ()),
                replace_all(Some(doc.clone()), "db", update).map(|_| ()),
                trim(doc.clone(), &BTreeSet::new()).map(|_| ()),
            ] {
                assert!(result.unwrap_err().contains(expected), "{text:?}");
            }
        }
    }

    #[test]
    fn render_refuses_a_document_that_would_not_read_back() {
        let file = Path::new("models/sources/sources_db.yml");
        // A scalar marked plain that YAML reads back as `a` and a comment.
        let doc = Doc::Map(vec![(
            "sources".into(),
            Doc::Scalar {
                text: "a #b".into(),
                plain: true,
            },
        )]);
        let error = render(file, &doc).unwrap_err();
        assert!(
            matches!(&error, SourcesError::Render { path, .. } if path == file),
            "{error:?}"
        );
        assert!(error.to_string().contains("sources_db.yml"), "{error}");
        assert!(error.to_string().contains(".sources"), "{error}");
        let preview = crate::PreviewFiles::new();
        assert!(write(&preview, file, &doc).is_err());
        assert!(preview.changes().is_empty());
    }
}
