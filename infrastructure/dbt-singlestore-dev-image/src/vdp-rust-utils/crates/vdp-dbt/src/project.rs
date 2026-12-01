//! `dbt_project.yml`, as far as the toolkit needs it.

use std::path::{Path, PathBuf};

use dbt_yaml::Value;

use crate::DbtError;

/// The parts of `dbt_project.yml` the modules use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbtProject {
    pub root: PathBuf,
    pub name: String,
    /// The `profile:` key (the Python utilities wrongly used `name`).
    pub profile: String,
    pub model_paths: Vec<PathBuf>,
    pub seed_paths: Vec<PathBuf>,
    pub macro_paths: Vec<PathBuf>,
    /// Where dbt writes its artifacts: `$DBT_TARGET_PATH` (relative to the project), else `target-path` of
    /// `dbt_project.yml` (dbt v2 accepts only `target` there), else `target`.
    pub target_path: PathBuf,
}

impl DbtProject {
    /// Reads the `dbt_project.yml` of the project at `root`; `$DBT_TARGET_PATH` moves the target path, as in dbt.
    ///
    /// # Errors
    ///
    /// [`DbtError::Project`] when the file cannot be read, is not valid YAML or has no `name`.
    pub fn load(root: &Path) -> Result<Self, DbtError> {
        let path = root.join("dbt_project.yml");
        let text = std::fs::read_to_string(&path).map_err(|e| DbtError::Project {
            path: path.clone(),
            detail: e.to_string(),
        })?;
        let target_path_variable = std::env::var_os("DBT_TARGET_PATH")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Self::parse_with(root, &text, target_path_variable.as_deref())
            .map_err(|detail| DbtError::Project { path, detail })
    }

    #[cfg(test)]
    fn parse(root: &Path, text: &str) -> Result<Self, String> {
        Self::parse_with(root, text, None)
    }

    /// `target_path_variable` is `$DBT_TARGET_PATH`; dbt's `--target-path` flag is not known here.
    fn parse_with(
        root: &Path,
        text: &str,
        target_path_variable: Option<&Path>,
    ) -> Result<Self, String> {
        let doc: Value = dbt_yaml::from_str(text).map_err(|e| e.to_string())?;
        let string = |key: &str| doc.get(key).and_then(Value::as_str).map(str::to_owned);
        let name = string("name").ok_or("no `name`")?;
        let profile = string("profile").unwrap_or_else(|| name.clone());
        // All `*-paths`, not just the last one (the Python utilities popped the last entry).
        let paths = |key: &str, default: &str| -> Vec<PathBuf> {
            match doc.get(key).and_then(Value::as_sequence) {
                Some(items) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|p| root.join(p))
                    .collect(),
                None => vec![root.join(default)],
            }
        };
        Ok(Self {
            root: root.to_owned(),
            model_paths: paths("model-paths", "models"),
            seed_paths: paths("seed-paths", "seeds"),
            macro_paths: paths("macro-paths", "macros"),
            target_path: match target_path_variable {
                Some(variable) => root.join(variable),
                None => root.join(string("target-path").unwrap_or_else(|| "target".into())),
            },
            name,
            profile,
        })
    }

    /// The `manifest.json` in the project's target path.
    pub fn manifest_path(&self) -> PathBuf {
        self.target_path.join("manifest.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_profile_and_all_paths() {
        let project = DbtProject::parse(
            Path::new("/p"),
            "name: x\nprofile: y\nmodel-paths: [models, extra]\n",
        )
        .unwrap();
        assert_eq!(project.profile, "y");
        assert_eq!(
            project.model_paths,
            [PathBuf::from("/p/models"), PathBuf::from("/p/extra")]
        );
        assert_eq!(project.seed_paths, [PathBuf::from("/p/seeds")]);
        assert_eq!(
            project.manifest_path(),
            PathBuf::from("/p/target/manifest.json")
        );
    }

    /// dbt writes its artifacts under `$DBT_TARGET_PATH` (relative to the project) when it is set.
    #[test]
    fn dbt_target_path_moves_the_manifest() {
        let text = "name: x\n";
        let project =
            DbtProject::parse_with(Path::new("/p"), text, Some(Path::new("out"))).unwrap();
        assert_eq!(
            project.manifest_path(),
            PathBuf::from("/p/out/manifest.json")
        );
        let project =
            DbtProject::parse_with(Path::new("/p"), text, Some(Path::new("/abs"))).unwrap();
        assert_eq!(project.manifest_path(), PathBuf::from("/abs/manifest.json"));
        let project = DbtProject::parse_with(Path::new("/p"), text, None).unwrap();
        assert_eq!(
            project.manifest_path(),
            PathBuf::from("/p/target/manifest.json")
        );
    }
}
