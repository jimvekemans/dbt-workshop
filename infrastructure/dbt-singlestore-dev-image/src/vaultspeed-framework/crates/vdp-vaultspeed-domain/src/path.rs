use std::fmt;

use serde::{Deserialize, Serialize};

use crate::DomainError;

/// A `/`-separated path relative to the root of an artifact (zip or directory).
///
/// Using one canonical separator keeps job identities stable between Windows
/// developer machines, Linux CI runners and zip archives.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RelPath(String);

impl RelPath {
    /// Normalises `path`: both `\` and `/` separate, empty parts and `.` are dropped.
    pub fn new(path: impl AsRef<str>) -> Self {
        let normalised = path
            .as_ref()
            .split(['/', '\\'])
            .filter(|part| !part.is_empty() && *part != ".")
            .collect::<Vec<_>>()
            .join("/");
        Self(normalised)
    }

    /// Normalises `path` like [`RelPath::new`], rejecting any `..` component.
    ///
    /// # Errors
    ///
    /// [`DomainError::UnsafePath`] when any path component is `..`.
    pub fn try_new(path: impl AsRef<str>) -> Result<Self, DomainError> {
        let raw = path.as_ref();
        let parts: Vec<&str> = raw
            .split(['/', '\\'])
            .filter(|part| !part.is_empty() && *part != ".")
            .collect();
        if parts.contains(&"..") {
            return Err(DomainError::UnsafePath(raw.to_owned()));
        }
        Ok(Self(parts.join("/")))
    }

    /// The normalised path.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The non-empty parts of the path.
    pub fn components(&self) -> impl Iterator<Item = &str> {
        self.0.split('/').filter(|c| !c.is_empty())
    }

    /// The last part.
    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or_default()
    }

    /// File name without its last extension.
    pub fn file_stem(&self) -> &str {
        let name = self.file_name();
        name.rsplit_once('.').map_or(name, |(stem, _)| stem)
    }

    /// The text after the last `.` of the file name, if any.
    pub fn extension(&self) -> Option<&str> {
        self.file_name().rsplit_once('.').map(|(_, ext)| ext)
    }

    /// Whether the extension equals `ext`, ignoring ASCII case.
    pub fn has_extension(&self, ext: &str) -> bool {
        self.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    }

    /// The directory part, empty for top-level files.
    #[must_use]
    pub fn parent(&self) -> Self {
        Self(
            self.0
                .rsplit_once('/')
                .map(|(dir, _)| dir.to_owned())
                .unwrap_or_default(),
        )
    }

    /// Strips a leading directory, returning `None` when the path is not below it.
    pub fn strip_prefix(&self, dir: &str) -> Option<Self> {
        let dir = Self::new(dir);
        if dir.0.is_empty() {
            return Some(self.clone());
        }
        self.0
            .strip_prefix(&dir.0)
            .and_then(|rest| rest.strip_prefix('/'))
            .map(Self::new)
    }

    /// The path with `child` appended.
    #[must_use]
    pub fn join(&self, child: &str) -> Self {
        Self::new(format!("{}/{child}", self.0))
    }
}

impl fmt::Display for RelPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_separators() {
        let path = RelPath::new("\\ETL\\INCR//FOUNDATION_LAYER/x.sql");
        assert_eq!(path.as_str(), "ETL/INCR/FOUNDATION_LAYER/x.sql");
        assert_eq!(path.file_stem(), "x");
        assert_eq!(path.parent().as_str(), "ETL/INCR/FOUNDATION_LAYER");
    }

    #[test]
    fn strips_prefixes_on_component_boundaries() {
        let path = RelPath::new("ETL/INCR/a.sql");
        assert_eq!(path.strip_prefix("ETL").unwrap().as_str(), "INCR/a.sql");
        assert!(path.strip_prefix("ET").is_none());
        assert!(path.strip_prefix("DDL").is_none());
    }

    #[test]
    fn try_new_rejects_parent_traversal() {
        assert_eq!(
            RelPath::try_new("./ETL\\INCR/a.sql").unwrap().as_str(),
            "ETL/INCR/a.sql"
        );
        assert!(matches!(
            RelPath::try_new("../secret.sql"),
            Err(DomainError::UnsafePath(_))
        ));
        assert!(matches!(
            RelPath::try_new("DDL\\..\\secret.sql"),
            Err(DomainError::UnsafePath(_))
        ));
    }
}
