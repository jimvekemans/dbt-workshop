//! A preview is the same run with another adapter: it leaves the project byte for byte as it was, and records exactly
//! what the disk adapter then writes and removes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use vdp_db::DbError;
use vdp_dbt::artifacts::Manifest;
use vdp_sources::rewrite::{RefreshOptions, TrimOptions};
use vdp_sources::{
    AddOptions, AddRequest, Catalog, CatalogColumn, DiskFiles, PlannedChange, PreviewFiles,
    SourceFiles, SourcesSettings, add, rewrite,
};

/// `gen`: `t1`, `t2`; `hand_db`: `existing`, `fresh`; `newdb`: `n1`.
#[derive(Debug)]
struct FakeCatalog;

impl Catalog for FakeCatalog {
    fn tables(&self, database: &str) -> Result<Vec<String>, DbError> {
        let tables: &[&str] = match database {
            "gen" => &["t1", "t2"],
            "hand_db" => &["existing", "fresh"],
            "newdb" => &["n1"],
            _ => &[],
        };
        Ok(tables.iter().map(|t| (*t).to_owned()).collect())
    }

    fn columns(
        &self,
        database: &str,
        tables: Option<&[String]>,
    ) -> Result<Vec<CatalogColumn>, DbError> {
        Ok(self
            .tables(database)?
            .into_iter()
            .filter(|t| tables.is_none_or(|wanted| wanted.contains(t)))
            .flat_map(|table| {
                ["id", "name"].map(|column| CatalogColumn {
                    table: table.clone(),
                    column: column.into(),
                })
            })
            .collect())
    }
}

/// Every file below `root` with its bytes.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.insert(path.clone(), std::fs::read(&path).unwrap());
            }
        }
    }
    files
}

/// Runs `operation` with a preview, then on disk; returns the recorded changes after checking them against the disk.
fn preview_then_apply<T: PartialEq + std::fmt::Debug>(
    root: &Path,
    operation: impl Fn(&dyn SourceFiles) -> T,
) -> Vec<PlannedChange> {
    let before = snapshot(root);
    let preview = PreviewFiles::new();
    let previewed = operation(&preview);
    assert_eq!(snapshot(root), before, "the preview changed the project");

    let applied = operation(&DiskFiles);
    assert_eq!(
        previewed, applied,
        "the preview reported something else than the run"
    );
    let after = snapshot(root);
    let changes = preview.changes();
    let mut expected = before;
    for change in &changes {
        match change {
            PlannedChange::Write { path, content } => {
                expected.insert(path.clone(), content.clone().into_bytes());
            }
            PlannedChange::Remove { path } => {
                expected.remove(path);
            }
        }
    }
    assert_eq!(
        after, expected,
        "the disk run did something else than the preview recorded"
    );
    changes
}

fn written(changes: &[PlannedChange]) -> Vec<String> {
    changes
        .iter()
        .map(|c| {
            let kind = match c {
                PlannedChange::Write { .. } => "write",
                PlannedChange::Remove { .. } => "remove",
            };
            format!("{kind} {}", c.path().file_name().unwrap().to_string_lossy())
        })
        .collect()
}

#[test]
fn add_rewrite_and_trim_preview_exactly_what_they_then_do() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let models = root.join("models");
    std::fs::create_dir_all(models.join("sources")).unwrap();
    std::fs::write(
        models.join("hand.yml"),
        "version: 2\nsources:\n  - name: hand\n    database: hand_db\n    tables:\n      - name: existing # keep me\n",
    )
    .unwrap();
    std::fs::write(
        models.join("sources/sources_gen.yml"),
        "version: 2\nsources:\n  - name: gen\n    database: gen\n    schema: gen\n    tables:\n      - name: t1\n        description: |2-\n            indented first line\n          rest\n        columns:\n          - name: id\n",
    )
    .unwrap();
    std::fs::write(
        models.join("sources/sources_old.yml"),
        "version: 2\nsources:\n  - name: old\n    tables:\n      - name: unused\n",
    )
    .unwrap();
    let settings = SourcesSettings::default();
    let model_paths = [models.clone()];

    let requests =
        ["hand.fresh", "gen.t1", "gen.t2", "newdb.n1"].map(|r| AddRequest::parse(r).unwrap());
    let changes = preview_then_apply(root, |files| {
        add(AddOptions {
            project_root: root,
            model_paths: &model_paths,
            settings: &settings,
            catalog: &FakeCatalog,
            requests: &requests,
            files,
        })
        .unwrap()
        .records()
        .iter()
        .map(|r| format!("{} {:?}", r.key, r.outcome))
        .collect::<Vec<_>>()
    });
    assert_eq!(
        written(&changes),
        [
            "write sources_gen.yml",
            "write hand.yml",
            "write sources_newdb.yml"
        ]
    );

    let databases = ["gen".to_owned(), "newdb".to_owned()];
    let changes = preview_then_apply(root, |files| {
        rewrite::refresh(RefreshOptions {
            project_root: root,
            model_paths: &model_paths,
            settings: &settings,
            catalog: &FakeCatalog,
            databases: &databases,
            files,
        })
        .unwrap()
    });
    assert_eq!(
        written(&changes),
        ["write sources_gen.yml", "write sources_newdb.yml"]
    );

    let manifest: Manifest = serde_json::from_str(
        r#"{"nodes": {"model.p.m": {"unique_id": "model.p.m", "resource_type": "model", "name": "m",
              "depends_on": {"nodes": ["source.p.gen.t1"]}}},
            "sources": {"source.p.gen.t1": {"unique_id": "source.p.gen.t1", "source_name": "gen", "name": "t1"}}}"#,
    )
    .unwrap();
    let trimmed = ["gen".to_owned(), "old".to_owned()];
    let changes = preview_then_apply(root, |files| {
        rewrite::trim(TrimOptions {
            project_root: root,
            settings: &settings,
            manifest: &manifest,
            databases: &trimmed,
            files,
        })
        .unwrap()
    });
    assert_eq!(
        written(&changes),
        ["write sources_gen.yml", "remove sources_old.yml"]
    );
    let gen_file = std::fs::read_to_string(models.join("sources/sources_gen.yml")).unwrap();
    assert!(
        gen_file.contains("description: |2-\n            indented first line\n          rest\n"),
        "{gen_file}"
    );
    assert!(!gen_file.contains("t2"), "{gen_file}");
}
