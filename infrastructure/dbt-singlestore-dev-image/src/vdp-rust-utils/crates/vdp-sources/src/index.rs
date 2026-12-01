//! Which YAML file declares which source.

use std::path::{Path, PathBuf};

use crate::tree::{self, YNode};
use crate::{SourcesError, SourcesSettings};

/// A `sources:` entry in some file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceDecl {
    pub file: PathBuf,
    pub name: String,
    pub database: Option<String>,
    pub schema: Option<String>,
    pub tables: Vec<String>,
}

impl SourceDecl {
    /// The SingleStore database holding the tables: `database`, else `schema`, else the source name. `None` when
    /// it is computed by Jinja and only dbt can tell.
    pub fn physical_database(&self) -> Option<String> {
        self.physical_database_with(&SourcesSettings::default())
    }

    /// Same, reading Jinja through `[sources.database_prefix]` ([`SourcesSettings::physical_of`]).
    pub fn physical_database_with(&self, settings: &SourcesSettings) -> Option<String> {
        let value = self
            .database
            .clone()
            .or_else(|| self.schema.clone())
            .unwrap_or_else(|| self.name.clone());
        settings.physical_of(&value)
    }

    /// Whether the source declares a table called `table`.
    pub fn declares(&self, table: &str) -> bool {
        self.tables.iter().any(|t| t == table)
    }
}

/// Every source declared under the model paths.
#[derive(Debug, Clone, Default)]
pub struct SourceIndex {
    pub sources: Vec<SourceDecl>,
}

impl SourceIndex {
    /// Reads every source declared in the YAML files under `model_paths`.
    ///
    /// # Errors
    ///
    /// [`SourcesError::Io`] when a YAML file cannot be read; [`SourcesError::Yaml`] when one cannot be parsed.
    pub fn scan(model_paths: &[PathBuf]) -> Result<Self, SourcesError> {
        let mut files = Vec::new();
        for dir in model_paths {
            collect_yaml(dir, &mut files);
        }
        files.sort();
        let mut sources = Vec::new();
        for file in files {
            let text = std::fs::read_to_string(&file).map_err(|source| SourcesError::Io {
                path: file.clone(),
                source,
            })?;
            if !text.contains("sources") {
                continue;
            }
            let root = tree::parse(&text).map_err(|detail| SourcesError::Yaml {
                path: file.clone(),
                detail,
            })?;
            if let Some(root) = root {
                sources.extend(declarations(&file, &root));
            }
        }
        Ok(Self { sources })
    }

    /// The source called `name`, if declared.
    pub fn find(&self, name: &str) -> Option<&SourceDecl> {
        self.sources.iter().find(|s| s.name == name)
    }
}

pub(crate) fn declarations(file: &Path, root: &YNode) -> Vec<SourceDecl> {
    let Some(list) = root.get("sources") else {
        return Vec::new();
    };
    list.items()
        .iter()
        .filter_map(|source| {
            let text = |key: &str| source.get(key).and_then(YNode::as_str).map(str::to_owned);
            Some(SourceDecl {
                file: file.to_owned(),
                name: text("name")?,
                database: text("database"),
                schema: text("schema"),
                tables: source
                    .get("tables")
                    .map(|t| {
                        t.items()
                            .iter()
                            .filter_map(|table| {
                                table.get("name").and_then(YNode::as_str).map(str::to_owned)
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// The YAML files below `dir`. A directory that cannot be read is skipped with a warning: a source declared there is
/// then unknown, and `add` could write a duplicate of it into a generated file. A missing directory is not worth one
/// (dbt's default model paths need not exist).
fn collect_yaml(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            tracing::warn!(
                directory = %dir.display(),
                %error,
                "cannot read a model directory; sources declared in it are not seen"
            );
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                tracing::warn!(
                    directory = %dir.display(),
                    %error,
                    "cannot read an entry of a model directory; sources declared in it are not seen"
                );
                continue;
            }
        };
        let path = entry.path();
        if path.is_dir() {
            collect_yaml(&path, out);
        } else if path.extension().is_some_and(|e| e == "yml" || e == "yaml") {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_sources_across_files() {
        let dir = tempfile::tempdir().unwrap();
        let models = dir.path().join("models");
        std::fs::create_dir_all(models.join("staging")).unwrap();
        std::fs::write(
            models.join("staging/sources.yml"),
            "sources:\n  - name: raw\n    schema: raw_db\n    tables:\n      - name: a\n      - name: b\n",
        )
        .unwrap();
        std::fs::write(models.join("x.yml"), "models:\n  - name: m\n").unwrap();
        let index = SourceIndex::scan(&[models]).unwrap();
        let raw = index.find("raw").unwrap();
        assert_eq!(raw.tables, ["a", "b"]);
        assert_eq!(raw.physical_database().as_deref(), Some("raw_db"));
        assert!(index.find("other").is_none());
    }

    /// Collects the `directory` field of every warning.
    #[derive(Clone, Default)]
    struct Warnings(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

    struct DirectoryField<'a>(&'a mut Option<String>);

    impl tracing::field::Visit for DirectoryField<'_> {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "directory" {
                *self.0 = Some(format!("{value:?}"));
            }
        }
    }

    impl tracing::Subscriber for Warnings {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() == tracing::Level::WARN
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut directory = None;
            event.record(&mut DirectoryField(&mut directory));
            self.0.lock().unwrap().push(directory.unwrap_or_default());
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    #[test]
    fn an_unreadable_model_directory_is_a_warning_and_a_missing_one_is_silent() {
        let dir = tempfile::tempdir().unwrap();
        // A model path that is a file cannot be listed, on every platform and also as root.
        let not_a_directory = dir.path().join("models");
        std::fs::write(&not_a_directory, "").unwrap();
        let missing = dir.path().join("absent");
        let warnings = Warnings::default();
        let index = tracing::subscriber::with_default(warnings.clone(), || {
            SourceIndex::scan(&[not_a_directory.clone(), missing]).unwrap()
        });
        assert!(index.sources.is_empty());
        let seen = warnings.0.lock().unwrap().clone();
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(
            seen[0].contains(&not_a_directory.display().to_string()),
            "{seen:?}"
        );
    }
}
