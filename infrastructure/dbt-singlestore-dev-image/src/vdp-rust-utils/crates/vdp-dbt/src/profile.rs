//! The dbt profile, so modules connect to exactly the database dbt uses.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dbt_yaml::Value;
use minijinja::value::ValueKind;
use vdp_db::{ClientCertificate, ConnectionSettings, TlsMode};
use vdp_secrets::{ExposeSecret, SecretString};

use crate::{DbtError, DbtProject};

/// Where a connection came from.
#[derive(Debug, Clone)]
pub struct ResolvedTarget {
    pub profiles_file: PathBuf,
    pub profile: String,
    pub target: String,
    pub settings: ConnectionSettings,
}

/// `profiles.yml` as dbt finds it: only in `--profiles-dir` when given, else only in `$DBT_PROFILES_DIR` when set,
/// else in the project root and then in `~/.dbt`. When there is none, the path dbt would have read first.
pub fn profiles_file(project_root: &Path, profiles_dir: Option<&Path>) -> PathBuf {
    locate(project_root, profiles_dir, &ProfilesEnv::read()).file
}

/// The variables the search for `profiles.yml` depends on, read in this one place.
#[derive(Debug, Clone, Default)]
struct ProfilesEnv {
    /// `$DBT_PROFILES_DIR` (dbt's `--profiles-dir` reads it when the flag is absent).
    profiles_dir: Option<PathBuf>,
    /// `$HOME`, for `~/.dbt`.
    home: Option<PathBuf>,
}

impl ProfilesEnv {
    fn read() -> Self {
        let var = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        Self {
            profiles_dir: var("DBT_PROFILES_DIR"),
            home: var("HOME"),
        }
    }
}

/// Why a `profiles.yml` was chosen, for the error when it does not exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Searched {
    /// `--profiles-dir`: dbt looks nowhere else.
    Flag,
    /// `$DBT_PROFILES_DIR`: dbt looks nowhere else.
    Variable,
    /// The project root, then `~/.dbt`.
    Defaults,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Located {
    file: PathBuf,
    searched: Searched,
}

fn locate(project_root: &Path, profiles_dir: Option<&Path>, env: &ProfilesEnv) -> Located {
    const FILE: &str = "profiles.yml";
    let exclusive = profiles_dir
        .map(|dir| (dir.to_owned(), Searched::Flag))
        .or_else(|| {
            env.profiles_dir
                .clone()
                .map(|dir| (dir, Searched::Variable))
        });
    if let Some((dir, searched)) = exclusive {
        return Located {
            file: dir.join(FILE),
            searched,
        };
    }
    let candidates: Vec<PathBuf> = [
        Some(project_root.to_owned()),
        env.home.as_ref().map(|h| h.join(".dbt")),
    ]
    .into_iter()
    .flatten()
    .map(|dir| dir.join(FILE))
    .collect();
    let file = candidates
        .iter()
        .find(|c| c.is_file())
        .unwrap_or(&candidates[0])
        .clone();
    Located {
        file,
        searched: Searched::Defaults,
    }
}

impl Searched {
    fn missing(self) -> &'static str {
        match self {
            Self::Flag => "no profiles.yml in --profiles-dir (dbt looks nowhere else)",
            Self::Variable => "no profiles.yml in $DBT_PROFILES_DIR (dbt looks nowhere else)",
            Self::Defaults => "no profiles.yml in the project root nor in ~/.dbt",
        }
    }
}

/// Options for [`resolve`].
#[derive(Clone, Copy)]
pub struct ResolveOptions<'a> {
    pub profiles_dir: Option<&'a Path>,
    pub target: Option<&'a str>,
    /// The variables dbt would see in its environment (the secrets of the dotenv file and Vault, then the
    /// process environment): answers `env_var(...)` and `DBT_TARGET`.
    pub lookup: &'a dyn Fn(&str) -> Option<SecretString>,
}

impl std::fmt::Debug for ResolveOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolveOptions")
            .field("profiles_dir", &self.profiles_dir)
            .field("target", &self.target)
            .field("lookup", &"<lookup>")
            .finish()
    }
}

/// Reads the profile of `project` and maps its SingleStore target to connection settings.
///
/// The target is dbt's: `options.target` (`--target`), else `DBT_TARGET` from `options.lookup`, else the profile's
/// `target:`, else `default`.
///
/// # Errors
///
/// [`DbtError::Profile`] when `profiles.yml` does not exist where dbt looks for it, cannot be read or rendered, has no
/// such profile or target, or the target is not a usable SingleStore target. Errors name the file, the key and the
/// variable, never a value.
pub fn resolve(
    project: &DbtProject,
    options: ResolveOptions<'_>,
) -> Result<ResolvedTarget, DbtError> {
    resolve_in(project, options, &ProfilesEnv::read())
}

fn resolve_in(
    project: &DbtProject,
    options: ResolveOptions<'_>,
    env: &ProfilesEnv,
) -> Result<ResolvedTarget, DbtError> {
    let located = locate(&project.root, options.profiles_dir, env);
    let file = located.file;
    let error = |detail: String| DbtError::Profile {
        path: file.clone(),
        detail,
    };
    if !file.is_file() {
        return Err(error(located.searched.missing().to_owned()));
    }
    let text = std::fs::read_to_string(&file).map_err(|e| error(e.to_string()))?;
    let values: BTreeMap<String, SecretString> = names_in(&text)
        .into_iter()
        .filter_map(|name| (options.lookup)(&name).map(|v| (name, v)))
        .collect();
    let jinja = jinja(values);
    // As dbt does, only the values of the selected target are rendered: another target's `var('SCHEMA')` or
    // missing variable must not stop this one. A file whose Jinja is not inside YAML values (a `{% if %}` around
    // whole targets) is rendered as a whole first.
    let (doc, render_values): (Value, bool) = match dbt_yaml::from_str::<Value>(&text) {
        Ok(doc) => (doc, true),
        Err(_) => {
            let rendered = jinja
                .render_str(&text, ())
                .map_err(|e| error(e.to_string()))?;
            let doc = dbt_yaml::from_str(&rendered).map_err(|e| error(e.to_string()))?;
            (doc, false)
        }
    };
    let render = |value: String| -> Result<String, String> {
        if render_values && (value.contains("{{") || value.contains("{%")) {
            jinja.render_str(&value, ()).map_err(|e| e.to_string())
        } else {
            Ok(value)
        }
    };
    let profile = doc
        .get(project.profile.as_str())
        .ok_or_else(|| error(format!("no profile `{}`", project.profile)))?;
    let target_name = target_name(&options, profile, &render).map_err(error)?;
    let output = profile
        .get("outputs")
        .and_then(|o| o.get(target_name.as_str()))
        .ok_or_else(|| {
            error(format!(
                "profile `{}` has no target `{target_name}`",
                project.profile
            ))
        })?;
    let settings = to_settings(output, &render)
        .map_err(|detail| error(format!("target `{target_name}`: {detail}")))?;
    Ok(ResolvedTarget {
        profiles_file: file.clone(),
        profile: project.profile.clone(),
        target: target_name,
        settings,
    })
}

/// dbt's order: `--target`, `$DBT_TARGET` (not empty), the profile's `target:` (rendered), `default`.
fn target_name(
    options: &ResolveOptions<'_>,
    profile: &Value,
    render: &dyn Fn(String) -> Result<String, String>,
) -> Result<String, String> {
    if let Some(target) = options.target {
        return Ok(target.to_owned());
    }
    if let Some(target) = (options.lookup)("DBT_TARGET")
        .map(|t| t.expose_secret().to_owned())
        .filter(|t| !t.is_empty())
    {
        return Ok(target);
    }
    let default_target = profile
        .get("target")
        .and_then(scalar)
        .map(render)
        .transpose()
        .map_err(|e| format!("target: {e}"))?;
    Ok(default_target.unwrap_or_else(|| "default".to_owned()))
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s, ..) => Some(s.clone()),
        Value::Number(n, ..) => Some(n.to_string()),
        Value::Bool(b, ..) => Some(b.to_string()),
        _ => None,
    }
}

/// The Jinja of profiles.yml: `env_var('X', 'default')` from `values`, `var('X', 'default')`, which gives the
/// default (dbt fills `var()` in a profile only from `--vars` on its command line, which the toolkit's own
/// connections do not have), and dbt's filters `as_number`, `as_bool`, `as_native`, `as_text`.
fn jinja(values: BTreeMap<String, SecretString>) -> minijinja::Environment<'static> {
    let mut env = minijinja::Environment::new();
    env.add_function(
        "var",
        |name: String,
         default: Option<minijinja::Value>|
         -> Result<minijinja::Value, minijinja::Error> {
            default.ok_or_else(|| {
                minijinja::Error::new(
                    minijinja::ErrorKind::InvalidOperation,
                    format!("var('{name}') has no default (vdp does not see dbt's --vars)"),
                )
            })
        },
    );
    env.add_function(
        "env_var",
        move |name: String, default: Option<String>| -> Result<String, minijinja::Error> {
            // The only place a looked-up value is exposed: the moment it is rendered.
            values
                .get(&name)
                .map(|value| value.expose_secret().to_owned())
                .or(default)
                .ok_or_else(|| {
                    minijinja::Error::new(
                        minijinja::ErrorKind::InvalidOperation,
                        format!("env_var('{name}') is not set and has no default"),
                    )
                })
        },
    );
    env.add_filter("as_native", as_native);
    env.add_filter("as_bool", as_native);
    env.add_filter("as_text", as_text);
    env.add_filter("as_number", as_number);
    env
}

/// dbt's `as_native` (and `as_bool`, which dbt also passes through when rendering text): the value unchanged.
#[allow(clippy::unnecessary_wraps)] // the signature minijinja filters have
fn as_native(value: minijinja::Value) -> Result<minijinja::Value, minijinja::Error> {
    Ok(value)
}

/// dbt's `as_text`: booleans and numbers as text, `none` as empty text, strings unchanged.
fn as_text(value: minijinja::Value) -> Result<minijinja::Value, minijinja::Error> {
    match value.kind() {
        ValueKind::Bool | ValueKind::Number => Ok(minijinja::Value::from(value.to_string())),
        ValueKind::String => Ok(value),
        ValueKind::None => Ok(minijinja::Value::from("")),
        kind => Err(filter_error("as_text", kind)),
    }
}

/// dbt's `as_number`: text that is an `i32` becomes that number, other text stays as it is; `none` is 0.
fn as_number(value: minijinja::Value) -> Result<minijinja::Value, minijinja::Error> {
    match value.kind() {
        ValueKind::Undefined | ValueKind::Bool | ValueKind::Number => Ok(value),
        ValueKind::None => Ok(minijinja::Value::from(0)),
        ValueKind::String => Ok(value
            .as_str()
            .and_then(|text| text.parse::<i32>().ok())
            .map_or(value.clone(), minijinja::Value::from)),
        kind => Err(filter_error("as_number", kind)),
    }
}

/// A filter that cannot take a value of this kind; the value itself is never in the message.
fn filter_error(filter: &str, kind: ValueKind) -> minijinja::Error {
    minijinja::Error::new(
        minijinja::ErrorKind::InvalidOperation,
        format!("Failed applying '{filter}' filter to {kind}"),
    )
}

/// Variable names used with `env_var(...)`, so only those are looked up.
fn names_in(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("env_var(") {
        rest = &rest[start + "env_var(".len()..];
        let trimmed = rest.trim_start();
        if let Some(quote) = trimmed.chars().next().filter(|c| *c == '\'' || *c == '"') {
            let body = &trimmed[1..];
            if let Some(end) = body.find(quote) {
                names.push(body[..end].to_owned());
            }
        }
    }
    names
}

/// Maps a `type: singlestore` output with the rules of `/opt/dbt/crates/dbt-auth/src/singlestore/mod.rs`.
fn to_settings(
    output: &Value,
    render: &dyn Fn(String) -> Result<String, String>,
) -> Result<ConnectionSettings, String> {
    let keyed = |keys: &[&'static str]| -> Result<Option<(&'static str, String)>, String> {
        keys.iter()
            .find_map(|k| output.get(*k).and_then(scalar).map(|v| (*k, v)))
            .map(|(key, value)| {
                render(value)
                    .map(|rendered| (key, rendered))
                    .map_err(|e| format!("{key}: {e}"))
            })
            .transpose()
    };
    let lookup = |keys: &[&'static str]| -> Result<Option<String>, String> {
        keyed(keys).map(|found| found.map(|(_, value)| value))
    };
    let kind = lookup(&["type"])?.unwrap_or_default();
    if kind != "singlestore" {
        return Err(format!("type is `{kind}`, expected `singlestore`"));
    }
    let host = lookup(&["host"])?.ok_or("no host")?;
    let port: u16 = lookup(&["port"])?
        .unwrap_or_else(|| "3306".into())
        .parse()
        .map_err(|_| "port is not a number")?;
    let user = lookup(&["user"])?.ok_or("no user")?;
    let mut settings = ConnectionSettings::new(host, port, user);
    // Rendered straight into a SecretString: the password never lives on as plain text here.
    settings.password = keyed(&["password", "token", "jwt"])?
        .map(|(_, password)| SecretString::from(password))
        .filter(|p| !p.expose_secret().is_empty());
    settings.database = Some(lookup(&["database", "dbname"])?.ok_or("no database")?);
    let ca = lookup(&["ssl_ca", "sslrootcert"])?;
    let cert = lookup(&["ssl_cert"])?;
    let key = lookup(&["ssl_key"])?;
    if cert.is_some() != key.is_some() {
        return Err("both ssl_cert and ssl_key must be provided".into());
    }
    settings.tls = match lookup(&["ssl_mode", "sslmode"])? {
        Some(mode) => {
            TlsMode::parse(&mode).ok_or_else(|| format!("unsupported ssl_mode `{mode}`"))?
        }
        None if ca.is_some() || cert.is_some() => TlsMode::VerifyCa,
        None => TlsMode::Disabled,
    };
    settings.ca_certificate = ca.map(PathBuf::from);
    settings.client_certificate = cert.zip(key).map(|(certificate, key)| ClientCertificate {
        certificate: certificate.into(),
        key: key.into(),
    });
    if let Some((key, timeout)) = keyed(&["connect_timeout", "timeout"])? {
        let digits = timeout.trim().trim_end_matches('s');
        match digits.parse::<u64>() {
            Ok(seconds) => settings.connect_timeout = Duration::from_secs(seconds),
            Err(_) => tracing::warn!(
                key,
                value = %timeout,
                default_seconds = settings.connect_timeout.as_secs(),
                "the profile's {key} is not a number of seconds; using the default"
            ),
        }
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(dir: &Path, profiles: &str) -> DbtProject {
        std::fs::write(dir.join("dbt_project.yml"), "name: proj\nprofile: p\n").unwrap();
        std::fs::write(dir.join("profiles.yml"), profiles).unwrap();
        DbtProject::load(dir).unwrap()
    }

    const PROFILES: &str = "p:\n  target: dev\n  outputs:\n    dev:\n      type: singlestore\n      host: \"{{ env_var('SS_HOST', '127.0.0.1') }}\"\n      port: 3306\n      user: \"{{ env_var('SINGLESTORE_USER') }}\"\n      password: \"{{ env_var('SINGLESTORE_PASS') }}\"\n      database: db1\n      schema: db1\n    tls:\n      type: singlestore\n      host: h\n      user: u\n      database: d\n      ssl_ca: /ca.pem\n";

    #[test]
    fn renders_env_var_and_maps_the_target() {
        let dir = tempfile::tempdir().unwrap();
        let project = project(dir.path(), PROFILES);
        let lookup = |name: &str| match name {
            "SINGLESTORE_USER" => Some(SecretString::from("jdoe")),
            "SINGLESTORE_PASS" => Some(SecretString::from("pw")),
            _ => None,
        };
        let resolved = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: None,
                lookup: &lookup,
            },
        )
        .unwrap();
        assert_eq!(resolved.target, "dev");
        assert_eq!(resolved.settings.endpoint(), "jdoe@127.0.0.1:3306/db1");
        assert_eq!(resolved.settings.tls, TlsMode::Disabled);
        let tls = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: Some("tls"),
                lookup: &lookup,
            },
        )
        .unwrap();
        // Certificates without ssl_mode mean verify_ca, as in dbt.
        assert_eq!(tls.settings.tls, TlsMode::VerifyCa);
        let missing = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: None,
                lookup: &|_| None,
            },
        )
        .unwrap_err();
        assert!(
            missing.to_string().contains("SINGLESTORE_USER"),
            "{missing}"
        );
    }

    /// The client's profiles.yml: `var('SCHEMA', '')` in other targets, and an `env_var` without default only
    /// those targets need. Neither may stop the selected target; `var()` gives its default where it is used.
    #[test]
    fn only_the_selected_target_is_rendered_and_var_gives_its_default() {
        let dir = tempfile::tempdir().unwrap();
        let profiles = "p:\n  target: \"{{ env_var('DBT_TARGET', 'default') }}\"\n  outputs:\n    default:\n      type: singlestore\n      host: h\n      user: u\n      database: \"{{ env_var('DBT_DEPLOY_TARGET', 'dev') }}_edw_dv_rdv\"\n    run:\n      type: singlestore\n      host: h\n      user: \"{{ env_var('RUN_USER') }}\"\n      database: d\n      schema: \"{{ var('SCHEMA', '') }}\"\n      threads: \"{{ var('THREADS', 4) }}\"\n    strict:\n      type: singlestore\n      host: h\n      user: u\n      database: \"{{ var('DATABASE') }}\"\n";
        let project = project(dir.path(), profiles);
        let none = |_: &str| None;
        let default = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: None,
                lookup: &none,
            },
        )
        .unwrap();
        assert_eq!(default.target, "default");
        assert_eq!(default.settings.database.as_deref(), Some("dev_edw_dv_rdv"));
        let val = |name: &str| (name == "DBT_DEPLOY_TARGET").then(|| SecretString::from("val"));
        let default = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: None,
                lookup: &val,
            },
        )
        .unwrap();
        assert_eq!(default.settings.database.as_deref(), Some("val_edw_dv_rdv"));

        let run = |name: &str| match name {
            "RUN_USER" => Some(SecretString::from("runner")),
            "DBT_TARGET" => Some(SecretString::from("run")),
            _ => None,
        };
        let selected = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: None,
                lookup: &run,
            },
        )
        .unwrap();
        assert_eq!(
            selected.target, "run",
            "the default target name is rendered too"
        );
        assert_eq!(selected.settings.endpoint(), "runner@h:3306/d");
        // The run target needs RUN_USER: only when it is the one selected.
        let error = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: Some("run"),
                lookup: &none,
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("RUN_USER"), "{error}");
        let error = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: Some("strict"),
                lookup: &none,
            },
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("var('DATABASE') has no default"),
            "{error}"
        );
    }

    /// Jinja around whole targets is not YAML: the file is rendered first, as before.
    #[test]
    fn jinja_outside_values_renders_the_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let profiles = "p:\n  target: dev\n  outputs:\n{% for t in ['dev', 'val'] %}\n    {{ t }}:\n      type: singlestore\n      host: h\n      user: u\n      database: \"{{ t }}_db\"\n{% endfor %}\n";
        let project = project(dir.path(), profiles);
        let val = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: Some("val"),
                lookup: &|_| None,
            },
        )
        .unwrap();
        assert_eq!(val.settings.database.as_deref(), Some("val_db"));
    }

    /// dbt treats `--profiles-dir` as exclusive: a directory without profiles.yml is an error, never another file.
    #[test]
    fn an_explicit_profiles_dir_without_profiles_yml_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let project = project(dir.path(), PROFILES);
        let typo = dir.path().join("typo");
        std::fs::create_dir_all(&typo).unwrap();
        let lookup = |name: &str| (name == "SINGLESTORE_USER").then(|| SecretString::from("jdoe"));
        let error = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(&typo),
                target: None,
                lookup: &lookup,
            },
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&typo.join("profiles.yml").display().to_string()),
            "{error}"
        );
    }

    /// dbt's order: `--target`, then `$DBT_TARGET`, then the profile's `target:`, then `default`.
    #[test]
    fn dbt_target_comes_before_the_profile_default_and_default_is_the_last_resort() {
        let dir = tempfile::tempdir().unwrap();
        let project = project(dir.path(), PROFILES);
        let lookup = |name: &str| (name == "DBT_TARGET").then(|| SecretString::from("tls"));
        let resolved = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: None,
                lookup: &lookup,
            },
        )
        .unwrap();
        assert_eq!(resolved.target, "tls");
        let no_default = "p:\n  outputs:\n    default:\n      type: singlestore\n      host: h\n      user: u\n      database: d\n";
        let project = self::project(dir.path(), no_default);
        let resolved = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: None,
                lookup: &|_| None,
            },
        )
        .unwrap();
        assert_eq!(resolved.target, "default");
    }

    /// dbt's filters `as_number`, `as_bool`, `as_native` and `as_text` work in profiles.yml.
    #[test]
    fn dbt_filters_are_known() {
        let dir = tempfile::tempdir().unwrap();
        let profiles = "p:\n  target: dev\n  outputs:\n    dev:\n      type: singlestore\n      host: \"{{ env_var('SS_HOST') | as_text }}\"\n      port: \"{{ env_var('SS_PORT') | as_number }}\"\n      user: \"{{ 'u' | as_native }}\"\n      database: \"{{ 'd' | as_bool }}\"\n";
        let project = project(dir.path(), profiles);
        let lookup = |name: &str| match name {
            "SS_PORT" => Some(SecretString::from("3307")),
            "SS_HOST" => Some(SecretString::from("h")),
            _ => None,
        };
        let resolved = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: None,
                lookup: &lookup,
            },
        )
        .unwrap();
        assert_eq!(resolved.settings.endpoint(), "u@h:3307/d");
    }

    /// `$DBT_PROFILES_DIR` is exclusive like the flag; the flag wins over it; without either the project root
    /// comes before `~/.dbt`.
    #[test]
    fn the_profiles_search_follows_dbt() {
        let dir = tempfile::tempdir().unwrap();
        let (root, variable, home) = (
            dir.path().join("p"),
            dir.path().join("v"),
            dir.path().join("h"),
        );
        for d in [&root, &variable, &home.join(".dbt")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(home.join(".dbt/profiles.yml"), "").unwrap();
        let env = ProfilesEnv {
            profiles_dir: Some(variable.clone()),
            home: Some(home.clone()),
        };
        let found = locate(&root, None, &env);
        assert_eq!(found.file, variable.join("profiles.yml"));
        assert_eq!(found.searched, Searched::Variable);
        let flag = dir.path().join("flag");
        assert_eq!(locate(&root, Some(&flag), &env).searched, Searched::Flag);
        let defaults = ProfilesEnv {
            profiles_dir: None,
            home: Some(home.clone()),
        };
        assert_eq!(
            locate(&root, None, &defaults).file,
            home.join(".dbt/profiles.yml")
        );
        std::fs::write(root.join("profiles.yml"), "").unwrap();
        assert_eq!(
            locate(&root, None, &defaults).file,
            root.join("profiles.yml")
        );

        // A $DBT_PROFILES_DIR without profiles.yml stops resolve, naming the variable and the path.
        let project = project(&root, PROFILES);
        let error = resolve_in(
            &project,
            ResolveOptions {
                profiles_dir: None,
                target: None,
                lookup: &|_| None,
            },
            &env,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("$DBT_PROFILES_DIR"), "{error}");
        assert!(
            error.contains(&variable.join("profiles.yml").display().to_string()),
            "{error}"
        );
    }

    /// The password becomes a SecretString; no looked-up value appears in an error.
    #[test]
    fn values_stay_secret() {
        let dir = tempfile::tempdir().unwrap();
        let project = project(dir.path(), PROFILES);
        let lookup = |name: &str| match name {
            "SINGLESTORE_USER" => Some(SecretString::from("jdoe")),
            "SINGLESTORE_PASS" => Some(SecretString::from("pw-123")),
            _ => None,
        };
        let resolved = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: None,
                lookup: &lookup,
            },
        )
        .unwrap();
        let password = resolved.settings.password.as_ref().unwrap();
        assert_eq!(password.expose_secret(), "pw-123");
        assert!(!format!("{resolved:?}").contains("pw-123"));
        let broken = "p:\n  target: dev\n  outputs:\n    dev:\n      type: singlestore\n      host: h\n      user: u\n      password: \"{{ env_var('SINGLESTORE_PASS') | as_number | int(1, 2, 3) }}\"\n      database: d\n";
        let project = self::project(dir.path(), broken);
        let error = resolve(
            &project,
            ResolveOptions {
                profiles_dir: Some(dir.path()),
                target: None,
                lookup: &lookup,
            },
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("password"), "{error}");
        assert!(!error.contains("pw-123"), "{error}");
    }
}
