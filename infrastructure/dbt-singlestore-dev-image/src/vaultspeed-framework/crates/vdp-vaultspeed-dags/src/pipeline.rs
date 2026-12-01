use std::sync::Arc;

use crate::{DagContext, DagDocument, DagError, DagTransformer, DagValidator};

/// Result of rendering one DAG.
#[derive(Debug)]
pub struct RenderedDag {
    pub document: DagDocument,
    /// Ids of transformers that changed the document.
    pub applied: Vec<String>,
}

/// Applies transformers in order, re-parsing after each, then validates.
#[derive(Debug, Clone)]
pub struct DagAlterationPipeline {
    transformers: Vec<Arc<dyn DagTransformer>>,
    validators: Vec<Arc<dyn DagValidator>>,
}

impl DagAlterationPipeline {
    /// Creates a pipeline that applies `transformers` in order and then checks the result with `validators`.
    pub fn new(
        transformers: Vec<Arc<dyn DagTransformer>>,
        validators: Vec<Arc<dyn DagValidator>>,
    ) -> Self {
        Self {
            transformers,
            validators,
        }
    }

    /// Applies every transformer to `original`, re-parsing after each, then runs the validators.
    ///
    /// # Errors
    ///
    /// Whatever a transformer or validator returns ([`DagError::NotApplicable`], [`DagError::UnknownSource`],
    /// [`DagError::Invalid`]); [`DagError::OverlappingEdits`] when one transformer's edits overlap; [`DagError::Unparseable`]
    /// when an intermediate result is not Python.
    pub fn render(&self, original: DagDocument, ctx: &DagContext) -> Result<RenderedDag, DagError> {
        let mut document = original;
        let mut applied = Vec::new();
        for transformer in &self.transformers {
            let edits = transformer.edits(&document, ctx)?;
            if edits.is_empty() {
                continue;
            }
            document = document.with_edits(edits, transformer.id())?;
            applied.push(transformer.id().to_owned());
        }
        for validator in &self.validators {
            validator.validate(&document)?;
        }
        Ok(RenderedDag { document, applied })
    }
}

#[cfg(test)]
mod tests {
    use vdp_vaultspeed_domain::Environment;

    use super::*;
    use crate::{
        DefaultArgsEntry, EnsureImport, LoadSuccessOutlet, MappingTaskOutlets, PyLiteral,
        SourceResolver, SyntaxValidator,
    };

    const SAMPLE_DAG: &str = r#"from airflow import DAG
from airflow.providers.singlestore.operators.singlestore import SingleStoreOperator

def helper():
    from airflow.datasets import Dataset
    return Dataset("x")

default_args = {
    "owner": "vaultspeed",
    "retries": 1,
}

with DAG("fmc_load_sap_hr", default_args=default_args) as dag:
    for map, info in mappings.items():
        task = SingleStoreOperator(
            task_id=f"run_{map}",
            sql="SELECT 1",
        )
    fmc_load_success = SingleStoreOperator(
        task_id="fmc_load_success",
        sql="SELECT 2",
    )
"#;

    #[test]
    fn renders_full_pipeline_idempotently_and_validates_syntax() {
        let pipeline = DagAlterationPipeline::new(
            vec![
                Arc::new(DefaultArgsEntry::new(
                    "pool",
                    PyLiteral::from_json(&serde_json::json!("S2_dv_pool")).unwrap(),
                )),
                // Pre-existing key with different value (`1` vs `3`) must be preserved as-is.
                Arc::new(DefaultArgsEntry::new(
                    "retries",
                    PyLiteral::from_json(&serde_json::json!(3)).unwrap(),
                )),
                Arc::new(EnsureImport::new("airflow.datasets", "Dataset", "airflow")),
                Arc::new(MappingTaskOutlets::new(vec!["hub".into(), "sat".into()])),
                Arc::new(LoadSuccessOutlet::new(SourceResolver::new([
                    "sap", "sap_hr",
                ]))),
            ],
            vec![Arc::new(SyntaxValidator)],
        );
        let ctx = DagContext {
            environment: Environment::LDV,
            dataset_env: "rel1ldv".into(),
            database: "edw_dv_rdv".into(),
            singlestore_host: "s2-rel1ldv.example.com".into(),
            singlestore_port: 3306,
        };

        let rendered = pipeline
            .render(
                DagDocument::parse("10_sap_hr_fmc.py", SAMPLE_DAG).unwrap(),
                &ctx,
            )
            .unwrap();
        let text = rendered.document.text().to_owned();

        assert!(text.contains("\"pool\": \"S2_dv_pool\""), "{text}");
        assert!(text.contains("\"retries\": 1,"), "{text}");
        assert!(
            text.contains("\nfrom airflow.datasets import Dataset\n"),
            "function-local import must not satisfy module import:\n{text}"
        );
        assert!(
            text.contains("if map.startswith((\"hub\", \"sat\")):"),
            "{text}"
        );
        assert!(text.contains("outlets=dataset_outlet"), "{text}");
        assert!(
            text.contains("outlets=Dataset(\"vdp://rel1ldv/edw_dv_rdv/sap_hr\")"),
            "longest contiguous match sap_hr must win over sap:\n{text}"
        );
        assert_eq!(
            rendered.applied,
            [
                "default-args:pool",
                "import:airflow.datasets.Dataset",
                "outlets:mapping-tasks",
                "outlets:load-success",
            ]
        );

        let second = pipeline.render(rendered.document, &ctx).unwrap();
        assert!(second.applied.is_empty(), "pipeline must be idempotent");
        assert_eq!(second.document.text(), text);
    }
}
