use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use crate::{CoreError, Environment, Runner};

/// The origin of the values nobody configured.
const BUILT_IN: &str = "built-in defaults";

/// A configuration file for [`Config::load`]: [`optional`](ConfigFile::optional) (skipped when it does not exist) or
/// [`required`](ConfigFile::required).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFile {
    path: PathBuf,
    presence: Presence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Presence {
    Optional,
    Required,
}

impl ConfigFile {
    /// A file that is read when it exists and skipped when it does not (`/etc/vdp/vdp.toml`, the project's `vdp.toml`).
    pub fn optional(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            presence: Presence::Optional,
        }
    }

    /// A file that must exist (`--config`, `$VDP_CONFIG`).
    pub fn required(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            presence: Presence::Required,
        }
    }

    /// The path of the file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether a missing file is an error.
    pub const fn is_required(&self) -> bool {
        matches!(self.presence, Presence::Required)
    }
}

/// `[core]`: what every command needs before it can do anything else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CoreSettings {
    /// Environment used when neither `--env` nor `environment_var` says otherwise.
    pub default_environment: Environment,
    /// Variable naming the environment (the Python utilities read `DBT_DEPLOY_TARGET`).
    pub environment_var: String,
    /// Dotenv file, relative to the dbt project root.
    pub dotenv: PathBuf,
    /// Directory with the organisation's CA certificates; a relative value is relative to the project root. Empty: the
    /// first existing directory of `/usr/app/dbt/assets` (only in CI, [`Runner::Ci`]), `<project>/../assets` and
    /// `/usr/app/dbt/assets`; when none exists, the first of those candidates (outside CI with a project:
    /// `<project>/../assets`).
    pub assets_dir: PathBuf,
    /// The SingleStore ADBC driver every database connection goes through. Empty: `$VDP_ADBC_DRIVER`, else
    /// `lib/dbt/libadbc_driver_singlestore.so` above the dbt executable or vdp itself, else the library path.
    pub adbc_driver: PathBuf,
}

impl Default for CoreSettings {
    fn default() -> Self {
        Self {
            default_environment: Environment::LDV,
            environment_var: "DBT_DEPLOY_TARGET".into(),
            dotenv: PathBuf::from(".devcontainer/.env"),
            assets_dir: PathBuf::new(),
            adbc_driver: PathBuf::new(),
        }
    }
}

impl CoreSettings {
    /// Resolves the assets directory for a project root (see [`CoreSettings::assets_dir`]).
    pub fn resolve_assets_dir(&self, project_root: Option<&Path>, runner: Runner) -> PathBuf {
        const IMAGE_ASSETS: &str = "/usr/app/dbt/assets";
        if !self.assets_dir.as_os_str().is_empty() {
            return match project_root {
                Some(root) if self.assets_dir.is_relative() => root.join(&self.assets_dir),
                _ => self.assets_dir.clone(),
            };
        }
        let mut candidates = Vec::new();
        if runner.is_ci() {
            candidates.push(PathBuf::from(IMAGE_ASSETS));
        }
        if let Some(root) = project_root {
            candidates.push(root.join("..").join("assets"));
        }
        candidates.push(PathBuf::from(IMAGE_ASSETS));
        candidates
            .iter()
            .find(|c| c.is_dir())
            .unwrap_or(&candidates[0])
            .clone()
    }
}

/// `[secrets]`: where secret values come from and which source wins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SecretsSettings {
    /// KV v2 mount of the VDP secrets.
    pub vault_mount: String,
    /// Sources, highest priority first: `vault:<path>` (`{env}` = lower-case environment, `ldv`; `{env_short}` = its
    /// short name, `dev`), `dotenv`, `env`.
    pub precedence: Vec<String>,
    /// Fail when Vault cannot be read. When false (the Python behaviour) the toolkit warns and goes on with
    /// local secrets.
    pub vault_required: bool,
}

impl Default for SecretsSettings {
    fn default() -> Self {
        Self {
            vault_mount: "kv-other".into(),
            // The Python utilities ended up with this precedence: Vault `vdp/<env>/dbt` was exported first, then
            // the dotenv file was loaded with override=True, then `vdp/airflow` was exported on top.
            precedence: vec![
                "vault:vdp/airflow".into(),
                "dotenv".into(),
                "vault:vdp/{env}/dbt".into(),
                "env".into(),
            ],
            vault_required: false,
        }
    }
}

/// `[environments.<ENV>]`: per-environment endpoints. The four built-in environments are always defined; a section
/// with another name (`[environments.dev]`) defines an environment of that name, starting from the non-production
/// defaults.
///
/// "Vault" is the secrets server: OpenBao or HashiCorp Vault, which share the API (AppRole login, KV v2 reads).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct EnvironmentSettings {
    /// Base URL of the Vault (OpenBao or HashiCorp Vault) server.
    pub vault_url: String,
    /// File name in the assets directory; the CA for SingleStore TLS (`VDP_SSL_CA`), and for Vault TLS unless
    /// `vault_ca_certificate` is set.
    pub ca_certificate: String,
    /// File name in the assets directory; the CA for Vault TLS. Empty: `ca_certificate`
    /// ([`EnvironmentSettings::vault_ca_file`]).
    pub vault_ca_certificate: String,
    /// Variables holding the AppRole role id; the first one that is set wins.
    pub role_id_vars: Vec<String>,
    /// Variables holding the AppRole secret id; the first one that is set wins.
    pub secret_id_vars: Vec<String>,
}

impl Default for EnvironmentSettings {
    fn default() -> Self {
        Self::non_production()
    }
}

impl EnvironmentSettings {
    /// `LDV`, `ABT` and custom environments: the non-production OpenBao, the non-production CA (for OpenBao and
    /// SingleStore) and the `_LDV_ABT` AppRole.
    pub fn non_production() -> Self {
        Self {
            vault_url: "https://openbao.ops.example.com".into(),
            ca_certificate: "root_intermediate_nonprod.cert".into(),
            vault_ca_certificate: String::new(),
            role_id_vars: vec!["KEYVAULT_ROLE_ID".into(), "KEYVAULT_ROLE_ID_LDV_ABT".into()],
            secret_id_vars: vec![
                "KEYVAULT_SECRET_ID".into(),
                "KEYVAULT_SECRET_ID_LDV_ABT".into(),
            ],
        }
    }

    /// `CBT`: production tier for Vault (the production OpenBao, the production CA for it and the `_CBT_PRD` AppRole,
    /// as `PRD`), while its SingleStore presents a certificate of the non-production CA. The one built-in environment
    /// with two CA files.
    pub fn cbt() -> Self {
        Self {
            ca_certificate: "root_intermediate_nonprod.cert".into(),
            vault_ca_certificate: "root_intermediate_prod.cert".into(),
            ..Self::production()
        }
    }

    /// `PRD`: the production OpenBao, the production CA (for OpenBao and SingleStore) and the `_CBT_PRD` AppRole.
    pub fn production() -> Self {
        Self {
            vault_url: "https://openbao.example.com".into(),
            ca_certificate: "root_intermediate_prod.cert".into(),
            vault_ca_certificate: String::new(),
            role_id_vars: vec!["KEYVAULT_ROLE_ID".into(), "KEYVAULT_ROLE_ID_CBT_PRD".into()],
            secret_id_vars: vec![
                "KEYVAULT_SECRET_ID".into(),
                "KEYVAULT_SECRET_ID_CBT_PRD".into(),
            ],
        }
    }

    /// The built-in defaults of `env`: [`production`](Self::production) for `PRD`, [`cbt`](Self::cbt) for `CBT`,
    /// [`non_production`](Self::non_production) for every other environment (`LDV`, `ABT`, custom ones).
    pub fn built_in(env: Environment) -> Self {
        if env == Environment::PRD {
            Self::production()
        } else if env == Environment::CBT {
            Self::cbt()
        } else {
            Self::non_production()
        }
    }

    /// The file name, in the assets directory, of the CA for Vault TLS: `vault_ca_certificate`, or `ca_certificate`
    /// when that is empty (blank). Empty when both are.
    pub fn vault_ca_file(&self) -> &str {
        if self.vault_ca_certificate.trim().is_empty() {
            &self.ca_certificate
        } else {
            &self.vault_ca_certificate
        }
    }
}

fn default_environments() -> BTreeMap<Environment, EnvironmentSettings> {
    Environment::ALL
        .into_iter()
        .map(|env| (env, EnvironmentSettings::built_in(env)))
        .collect()
}

/// The merged configuration document plus the core's own sections.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    document: Table,
    origins: Vec<String>,
    /// The documents as merged (environment keys canonical), lowest priority first, to name the one with a mistake.
    layers: Vec<(String, Table)>,
    pub core: CoreSettings,
    pub secrets: SecretsSettings,
    pub environments: BTreeMap<Environment, EnvironmentSettings>,
}

impl Default for Config {
    fn default() -> Self {
        Self::from_documents(Vec::new()).expect("built-in defaults are valid")
    }
}

impl Config {
    /// Sections owned by the core.
    pub const CORE_SECTIONS: [&'static str; 3] = ["core", "secrets", "environments"];

    /// Loads and merges files in order (later files win key by key). Missing files are skipped unless they are
    /// [`required`](ConfigFile::required).
    ///
    /// # Errors
    ///
    /// [`CoreError::Read`] when a file exists (or is required) but cannot be read; [`CoreError::Config`] when a file is
    /// not valid TOML, a core section has the wrong shape, or `[core].default_environment` is not a defined environment.
    pub fn load(files: &[ConfigFile]) -> Result<Self, CoreError> {
        let mut documents = Vec::new();
        for file in files {
            let path = file.path();
            match std::fs::read_to_string(path) {
                Ok(text) => {
                    let table = text.parse::<Table>().map_err(|e| CoreError::Config {
                        origin: path.display().to_string(),
                        detail: e.to_string(),
                    })?;
                    documents.push((path.display().to_string(), table));
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && !file.is_required() => {}
                Err(source) => {
                    return Err(CoreError::Read {
                        path: path.to_owned(),
                        source,
                    });
                }
            }
        }
        Self::from_documents(documents)
    }

    /// Builds the configuration from parsed documents (`(origin, table)`), overlaid on the built-in defaults.
    ///
    /// # Errors
    ///
    /// [`CoreError::Config`] when the `[core]`, `[secrets]` or `[environments]` section has the wrong shape, or
    /// `[core].default_environment` is not a defined environment.
    ///
    /// Environment sections are matched case-insensitively across documents: `[environments.qa]` in a later document
    /// overrides `[environments.QA]` of an earlier one key by key and keeps the name `QA`; two spellings of one
    /// environment in the same document are an error. An error names the one document that holds the mistake.
    pub fn from_documents(documents: Vec<(String, Table)>) -> Result<Self, CoreError> {
        let mut document = Self::core_defaults();
        let mut origins = vec![BUILT_IN.to_owned()];
        let mut layers = Vec::with_capacity(documents.len());
        for (origin, mut table) in documents {
            if let Err(detail) = canonical_environment_keys(&mut table, &document) {
                return Err(CoreError::Config { origin, detail });
            }
            deep_merge(&mut document, table.clone());
            origins.push(origin.clone());
            layers.push((origin, table));
        }
        let mut config = Self {
            document,
            origins,
            layers,
            core: CoreSettings::default(),
            secrets: SecretsSettings::default(),
            environments: BTreeMap::new(),
        };
        config.core = config.typed("core")?;
        config.secrets = config.typed("secrets")?;
        config.environments = config.typed("environments")?;
        config.core.default_environment = config
            .known_environment(config.core.default_environment)
            .map_err(|e| CoreError::Config {
                origin: config.default_environment_origin().to_owned(),
                detail: format!("[core].default_environment: {e}"),
            })?;
        Ok(config)
    }

    /// The configured environment called `name` (case-insensitive; a built-in name or alias stands for that built-in
    /// environment), as the configuration spells it. A name that is not configured is not interned.
    ///
    /// # Errors
    ///
    /// [`CoreError::UnknownEnvironment`] when `name` is not a valid environment name or the configuration does not
    /// define it.
    pub fn environment_named(&self, name: &str) -> Result<Environment, CoreError> {
        match Environment::built_in(name) {
            Some(env) => self.known_environment(env),
            None => self.configured(name.trim()),
        }
    }

    /// `env` if the configuration defines it (case-insensitive), as the configuration spells it.
    ///
    /// # Errors
    ///
    /// [`CoreError::UnknownEnvironment`] when the configuration does not define `env`.
    pub fn known_environment(&self, env: Environment) -> Result<Environment, CoreError> {
        self.configured(env.as_str())
    }

    fn configured(&self, name: &str) -> Result<Environment, CoreError> {
        self.environments
            .keys()
            .find(|known| known.as_str().eq_ignore_ascii_case(name))
            .copied()
            .ok_or_else(|| CoreError::UnknownEnvironment {
                name: name.to_owned(),
                known: self
                    .environments
                    .keys()
                    .map(|e| e.as_str().to_owned())
                    .collect(),
            })
    }

    /// The document that set `[core].default_environment` last (the built-in defaults when none did).
    fn default_environment_origin(&self) -> &str {
        self.layers
            .iter()
            .rev()
            .find(|(_, layer)| {
                layer
                    .get("core")
                    .and_then(Value::as_table)
                    .is_some_and(|core| core.contains_key("default_environment"))
            })
            .map_or(BUILT_IN, |(origin, _)| origin.as_str())
    }

    fn core_defaults() -> Table {
        let mut table = Table::new();
        let to_value = |v: Result<Value, toml::ser::Error>| v.expect("defaults serialise");
        table.insert(
            "core".into(),
            to_value(Value::try_from(CoreSettings::default())),
        );
        table.insert(
            "secrets".into(),
            to_value(Value::try_from(SecretsSettings::default())),
        );
        let environments: BTreeMap<String, EnvironmentSettings> = default_environments()
            .into_iter()
            .map(|(k, v)| (k.as_str().to_owned(), v))
            .collect();
        table.insert(
            "environments".into(),
            to_value(Value::try_from(environments)),
        );
        table
    }

    /// Section `name` of the merged document as `T`; an error names the document that brought in the mistake.
    fn typed<T: DeserializeOwned>(&self, name: &str) -> Result<T, CoreError> {
        section_of(&self.document, name).map_err(|detail| CoreError::Config {
            origin: self.culprit::<T>(name, &detail),
            detail,
        })
    }

    /// The document that brought in the mistake `detail` of section `name`. The section is rebuilt layer by layer
    /// (built-in defaults first): the culprit is the first layer from which on every merge fails with `detail`, so a
    /// later file that only adds valid keys is not blamed, and neither is an earlier one whose keys were fine.
    fn culprit<T: DeserializeOwned>(&self, name: &str, detail: &str) -> String {
        let mut merged = Table::new();
        if let Some(defaults) = Self::core_defaults().remove(name) {
            merged.insert(name.to_owned(), defaults);
        }
        let mut culprit = None;
        for (origin, layer) in &self.layers {
            let Some(section) = layer.get(name) else {
                continue;
            };
            let mut overlay = Table::new();
            overlay.insert(name.to_owned(), section.clone());
            deep_merge(&mut merged, overlay);
            match section_of::<T>(&merged, name) {
                Err(failure) if failure == detail => {
                    culprit.get_or_insert(origin);
                }
                _ => culprit = None,
            }
        }
        culprit.map_or_else(|| self.origins.join(" + "), Clone::clone)
    }

    /// A module's section, with the module's defaults for everything not configured.
    ///
    /// # Errors
    ///
    /// [`CoreError::Config`] when the section exists but does not deserialize into `T`; it names the file that holds
    /// the mistake.
    pub fn section<T: DeserializeOwned + Default>(&self, name: &str) -> Result<T, CoreError> {
        match self.document.get(name) {
            None => Ok(T::default()),
            Some(_) => self.typed(name),
        }
    }

    /// Top-level sections nobody claims (typos, or a module this build lacks).
    pub fn unknown_sections(&self, known: &[&str]) -> Vec<String> {
        self.document
            .keys()
            .filter(|k| !Self::CORE_SECTIONS.contains(&k.as_str()) && !known.contains(&k.as_str()))
            .cloned()
            .collect()
    }

    /// Where the values came from, lowest priority first.
    pub fn origins(&self) -> &[String] {
        &self.origins
    }

    /// The Vault settings of `env`: the configured ones, else its built-in defaults
    /// ([`EnvironmentSettings::built_in`]).
    pub fn environment(&self, env: Environment) -> EnvironmentSettings {
        self.environments
            .get(&env)
            .cloned()
            .unwrap_or_else(|| EnvironmentSettings::built_in(env))
    }
}

/// Section `name` of `document` as `T` (an absent section is an empty table); the error text names the section.
fn section_of<T: DeserializeOwned>(document: &Table, name: &str) -> Result<T, String> {
    document
        .get(name)
        .cloned()
        .unwrap_or_else(|| Value::Table(Table::new()))
        .try_into()
        .map_err(|e: toml::de::Error| format!("[{name}]: {e}"))
}

/// Writes the environment keys of `document` (one configuration file) as they are spelled in `merged` (the files
/// before it, over the built-in defaults), so that every spelling of an environment is one section and the layers merge
/// key by key instead of standing side by side.
///
/// - Built-in names and aliases: `[environments.prd]` and `[environments.PRD]` are the same section, and so are
///   `[environments.dev]` and `[environments.LDV]` (`val` is `ABT`, see [`Environment::ALIASES`]); they are written
///   `LDV`, `ABT`, `CBT`, `PRD`. When one file has several spellings of one built-in environment, they are merged key by
///   key: the canonical spelling first, then the others in byte order (capitals before lower case), each over the one
///   before, so `dev` over `LDV` and `ldv` over `dev`.
/// - Other names are case-insensitive too: a name an earlier file defined is written as that file spelled it, so
///   `[environments.qa]` in the project's `vdp.toml` overrides `[environments.QA]` of `/etc/vdp/vdp.toml` key by key and
///   the environment stays `QA`. Two spellings of one such name in the same file have no order to decide between
///   them: an error naming both.
fn canonical_environment_keys(document: &mut Table, merged: &Table) -> Result<(), String> {
    let Some(Value::Table(environments)) = document.get_mut("environments") else {
        return Ok(());
    };
    let known: Vec<&str> = match merged.get("environments") {
        Some(Value::Table(known)) => known.keys().map(String::as_str).collect(),
        _ => Vec::new(),
    };
    let mut renames: Vec<(String, String)> = Vec::new();
    let mut custom: Vec<&str> = Vec::new();
    for key in environments.keys() {
        if let Some(env) = Environment::built_in(key) {
            if env.as_str() != key {
                renames.push((key.clone(), env.as_str().to_owned()));
            }
            continue;
        }
        let name = key.trim();
        if let Some(other) = custom.iter().find(|c| c.eq_ignore_ascii_case(name)) {
            return Err(format!(
                "[environments]: `{other}` and `{key}` are one environment (names are case-insensitive); keep one \
                 spelling"
            ));
        }
        custom.push(key);
        if let Some(spelled) = known.iter().find(|k| k.trim().eq_ignore_ascii_case(name))
            && *spelled != key
        {
            renames.push((key.clone(), (*spelled).to_owned()));
        }
    }
    // Byte order, whatever order the table iterates in (`toml`'s `preserve_order` keeps the file's order).
    renames.sort();
    for (from, to) in renames {
        if let Some(value) = environments.remove(&from) {
            match (environments.get_mut(&to), value) {
                (Some(Value::Table(existing)), Value::Table(incoming)) => {
                    deep_merge(existing, incoming);
                }
                (_, value) => {
                    environments.insert(to, value);
                }
            }
        }
    }
    Ok(())
}

/// Merges `overlay` into `base`: tables merge key by key, everything else is replaced.
pub fn deep_merge(base: &mut Table, overlay: Table) {
    for (key, value) in overlay {
        match (base.get_mut(&key), value) {
            (Some(Value::Table(existing)), Value::Table(incoming)) => {
                deep_merge(existing, incoming);
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> (String, Table) {
        ("test.toml".into(), text.parse().unwrap())
    }

    /// The environment contract the Python utilities share: OpenBao everywhere, `CBT` in the production tier for Vault
    /// (the `PRD` server and AppRole) while its SingleStore keeps the non-production CA.
    #[test]
    fn defaults_reproduce_the_python_environment_contract() {
        let config = Config::default();
        assert_eq!(config.core.environment_var, "DBT_DEPLOY_TARGET");
        for env in [Environment::LDV, Environment::ABT] {
            let settings = config.environment(env);
            assert_eq!(
                settings.vault_url, "https://openbao.ops.example.com",
                "{env}"
            );
            assert_eq!(
                settings.ca_certificate, "root_intermediate_nonprod.cert",
                "{env}"
            );
            assert_eq!(settings.vault_ca_certificate, "", "{env}");
            assert_eq!(
                settings.vault_ca_file(),
                "root_intermediate_nonprod.cert",
                "{env}"
            );
            assert_eq!(
                settings.role_id_vars,
                ["KEYVAULT_ROLE_ID", "KEYVAULT_ROLE_ID_LDV_ABT"]
            );
            assert_eq!(
                settings.secret_id_vars,
                ["KEYVAULT_SECRET_ID", "KEYVAULT_SECRET_ID_LDV_ABT"]
            );
        }
        let prd = config.environment(Environment::PRD);
        assert_eq!(prd.vault_url, "https://openbao.example.com");
        assert_eq!(prd.ca_certificate, "root_intermediate_prod.cert");
        assert_eq!(prd.vault_ca_certificate, "");
        assert_eq!(prd.vault_ca_file(), "root_intermediate_prod.cert");
        assert_eq!(
            prd.role_id_vars,
            ["KEYVAULT_ROLE_ID", "KEYVAULT_ROLE_ID_CBT_PRD"]
        );
        assert_eq!(
            prd.secret_id_vars,
            ["KEYVAULT_SECRET_ID", "KEYVAULT_SECRET_ID_CBT_PRD"]
        );
        assert_eq!(config.secrets.precedence[0], "vault:vdp/airflow");
    }

    /// `CBT` reads its secrets from the production OpenBao with the `PRD` AppRole and the production CA, but its
    /// SingleStore (`ca_certificate`, `VDP_SSL_CA`) is signed by the non-production CA.
    #[test]
    fn cbt_uses_the_production_vault_and_the_non_production_database_ca() {
        let config = Config::default();
        let cbt = config.environment(Environment::CBT);
        let prd = config.environment(Environment::PRD);
        assert_eq!(cbt, EnvironmentSettings::cbt());
        assert_eq!(cbt.vault_url, "https://openbao.example.com");
        assert_eq!(cbt.vault_url, prd.vault_url, "the same server as PRD");
        assert_eq!(cbt.ca_certificate, "root_intermediate_nonprod.cert");
        assert_eq!(cbt.vault_ca_certificate, "root_intermediate_prod.cert");
        assert_eq!(cbt.vault_ca_file(), "root_intermediate_prod.cert");
        assert_eq!(cbt.vault_ca_file(), prd.vault_ca_file());
        assert_eq!(
            cbt.role_id_vars,
            ["KEYVAULT_ROLE_ID", "KEYVAULT_ROLE_ID_CBT_PRD"]
        );
        assert_eq!(
            cbt.secret_id_vars,
            ["KEYVAULT_SECRET_ID", "KEYVAULT_SECRET_ID_CBT_PRD"]
        );
        assert_eq!(cbt.role_id_vars, prd.role_id_vars);
        assert_eq!(cbt.secret_id_vars, prd.secret_id_vars);
        // The fallback of `Config::environment` agrees with the merged defaults.
        for env in Environment::ALL {
            assert_eq!(
                config.environment(env),
                EnvironmentSettings::built_in(env),
                "{env}"
            );
        }
        assert_eq!(
            EnvironmentSettings::built_in(Environment::named("qa-1").unwrap()),
            EnvironmentSettings::non_production()
        );
    }

    /// An empty `vault_ca_certificate` means `ca_certificate`, so a configuration written before the key existed keeps
    /// one CA for both; a set one wins for Vault only.
    #[test]
    fn an_empty_vault_ca_certificate_falls_back_to_ca_certificate() {
        let config = Config::from_documents(vec![doc("[environments.LDV]\nca_certificate = \"db.cert\"\n\
             [environments.ABT]\nca_certificate = \"db.cert\"\nvault_ca_certificate = \"  \"\n\
             [environments.PRD]\nca_certificate = \"db.cert\"\nvault_ca_certificate = \"bao.cert\"\n\
             [environments.CBT]\nvault_ca_certificate = \"\"\n\
             [environments.qa-1]\nca_certificate = \"\"\n")])
        .unwrap();
        let ldv = config.environment(Environment::LDV);
        assert_eq!(ldv.vault_ca_certificate, "", "the default stays empty");
        assert_eq!(ldv.vault_ca_file(), "db.cert");
        assert_eq!(
            config.environment(Environment::ABT).vault_ca_file(),
            "db.cert",
            "blank is empty"
        );
        let prd = config.environment(Environment::PRD);
        assert_eq!(prd.vault_ca_file(), "bao.cert");
        assert_eq!(
            prd.ca_certificate, "db.cert",
            "the database CA is not touched"
        );
        // Emptied on purpose, CBT's Vault falls back to its (non-production) database CA.
        assert_eq!(
            config.environment(Environment::CBT).vault_ca_file(),
            "root_intermediate_nonprod.cert"
        );
        let qa = config.environment_named("qa-1").unwrap();
        assert_eq!(config.environment(qa).vault_ca_file(), "", "no CA at all");
    }

    #[test]
    fn partial_overrides_keep_the_other_defaults() {
        let config = Config::from_documents(vec![doc(
            "[environments.PRD]\nvault_url = \"https://other:8200\"\n[secrets]\nvault_required = true\n",
        )])
        .unwrap();
        let prd = config.environment(Environment::PRD);
        assert_eq!(prd.vault_url, "https://other:8200");
        assert_eq!(prd.ca_certificate, "root_intermediate_prod.cert");
        assert!(config.secrets.vault_required);
        assert_eq!(config.secrets.vault_mount, "kv-other");
    }

    #[test]
    fn typos_are_errors() {
        let error = Config::from_documents(vec![doc("[core]\ndefault_enviroment = \"PRD\"\n")])
            .unwrap_err()
            .to_string();
        assert!(error.contains("default_enviroment"), "{error}");
    }

    #[test]
    fn module_sections_default_and_unknown_sections_are_listed() {
        #[derive(Debug, Default, PartialEq, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct Demo {
            flag: bool,
        }
        let config =
            Config::from_documents(vec![doc("[demo]\nflag = true\n[typo]\nx = 1\n")]).unwrap();
        assert_eq!(config.section::<Demo>("demo").unwrap(), Demo { flag: true });
        assert_eq!(config.section::<Demo>("absent").unwrap(), Demo::default());
        assert_eq!(config.unknown_sections(&["demo"]), ["typo"]);
    }

    #[test]
    fn later_files_win() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.toml");
        let b = dir.path().join("b.toml");
        std::fs::write(&a, "[core]\ndefault_environment = \"ABT\"\n").unwrap();
        std::fs::write(&b, "[core]\ndefault_environment = \"PRD\"\n").unwrap();
        let config = Config::load(&[
            ConfigFile::optional(a),
            ConfigFile::optional(b),
            ConfigFile::optional(dir.path().join("missing.toml")),
        ])
        .unwrap();
        assert_eq!(config.core.default_environment, Environment::PRD);
        assert!(Config::load(&[ConfigFile::required(dir.path().join("missing.toml"))]).is_err());
    }

    /// The dbt workshop: DBT_DEPLOY_TARGET=dev|val|prd, no Vault, no TLS. `dev`, `val` and `prd` are the aliases of
    /// `LDV`, `ABT` and `PRD`, so their sections override those environments' defaults key by key.
    #[test]
    fn environments_are_the_configured_sections() {
        let config = Config::from_documents(vec![doc("[core]\ndefault_environment = \"dev\"\n\
             [environments.dev]\nvault_url = \"\"\nca_certificate = \"\"\n\
             [environments.val]\nvault_url = \"\"\n\
             [environments.prd]\nvault_url = \"\"\n\
             [environments.qa-1]\nvault_url = \"\"\n")])
        .unwrap();
        let dev = config.environment_named("DEV").unwrap();
        assert_eq!(dev, Environment::LDV);
        assert_eq!(config.core.default_environment, dev);
        assert_eq!(config.environment(dev).ca_certificate, "");
        assert_eq!(config.environment(dev).vault_url, "");
        // `val` is ABT: the section overrides the non-production defaults key by key.
        let val = config.environment_named("val").unwrap();
        assert_eq!(val, Environment::ABT);
        assert_eq!(config.environment(val).vault_url, "");
        assert_eq!(
            config.environment(val).role_id_vars[1],
            "KEYVAULT_ROLE_ID_LDV_ABT"
        );
        // `prd` is PRD: the section overrides the production defaults key by key.
        let prd = config.environment_named("prd").unwrap();
        assert_eq!(prd, Environment::PRD);
        assert_eq!(config.environment(prd).vault_url, "");
        assert_eq!(
            config.environment(prd).ca_certificate,
            "root_intermediate_prod.cert"
        );
        // A genuinely custom environment is kept as written and starts from the non-production defaults.
        let qa = config.environment_named("QA-1").unwrap();
        assert_eq!(qa.as_str(), "qa-1", "spelled as configured");
        assert!(!qa.is_built_in());
        let error = config.environment_named("tst").unwrap_err().to_string();
        assert!(
            error.contains("'tst'") && error.contains("(configured: LDV, ABT, CBT, PRD, qa-1;"),
            "no dev/val/prd duplicates: {error}"
        );
        // Without sections only the four built-in environments exist, and `dev` is one of them.
        assert_eq!(
            Config::default().environment_named("dev").unwrap(),
            Environment::LDV
        );
        let error = Config::default()
            .environment_named("xyz")
            .unwrap_err()
            .to_string();
        assert!(error.contains("LDV, ABT, CBT, PRD"), "{error}");
        let error = Config::from_documents(vec![doc("[core]\ndefault_environment = \"tst\"\n")])
            .unwrap_err()
            .to_string();
        assert!(error.contains("default_environment"), "{error}");
    }

    fn layered(files: &[(&str, &str)]) -> Result<Config, CoreError> {
        Config::from_documents(
            files
                .iter()
                .map(|(origin, text)| ((*origin).to_owned(), text.parse().unwrap()))
                .collect(),
        )
    }

    /// `[environments.QA]` in one file and `[environments.qa]` in a later one are one environment: the layers merge
    /// key by key (the later file wins), and the name keeps the first file's spelling.
    #[test]
    fn custom_spellings_in_different_files_merge_and_the_later_file_wins() {
        let config = layered(&[
            (
                "/etc/vdp/vdp.toml",
                "[environments.QA]\nvault_url = \"https://a\"\nca_certificate = \"qa.cert\"\n",
            ),
            (
                "/proj/vdp.toml",
                "[environments.qa]\nvault_url = \"https://b\"\n",
            ),
            (
                "/proj/override.toml",
                "[environments.Qa]\nrole_id_vars = []\n",
            ),
        ])
        .unwrap();
        let qa = config.environment_named("qa").unwrap();
        assert_eq!(qa.as_str(), "QA", "the first spelling names it");
        assert_eq!(config.environment_named("QA").unwrap(), qa);
        let settings = config.environment(qa);
        assert_eq!(settings.vault_url, "https://b", "the later file wins");
        assert_eq!(settings.ca_certificate, "qa.cert", "keys of both survive");
        assert!(settings.role_id_vars.is_empty());
        let customs: Vec<&str> = config
            .environments
            .keys()
            .filter(|e| !e.is_built_in())
            .map(|e| e.as_str())
            .collect();
        assert_eq!(customs, ["QA"], "one environment, not two");
    }

    /// Two spellings of one custom environment in the same file have no "later file" to decide: an error naming both.
    #[test]
    fn custom_spellings_in_one_file_are_an_error_naming_both() {
        let error = layered(&[(
            "/proj/vdp.toml",
            "[environments.QA]\nvault_url = \"https://a\"\n[environments.qa]\nvault_url = \"https://b\"\n",
        )])
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("/proj/vdp.toml") && error.contains("`QA`") && error.contains("`qa`"),
            "{error}"
        );
    }

    /// Several spellings of one built-in environment in one file: canonical first, then the others in byte order, each
    /// over the one before (`ldv` over `dev` over `LDV`, `prd` over `Prd`).
    #[test]
    fn built_in_spellings_in_one_file_merge_in_byte_order() {
        let config = layered(&[(
            "/proj/vdp.toml",
            "[environments.ldv]\nvault_url = \"ldv\"\n[environments.LDV]\nvault_url = \"LDV\"\nca_certificate = \"c\"\n\
             [environments.dev]\nvault_url = \"dev\"\nrole_id_vars = []\n\
             [environments.prd]\nvault_url = \"prd\"\n[environments.Prd]\nvault_url = \"Prd\"\n",
        )])
        .unwrap();
        let ldv = config.environment(Environment::LDV);
        assert_eq!(ldv.vault_url, "ldv");
        assert_eq!(ldv.ca_certificate, "c");
        assert!(ldv.role_id_vars.is_empty());
        assert_eq!(config.environment(Environment::PRD).vault_url, "prd");
    }

    /// Looking up a name that is not configured does not intern (leak) it.
    #[test]
    fn unknown_names_are_not_interned() {
        let config = Config::default();
        assert!(config.environment_named("never_configured_7f3a").is_err());
        assert!(!Environment::is_interned("never_configured_7f3a"));
    }

    /// An error in a layered configuration names the one file that holds the mistake, plus the section and key.
    #[test]
    fn config_errors_name_the_file_with_the_mistake() {
        #[derive(Debug, Default, PartialEq, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct Demo {
            flag: bool,
        }
        let files = [
            (
                "/etc/vdp/vdp.toml",
                "[core]\ndefault_environment = \"ABT\"\n",
            ),
            ("/proj/vdp.toml", "[core]\ndefault_enviroment = \"PRD\"\n"),
            (
                "/home/me/vdp.toml",
                "[secrets]\nvault_required = true\n[core]\ndotenv = \".env\"\n",
            ),
        ];
        let error = layered(&files).unwrap_err().to_string();
        assert!(
            error.starts_with("invalid configuration in /proj/vdp.toml: [core]: ")
                && error.contains("default_enviroment"),
            "{error}"
        );
        // The first file of two with a typo in one section.
        let error = layered(&[
            ("/a.toml", "[environments.PRD]\nvault_rul = \"x\"\n"),
            ("/b.toml", "[environments.PRD]\nvault_url = \"y\"\n"),
        ])
        .unwrap_err()
        .to_string();
        assert!(
            error.starts_with("invalid configuration in /a.toml: [environments]: ")
                && error.contains("vault_rul"),
            "{error}"
        );
        // A wrong type in the later file.
        let error = layered(&[
            ("/a.toml", "[secrets]\nvault_required = true\n"),
            ("/b.toml", "[secrets]\nvault_required = \"yes\"\n"),
        ])
        .unwrap_err()
        .to_string();
        assert!(
            error.starts_with("invalid configuration in /b.toml: [secrets]: "),
            "{error}"
        );
        // An undefined default environment: the file that set it last.
        let error = layered(&[
            ("/a.toml", "[core]\ndefault_environment = \"PRD\"\n"),
            ("/b.toml", "[core]\ndefault_environment = \"tst\"\n"),
            ("/c.toml", "[core]\ndotenv = \".env\"\n"),
        ])
        .unwrap_err()
        .to_string();
        assert!(
            error.starts_with("invalid configuration in /b.toml: [core].default_environment: "),
            "{error}"
        );
        // A module section.
        let config = layered(&[
            ("/a.toml", "[demo]\nflag = true\n"),
            ("/b.toml", "[demo]\nnmae = \"x\"\n"),
            ("/c.toml", "[demo]\nflag = false\n"),
        ])
        .unwrap();
        let error = config.section::<Demo>("demo").unwrap_err().to_string();
        assert!(
            error.starts_with("invalid configuration in /b.toml: [demo]: ")
                && error.contains("nmae"),
            "{error}"
        );
        let config = layered(&[
            ("/a.toml", "[demo]\nflag = true\n"),
            ("/c.toml", "[demo]\nflag = false\n"),
        ])
        .unwrap();
        assert_eq!(
            config.section::<Demo>("demo").unwrap(),
            Demo { flag: false }
        );
    }

    /// An alias section and the canonical one are the same section: merged key by key, the alias over the canonical
    /// one, exactly as `prd` over `PRD` always was.
    #[test]
    fn alias_and_canonical_sections_merge_and_the_alias_wins_conflicts() {
        let config = Config::from_documents(vec![doc(
            "[environments.LDV]\nvault_url = \"https://canonical:8200\"\nca_certificate = \"canonical.cert\"\n\
             [environments.dev]\nvault_url = \"https://alias:8200\"\n\
             [environments.PRD]\nvault_url = \"https://canonical-prd:8200\"\n\
             [environments.prd]\nvault_url = \"https://lower-prd:8200\"\n",
        )])
        .unwrap();
        let ldv = config.environment(Environment::LDV);
        assert_eq!(ldv.vault_url, "https://alias:8200", "the alias wins");
        assert_eq!(ldv.ca_certificate, "canonical.cert", "keys of both survive");
        assert_eq!(
            config.environment(Environment::PRD).vault_url,
            "https://lower-prd:8200",
            "`prd` over `PRD`, as before aliases existed"
        );
        let error = config.environment_named("xyz").unwrap_err().to_string();
        assert!(
            error.contains("(configured: LDV, ABT, CBT, PRD;"),
            "{error}"
        );
    }
}
