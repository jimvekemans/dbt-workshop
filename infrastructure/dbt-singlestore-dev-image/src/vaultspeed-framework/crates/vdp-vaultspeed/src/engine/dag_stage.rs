use std::collections::HashMap;
use std::sync::Arc;

use crate::sources::DagFiles;
use similar::TextDiff;
use vdp_vaultspeed_dags::{
    DagAlterationPipeline, DagContext, DagDocument, DagNamer, DagPublisher, PublishBundle,
    PublishedFile,
};
use vdp_vaultspeed_domain::{DagReport, GenerationKind, SourceKind};

/// Inputs for constructing a [`DagStage`].
#[derive(Debug, Clone)]
pub struct DagStageParts {
    pub pipeline: DagAlterationPipeline,
    pub namer: Arc<dyn DagNamer>,
    /// Destination for rendered DAGs; `None` in preview runs so DAGs are rendered and diffed
    /// without publishing.
    pub publisher: Option<Arc<dyn DagPublisher>>,
    pub context: DagContext,
    pub publish_kinds: Vec<GenerationKind>,
}

/// Renders a source's DAGs in memory and publishes them with their metadata.
#[derive(Debug, Clone)]
pub struct DagStage {
    pipeline: DagAlterationPipeline,
    namer: Arc<dyn DagNamer>,
    publisher: Option<Arc<dyn DagPublisher>>,
    context: DagContext,
    publish_kinds: Vec<GenerationKind>,
}

impl DagStage {
    /// Creates the stage from its parts.
    pub fn new(parts: DagStageParts) -> Self {
        Self {
            pipeline: parts.pipeline,
            namer: parts.namer,
            publisher: parts.publisher,
            context: parts.context,
            publish_kinds: parts.publish_kinds,
        }
    }

    /// Whether `source` is a generation of a kind whose DAGs are published.
    pub fn handles(&self, source: &SourceKind) -> bool {
        matches!(source, SourceKind::Generation(name) if self.publish_kinds.contains(&name.kind()))
    }

    /// Renders every DAG; publishes the bundle only when all of them rendered without target-name
    /// collisions and a publisher is configured, so Airflow never receives half a release.
    pub fn process(&self, files: &DagFiles) -> (Vec<DagReport>, Option<String>) {
        let mut reports = Vec::with_capacity(files.dags.len());
        let mut seen_targets: HashMap<String, String> = HashMap::new();
        let mut bundle = PublishBundle {
            metadata: files
                .metadata
                .iter()
                .map(|f| PublishedFile {
                    name: f.path.file_name().to_owned(),
                    content: f.content.clone(),
                })
                .collect(),
            dags: Vec::new(),
        };
        for dag in &files.dags {
            let source_file = dag.path.file_name().to_owned();
            let target_file = self.namer.target_name(&source_file);
            if let Some(previous) = seen_targets.get(&target_file) {
                reports.push(DagReport {
                    source_file,
                    target_file: target_file.clone(),
                    transformations: Vec::new(),
                    published: false,
                    diff: None,
                    error: Some(format!(
                        "target file `{target_file}` collides with `{previous}`"
                    )),
                });
                continue;
            }
            seen_targets.insert(target_file.clone(), source_file.clone());
            let rendered = DagDocument::parse(&source_file, &dag.content)
                .and_then(|doc| self.pipeline.render(doc, &self.context));
            match rendered {
                Ok(rendered) => {
                    let text = rendered.document.text().to_owned();
                    let diff = TextDiff::from_lines(dag.content.as_str(), text.as_str())
                        .unified_diff()
                        .header(&source_file, &target_file)
                        .to_string();
                    reports.push(DagReport {
                        source_file,
                        target_file: target_file.clone(),
                        transformations: rendered.applied,
                        published: false,
                        diff: Some(diff),
                        error: None,
                    });
                    bundle.dags.push(PublishedFile {
                        name: target_file,
                        content: text,
                    });
                }
                Err(error) => reports.push(DagReport {
                    source_file,
                    target_file,
                    transformations: Vec::new(),
                    published: false,
                    diff: None,
                    error: Some(vdp_core::display_chain(&error)),
                }),
            }
        }

        if reports.iter().any(|r| r.error.is_some()) {
            return (
                reports,
                Some("not publishing: at least one DAG failed to render or collided".into()),
            );
        }
        let Some(publisher) = &self.publisher else {
            return (reports, None);
        };
        if bundle.dags.is_empty() && bundle.metadata.is_empty() {
            return (reports, None);
        }
        match publisher.publish(&bundle) {
            Ok(()) => {
                for report in &mut reports {
                    report.published = true;
                }
                tracing::info!(dags = bundle.dags.len(), target = %publisher.describe(), "published DAGs");
                (reports, None)
            }
            Err(error) => (
                reports,
                Some(format!(
                    "publishing to {} failed: {}",
                    publisher.describe(),
                    vdp_core::display_chain(&error)
                )),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use vdp_vaultspeed_dags::{DagError, VaultSpeedDagNamer};
    use vdp_vaultspeed_domain::{Environment, RelPath};

    use super::*;
    use crate::sources::SourceFile;

    #[derive(Debug, Default)]
    struct DummyPublisher(Mutex<Vec<PublishBundle>>);
    impl DagPublisher for DummyPublisher {
        fn describe(&self) -> String {
            "dummy".into()
        }
        fn publish(&self, bundle: &PublishBundle) -> Result<(), DagError> {
            self.0.lock().unwrap().push(bundle.clone());
            Ok(())
        }
    }

    #[test]
    fn rejects_colliding_target_names_without_publishing() {
        let publisher = Arc::new(DummyPublisher::default());
        let stage = DagStage::new(DagStageParts {
            pipeline: DagAlterationPipeline::new(vec![], vec![]),
            namer: Arc::new(VaultSpeedDagNamer),
            publisher: Some(publisher.clone()),
            context: DagContext {
                environment: Environment::LDV,
                dataset_env: "rel1ldv".into(),
                database: "edw".into(),
                singlestore_host: "localhost".into(),
                singlestore_port: 3306,
            },
            publish_kinds: vec![GenerationKind::Fmc],
        });
        let files = DagFiles {
            dags: vec![
                SourceFile::new(RelPath::new("10_dag_a_20260101_000000.py"), "x = 1\n"),
                SourceFile::new(RelPath::new("11_dag_a_20260102_000000.py"), "x = 2\n"),
            ],
            metadata: vec![],
        };
        let (reports, error) = stage.process(&files);
        assert_eq!(reports.len(), 2);
        assert!(reports[1].error.as_deref().unwrap().contains("collides"));
        assert!(error.is_some());
        assert!(publisher.0.lock().unwrap().is_empty());
    }
}
