use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::DbtError;

/// The dbt engine: `explicit` (config), else `$VDP_DBT_BIN`, else the first `dbt` on `PATH` that is not the
/// running wrapper (so `/usr/local/bin/dbt -> vdp` never calls itself).
///
/// # Errors
///
/// [`DbtError::NotFound`] when no engine is configured, `$VDP_DBT_BIN` is unset or empty and `PATH` holds no `dbt`
/// other than the running wrapper. [`DbtError::EngineIsWrapper`] when `[dbt].binary` or `$VDP_DBT_BIN` resolves (a
/// bare name through `PATH`) to the running wrapper. A configured path is otherwise returned as given, without
/// checking that it exists.
pub fn locate_engine(explicit: Option<&Path>) -> Result<PathBuf, DbtError> {
    let env = std::env::var_os("VDP_DBT_BIN").filter(|v| !v.is_empty());
    let path = std::env::var_os("PATH").unwrap_or_default();
    let me = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok());
    locate_in(explicit, env, &path, me.as_deref())
}

fn locate_in(
    explicit: Option<&Path>,
    env: Option<OsString>,
    path: &OsStr,
    me: Option<&Path>,
) -> Result<PathBuf, DbtError> {
    let configured = explicit
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| ("[dbt].binary", p.to_owned()))
        .or_else(|| env.map(|v| ("VDP_DBT_BIN", PathBuf::from(v))));
    if let Some((setting, binary)) = configured {
        if let Some(resolved) = resolve(&binary, path).filter(|r| is_me(r, me)) {
            return Err(DbtError::EngineIsWrapper {
                setting,
                path: resolved,
            });
        }
        return Ok(binary);
    }
    std::env::split_paths(path)
        .map(|dir| dir.join("dbt"))
        .filter(|candidate| candidate.is_file())
        .find(|candidate| !is_me(candidate, me))
        .ok_or(DbtError::NotFound)
}

/// The file a configured binary names, as `Command` finds it: a bare name through `PATH`, a path as it is.
fn resolve(binary: &Path, path: &OsStr) -> Option<PathBuf> {
    if binary.components().count() > 1 || binary.is_absolute() {
        return Some(binary.to_owned());
    }
    std::env::split_paths(path)
        .map(|dir| dir.join(binary))
        .find(|candidate| candidate.is_file())
}

fn is_me(candidate: &Path, me: Option<&Path>) -> bool {
    me.is_some_and(|me| std::fs::canonicalize(candidate).is_ok_and(|c| c == me))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_itself_on_path() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(first.join("dbt"), "wrapper").unwrap();
        std::fs::write(second.join("dbt"), "engine").unwrap();
        let me = std::fs::canonicalize(first.join("dbt")).unwrap();
        let path = std::env::join_paths([&first, &second]).unwrap();
        let found = locate_in(None, None, &path, Some(&me)).unwrap();
        assert_eq!(found, second.join("dbt"));
        let explicit = locate_in(Some(Path::new("/x/dbt")), None, &path, Some(&me)).unwrap();
        assert_eq!(explicit, PathBuf::from("/x/dbt"));
        assert!(locate_in(None, None, &OsString::new(), None).is_err());
    }

    /// `VDP_DBT_BIN=dbt` where `dbt` on PATH is the wrapper itself would start the wrapper again and again.
    #[test]
    fn a_setting_that_names_the_wrapper_itself_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("dbt"), "wrapper").unwrap();
        let me = std::fs::canonicalize(dir.path().join("dbt")).unwrap();
        let path = std::env::join_paths([dir.path()]).unwrap();
        let error = locate_in(None, Some(OsString::from("dbt")), &path, Some(&me)).unwrap_err();
        assert!(error.to_string().contains("VDP_DBT_BIN"), "{error}");
        let error = locate_in(Some(&me), None, &path, Some(&me)).unwrap_err();
        assert!(error.to_string().contains("[dbt].binary"), "{error}");
        assert!(
            error.to_string().contains(&me.display().to_string()),
            "{error}"
        );
    }
}
