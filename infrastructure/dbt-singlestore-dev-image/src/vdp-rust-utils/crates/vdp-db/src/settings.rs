use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use secrecy::{ExposeSecret, SecretString};
use vdp_secrets::SecretProvider;

/// TLS behaviour, using the `ssl_mode` vocabulary of the dbt v2 SingleStore profile
/// (`/opt/dbt/crates/dbt-auth/src/singlestore/mod.rs`), so a profile means the same thing to dbt and to us.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TlsMode {
    /// Plain TCP (`disabled`).
    #[default]
    Disabled,
    /// TLS when the server offers it, without certificate checks; plain TCP otherwise (`preferred`).
    Preferred,
    /// TLS required, certificate not verified (`required`).
    SkipVerify,
    /// TLS required, certificate chain verified, host name not checked (`verify_ca`).
    VerifyCa,
    /// TLS required, chain and host name verified (`verify_full`).
    VerifyFull,
}

impl TlsMode {
    /// Parses a profile `ssl_mode` value with the aliases dbt accepts.
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "disable" | "disabled" | "false" | "off" => Self::Disabled,
            "prefer" | "preferred" => Self::Preferred,
            "require" | "required" | "true" => Self::SkipVerify,
            "verify_ca" | "verify-ca" | "verifyca" => Self::VerifyCa,
            "verify_full" | "verify-full" | "verifyfull" | "verifyidentity" | "verify-identity" => {
                Self::VerifyFull
            }
            _ => return None,
        })
    }

    /// Whether the mode makes the connection use TLS (everything but `Disabled` and `Preferred`).
    pub const fn is_enforced(&self) -> bool {
        matches!(self, Self::SkipVerify | Self::VerifyCa | Self::VerifyFull)
    }
}

/// A client certificate and its private key (PEM files).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientCertificate {
    pub certificate: PathBuf,
    pub key: PathBuf,
}

/// Errors when building [`ConnectionSettings`] from a map or [`SecretProvider`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error("missing required connection setting: {keys}")]
    MissingRequired { field: &'static str, keys: String },
    #[error("conflicting synonyms for {field}: '{first_key}' and '{second_key}'")]
    ConflictingSynonyms {
        field: &'static str,
        first_key: String,
        second_key: String,
    },
    #[error("invalid port in '{key}': '{value}'")]
    InvalidPort { key: String, value: String },
}

/// Everything needed to open a SingleStore session.
#[derive(Clone)]
pub struct ConnectionSettings {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: Option<SecretString>,
    pub database: Option<String>,
    pub tls: TlsMode,
    /// PEM file of the CA that signed the server certificate.
    pub ca_certificate: Option<PathBuf>,
    pub client_certificate: Option<ClientCertificate>,
    pub connect_timeout: Duration,
}

const DEFAULT_PORT: u16 = 3306;
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// Every key name (after the prefix) that names a setting, upper-case; only these keys are read.
const PROBED_SYNONYMS: [&str; 12] = [
    "HOST", "SERVER", "URL", "USER", "USERNAME", "PASS", "PASSWORD", "PWD", "DBNAME", "DB",
    "DATABASE", "PORT",
];

impl ConnectionSettings {
    /// Creates settings for `user` on `host:port` without password or database, TLS off and the default connect timeout.
    pub fn new(host: impl Into<String>, port: u16, user: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            port,
            user: user.into(),
            password: None,
            database: None,
            tls: TlsMode::Disabled,
            ca_certificate: None,
            client_certificate: None,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
        }
    }

    /// Parses connection settings from an arbitrary key-value map using case-insensitive synonyms
    /// (`host`/`server`/`url`, `user`/`username`, `pass`/`password`/`pwd`, `dbname`/`db`/`database`,
    /// `port`). Other keys are ignored: their values are not copied.
    ///
    /// # Errors
    ///
    /// [`SettingsError::MissingRequired`] when no host, user or password key is present; [`SettingsError::ConflictingSynonyms`]
    /// when two synonyms of one setting are both present; [`SettingsError::InvalidPort`] when the port is not a number
    /// below 65536.
    pub fn from_map<I, K, V>(entries: I) -> Result<Self, SettingsError>
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        let normalized = entries
            .into_iter()
            .filter(|(k, _)| is_synonym(k.as_ref()))
            .map(|(k, v)| LayerEntry {
                key: k.as_ref().to_owned(),
                name: k.as_ref().to_owned(),
                value: SecretString::from(v.as_ref()),
            })
            .collect::<Vec<_>>();
        let parsed = parse_single_layer(&normalized, false, false)?;
        finalize_settings(parsed, "", None, None)
    }

    /// Starts building [`ConnectionSettings`] from a [`SecretProvider`], supporting optional key
    /// prefixing (e.g. `"SINGLESTORE_"`), configured port/database overrides, and TLS settings.
    pub const fn from_secrets(secrets: &dyn SecretProvider) -> ConnectionSettingsBuilder<'_> {
        ConnectionSettingsBuilder {
            secrets,
            prefix: String::new(),
            port_override: None,
            database_override: None,
            tls: TlsMode::Disabled,
            ca_certificate: None,
            client_certificate: None,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
        }
    }

    /// `user@host:port/database`, without the password.
    pub fn endpoint(&self) -> String {
        format!(
            "{}@{}:{}/{}",
            self.user,
            self.host,
            self.port,
            self.database.as_deref().unwrap_or("")
        )
    }
}

/// Builder returned by [`ConnectionSettings::from_secrets`].
///
/// Only the synonym keys (`HOST`/`SERVER`/`URL`, `USER`/`USERNAME`, `PASS`/`PASSWORD`/`PWD`, `DBNAME`/`DB`/`DATABASE`,
/// `PORT`, case-insensitive, after the prefix) are read from the secret layers; every other secret stays where it is.
/// Precedence is by synonym first and by layer second: see [`ConnectionSettingsBuilder::build`].
#[derive(Debug)]
pub struct ConnectionSettingsBuilder<'a> {
    secrets: &'a dyn SecretProvider,
    prefix: String,
    port_override: Option<u16>,
    database_override: Option<String>,
    tls: TlsMode,
    ca_certificate: Option<PathBuf>,
    client_certificate: Option<ClientCertificate>,
    connect_timeout: Duration,
}

impl ConnectionSettingsBuilder<'_> {
    /// Reads the keys that start with `prefix` (case-insensitive), so `SOURCE_` finds `SOURCE_HOST`.
    #[must_use]
    pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = prefix.into();
        self
    }

    /// Fixes the connection port to `port`, ignoring any `PORT` secret.
    #[must_use]
    pub const fn port(mut self, port: u16) -> Self {
        self.port_override = Some(port);
        self
    }

    /// Fixes the connection database to `database`, ignoring any `DBNAME`/`DB`/`DATABASE` secret.
    #[must_use]
    pub fn database(mut self, database: impl Into<String>) -> Self {
        self.database_override = Some(database.into());
        self
    }

    /// Sets the TLS mode (default `Disabled`).
    #[must_use]
    pub const fn tls(mut self, tls: TlsMode) -> Self {
        self.tls = tls;
        self
    }

    /// Sets the CA certificate (PEM) that signed the server certificate.
    #[must_use]
    pub fn ca_certificate(mut self, path: impl Into<PathBuf>) -> Self {
        self.ca_certificate = Some(path.into());
        self
    }

    /// Sets the client certificate for mutual TLS.
    #[must_use]
    pub fn client_certificate(mut self, cert: ClientCertificate) -> Self {
        self.client_certificate = Some(cert);
        self
    }

    /// Sets the connect timeout.
    #[must_use]
    pub const fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// Reads the settings from the secret layers.
    ///
    /// Each setting takes the first synonym, in the order of its list (`host`, `server`, `url`; `user`, `username`;
    /// `pass`, `password`, `pwd`; `dbname`, `db`, `database`; `port`), that any layer holds, and of that synonym the
    /// value of the highest layer that holds it (layers in the precedence order of
    /// [`SecretProvider::layers`], first wins). Synonym order comes before layer order: with `PASS` in a lower layer
    /// and `PASSWORD` in a higher one, the password is the lower layer's `PASS`. Two different values for synonyms of one setting in the
    /// same layer are an error; across layers they are not.
    ///
    /// # Errors
    ///
    /// [`SettingsError::MissingRequired`] when no layer holds a host, user or password; [`SettingsError::ConflictingSynonyms`]
    /// when one layer holds two synonyms of one setting; [`SettingsError::InvalidPort`] when the port is not a valid number.
    pub fn build(self) -> Result<ConnectionSettings, SettingsError> {
        let ignore_db = self.database_override.is_some();
        let ignore_port = self.port_override.is_some();
        let mut layer_entries = Vec::new();

        for layer in self.secrets.layers() {
            let entries = collect_layer_entries(layer, &self.prefix);
            parse_single_layer(&entries, ignore_db, ignore_port)?;
            layer_entries.push(entries);
        }

        let merged = ParsedSlots {
            host: resolve_synonym_across_layers(&layer_entries, &["host", "server", "url"]),
            user: resolve_synonym_across_layers(&layer_entries, &["user", "username"]),
            password: resolve_synonym_across_layers(&layer_entries, &["pass", "password", "pwd"]),
            database: if ignore_db {
                None
            } else {
                resolve_synonym_across_layers(&layer_entries, &["dbname", "db", "database"])
            },
            port: if ignore_port {
                None
            } else {
                resolve_synonym_across_layers(&layer_entries, &["port"])
            },
        };

        let mut settings = finalize_settings(
            merged,
            &self.prefix,
            self.port_override,
            self.database_override,
        )?;
        settings.tls = self.tls;
        settings.ca_certificate = self.ca_certificate;
        settings.client_certificate = self.client_certificate;
        settings.connect_timeout = self.connect_timeout;
        Ok(settings)
    }
}

/// One found value per setting: the key it came from (for messages) and its value, kept secret because the
/// password is one of them. Deliberately without `Debug`.
#[derive(Default)]
struct ParsedSlots {
    host: Option<(String, SecretString)>,
    user: Option<(String, SecretString)>,
    password: Option<(String, SecretString)>,
    database: Option<(String, SecretString)>,
    port: Option<(String, SecretString)>,
}

/// A synonym key of one layer: `key` as the layer spells it (for messages), `name` without the prefix (the synonym)
/// and the value, kept secret. Deliberately without `Debug`.
struct LayerEntry {
    key: String,
    name: String,
    value: SecretString,
}

/// Whether `name` (without the prefix) is one of the synonyms, case-insensitively.
fn is_synonym(name: &str) -> bool {
    let name = name.trim();
    PROBED_SYNONYMS
        .iter()
        .any(|synonym| synonym.eq_ignore_ascii_case(name))
}

/// The part of `key` after `prefix` when `key` starts with it (case-insensitive) and has more; `None` otherwise,
/// also when `prefix.len()` falls inside a multi-byte character of `key`.
fn strip_prefix_ignore_case<'k>(key: &'k str, prefix: &str) -> Option<&'k str> {
    let head = key.get(..prefix.len())?;
    let rest = key.get(prefix.len()..)?;
    (head.eq_ignore_ascii_case(prefix) && !rest.is_empty()).then_some(rest)
}

/// The synonym keys of `layer` under `prefix`. Other keys are skipped without reading their values.
fn collect_layer_entries(layer: &dyn SecretProvider, prefix: &str) -> Vec<LayerEntry> {
    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();
    for key in layer.keys() {
        let Some(name) = strip_prefix_ignore_case(&key, prefix).filter(|name| is_synonym(name))
        else {
            continue;
        };
        let name = name.to_owned();
        seen.insert(key.clone());
        if let Some(value) = layer.get(&key) {
            entries.push(LayerEntry { key, name, value });
        }
    }
    // Providers such as EnvProvider intentionally return no keys from `keys()`, so probe canonical synonyms.
    for syn in PROBED_SYNONYMS {
        let candidates: Vec<String> = if prefix.is_empty() {
            vec![syn.to_owned(), syn.to_ascii_lowercase()]
        } else {
            vec![format!("{prefix}{syn}")]
        };
        for candidate in candidates {
            if seen.contains(&candidate) {
                continue;
            }
            if let Some(value) = layer.get(&candidate) {
                seen.insert(candidate.clone());
                entries.push(LayerEntry {
                    key: candidate,
                    name: syn.to_owned(),
                    value,
                });
            }
        }
    }
    entries
}

fn parse_single_layer(
    entries: &[LayerEntry],
    ignore_database: bool,
    ignore_port: bool,
) -> Result<ParsedSlots, SettingsError> {
    let mut slots = ParsedSlots::default();
    for entry in entries {
        let (slot, field) = match entry.name.trim().to_ascii_lowercase().as_str() {
            "host" | "server" | "url" => (&mut slots.host, "host"),
            "user" | "username" => (&mut slots.user, "user"),
            "pass" | "password" | "pwd" => (&mut slots.password, "password"),
            "dbname" | "db" | "database" if !ignore_database => (&mut slots.database, "database"),
            "port" if !ignore_port => (&mut slots.port, "port"),
            _ => continue,
        };
        assign_synonym(slot, field, entry)?;
    }
    Ok(slots)
}

/// The value of the first of `aliases` that any layer holds, the highest layer first: synonym order before layer
/// order.
fn resolve_synonym_across_layers(
    layers: &[Vec<LayerEntry>],
    aliases: &[&str],
) -> Option<(String, SecretString)> {
    aliases.iter().find_map(|alias| {
        layers.iter().find_map(|entries| {
            entries
                .iter()
                .find(|entry| entry.name.trim().eq_ignore_ascii_case(alias))
                .map(|entry| (entry.key.clone(), entry.value.clone()))
        })
    })
}

fn assign_synonym(
    slot: &mut Option<(String, SecretString)>,
    field: &'static str,
    entry: &LayerEntry,
) -> Result<(), SettingsError> {
    match slot {
        Some((prev_key, prev_val)) if prev_val.expose_secret() != entry.value.expose_secret() => {
            Err(SettingsError::ConflictingSynonyms {
                field,
                first_key: prev_key.clone(),
                second_key: entry.key.clone(),
            })
        }
        Some(_) => Ok(()),
        None => {
            *slot = Some((entry.key.clone(), entry.value.clone()));
            Ok(())
        }
    }
}

fn format_synonym_list(prefix: &str, names: &[&str]) -> String {
    let formatted: Vec<String> = if prefix.is_empty() {
        names.iter().map(|n| (*n).to_owned()).collect()
    } else {
        names
            .iter()
            .map(|n| format!("{prefix}{}", n.to_ascii_uppercase()))
            .collect()
    };
    match formatted.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} or {second}"),
        [init @ .., last] => format!("{}, or {last}", init.join(", ")),
    }
}

fn finalize_settings(
    slots: ParsedSlots,
    prefix: &str,
    port_override: Option<u16>,
    database_override: Option<String>,
) -> Result<ConnectionSettings, SettingsError> {
    let plain = |(_, value): (String, SecretString)| value.expose_secret().to_owned();
    let host = slots
        .host
        .map(plain)
        .ok_or_else(|| SettingsError::MissingRequired {
            field: "host",
            keys: format_synonym_list(prefix, &["host", "server", "url"]),
        })?;
    let user = slots
        .user
        .map(plain)
        .ok_or_else(|| SettingsError::MissingRequired {
            field: "user",
            keys: format_synonym_list(prefix, &["user", "username"]),
        })?;
    let (_, password) = slots
        .password
        .ok_or_else(|| SettingsError::MissingRequired {
            field: "password",
            keys: format_synonym_list(prefix, &["pass", "password", "pwd"]),
        })?;
    let port = match port_override {
        Some(port) => port,
        None => match slots.port {
            Some((key, raw)) => {
                let raw = raw.expose_secret();
                raw.trim()
                    .parse::<u16>()
                    .map_err(|_| SettingsError::InvalidPort {
                        key,
                        value: raw.to_owned(),
                    })?
            }
            None => DEFAULT_PORT,
        },
    };
    let mut settings = ConnectionSettings::new(host, port, user);
    settings.password = Some(password);
    settings.database = database_override.or_else(|| slots.database.map(plain));
    Ok(settings)
}

impl fmt::Debug for ConnectionSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectionSettings")
            .field("endpoint", &self.endpoint())
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("tls", &self.tls)
            .field("ca_certificate", &self.ca_certificate)
            .field("client_certificate", &self.client_certificate)
            .field("connect_timeout", &self.connect_timeout)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use vdp_secrets::MapProvider;

    use super::*;

    #[test]
    fn ssl_mode_aliases_match_dbt() {
        assert_eq!(TlsMode::parse("verify-ca"), Some(TlsMode::VerifyCa));
        assert_eq!(TlsMode::parse(" Required "), Some(TlsMode::SkipVerify));
        assert_eq!(TlsMode::parse("verifyidentity"), Some(TlsMode::VerifyFull));
        assert_eq!(TlsMode::parse("off"), Some(TlsMode::Disabled));
        assert_eq!(TlsMode::parse("sometimes"), None);
    }

    #[test]
    fn debug_never_shows_the_password() {
        let mut settings = ConnectionSettings::new("h", 3306, "u");
        settings.password = Some(SecretString::from("hunter2"));
        assert!(!format!("{settings:?}").contains("hunter2"));

        let mapped = ConnectionSettings::from_map([
            ("host", "db.example"),
            ("user", "alice"),
            ("pwd", "s3cr3t-pw"),
            ("api_secret", "never-in-debug"),
        ])
        .unwrap();
        let rendered = format!("{mapped:?}");
        assert!(!rendered.contains("s3cr3t-pw"));
        assert!(!rendered.contains("never-in-debug"));
        assert!(
            !rendered.contains("api_secret"),
            "other keys are not kept: {rendered}"
        );
    }

    #[test]
    fn from_map_accepts_every_synonym_case_insensitively_and_ignores_other_keys() {
        let host_variants = [
            ("host", "h1"),
            ("server", "h2"),
            ("URL", "h3"),
            ("SeRvEr", "h4"),
        ];
        let user_variants = [("user", "u1"), ("username", "u2"), ("UserName", "u3")];
        let pass_variants = [
            ("pass", "p1"),
            ("password", "p2"),
            ("pwd", "p3"),
            ("PwD", "p4"),
        ];
        let db_variants = [
            ("dbname", "d1"),
            ("db", "d2"),
            ("database", "d3"),
            ("DbName", "d4"),
        ];

        for (hk, hv) in host_variants {
            let s = ConnectionSettings::from_map([(hk, hv), ("user", "u"), ("pass", "p")]).unwrap();
            assert_eq!(s.host, hv);
            assert_eq!(s.port, 3306);
        }
        for (uk, uv) in user_variants {
            let s = ConnectionSettings::from_map([("host", "h"), (uk, uv), ("pass", "p")]).unwrap();
            assert_eq!(s.user, uv);
        }
        for (pk, pv) in pass_variants {
            let s = ConnectionSettings::from_map([("host", "h"), ("user", "u"), (pk, pv)]).unwrap();
            assert_eq!(s.password.unwrap().expose_secret(), pv);
        }
        for (dk, dv) in db_variants {
            let s = ConnectionSettings::from_map([
                ("host", "h"),
                ("user", "u"),
                ("pass", "p"),
                (dk, dv),
                ("PoRt", "3307"),
                ("pool_size", "8"),
                ("custom_flag", "on"),
            ])
            .unwrap();
            assert_eq!(s.database.as_deref(), Some(dv));
            assert_eq!(s.port, 3307);
        }
    }

    #[test]
    fn from_map_rejects_conflicting_synonyms_naming_both_keys() {
        let host_err = ConnectionSettings::from_map([
            ("host", "a.example"),
            ("SERVER", "b.example"),
            ("user", "u"),
            ("pass", "p"),
        ])
        .unwrap_err();
        assert_eq!(
            host_err,
            SettingsError::ConflictingSynonyms {
                field: "host",
                first_key: "host".into(),
                second_key: "SERVER".into(),
            }
        );
        let msg = host_err.to_string();
        assert!(msg.contains("host") && msg.contains("SERVER"), "{msg}");

        let pass_err = ConnectionSettings::from_map([
            ("host", "h"),
            ("user", "u"),
            ("pass", "secret-one"),
            ("PASSWORD", "secret-two"),
        ])
        .unwrap_err();
        let pass_msg = pass_err.to_string();
        assert!(
            pass_msg.contains("pass") && pass_msg.contains("PASSWORD"),
            "{pass_msg}"
        );
        assert!(
            !pass_msg.contains("secret-one") && !pass_msg.contains("secret-two"),
            "password leaked in conflict error: {pass_msg}"
        );
    }

    #[test]
    fn from_map_rejects_missing_required_keys_naming_the_key() {
        let no_host = ConnectionSettings::from_map([("user", "u"), ("pass", "p")]).unwrap_err();
        assert!(no_host.to_string().contains("host"), "{no_host}");

        let no_user = ConnectionSettings::from_map([("host", "h"), ("pass", "p")]).unwrap_err();
        assert!(no_user.to_string().contains("user"), "{no_user}");

        let no_pass = ConnectionSettings::from_map([("host", "h"), ("user", "u")]).unwrap_err();
        assert!(no_pass.to_string().contains("password"), "{no_pass}");
    }

    #[test]
    fn from_secrets_supports_prefix_defaults_and_synonyms() {
        let provider = MapProvider::new("vault")
            .with("SINGLESTORE_SERVER", "s2.example")
            .with("SINGLESTORE_USER", "admin")
            .with("SINGLESTORE_PWD", "secret")
            .with("OTHER_KEY", "ignored");
        let settings = ConnectionSettings::from_secrets(&provider)
            .prefix("SINGLESTORE_")
            .port(3308)
            .database("edw_db")
            .tls(TlsMode::VerifyFull)
            .build()
            .unwrap();
        assert_eq!(settings.host, "s2.example");
        assert_eq!(settings.port, 3308);
        assert_eq!(settings.user, "admin");
        assert_eq!(settings.password.unwrap().expose_secret(), "secret");
        assert_eq!(settings.database.as_deref(), Some("edw_db"));
        assert_eq!(settings.tls, TlsMode::VerifyFull);
    }

    #[test]
    fn only_synonym_keys_are_read_from_the_secrets() {
        use vdp_secrets::SecretProvider;

        /// Holds other tools' secrets next to the connection; reading one of them fails the test.
        #[derive(Debug)]
        struct Guarded;

        impl SecretProvider for Guarded {
            fn name(&self) -> String {
                "guarded".into()
            }

            fn get(&self, key: &str) -> Option<SecretString> {
                let value = match key {
                    "HOST" => "h.example",
                    "user" => "u",
                    "Password" => "p",
                    "PORT" => "3310",
                    "GITLAB_TOKEN" | "JIRA_TOKEN" => {
                        panic!("read a secret that is not a connection setting: {key}")
                    }
                    // Probed synonyms that this layer does not hold.
                    _ => return None,
                };
                Some(SecretString::from(value))
            }

            fn keys(&self) -> Vec<String> {
                [
                    "GITLAB_TOKEN",
                    "HOST",
                    "user",
                    "Password",
                    "JIRA_TOKEN",
                    "PORT",
                ]
                .map(String::from)
                .to_vec()
            }
        }

        let settings = ConnectionSettings::from_secrets(&Guarded).build().unwrap();
        assert_eq!(settings.endpoint(), "u@h.example:3310/");
        assert_eq!(settings.password.unwrap().expose_secret(), "p");
    }

    #[test]
    fn custom_secret_provider_without_layers_override_and_db_port_precedence_guards() {
        use secrecy::SecretString;
        use vdp_secrets::SecretProvider;

        #[derive(Debug)]
        struct CustomLeaf(Vec<(&'static str, &'static str)>);

        impl SecretProvider for CustomLeaf {
            fn name(&self) -> String {
                "custom-leaf".into()
            }

            fn get(&self, key: &str) -> Option<SecretString> {
                self.0
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| SecretString::from((*v).to_owned()))
            }

            fn keys(&self) -> Vec<String> {
                self.0.iter().map(|(k, _)| (*k).to_owned()).collect()
            }
        }

        // Default `layers()` works on a custom implementor without overriding `layers`.
        let custom = CustomLeaf(vec![
            ("SINGLESTORE_HOST", "custom.example"),
            ("SINGLESTORE_USER", "alice"),
            ("SINGLESTORE_PASS", "pw"),
        ]);
        assert_eq!(custom.layers().len(), 1);
        let from_custom = ConnectionSettings::from_secrets(&custom)
            .prefix("SINGLESTORE_")
            .build()
            .unwrap();
        assert_eq!(from_custom.host, "custom.example");
        assert_eq!(from_custom.user, "alice");

        // `.database(...)` and `.port(...)` ignore secret database/port overrides (even conflicting ones).
        let with_overrides = CustomLeaf(vec![
            ("SINGLESTORE_HOST", "s2.example"),
            ("SINGLESTORE_USER", "admin"),
            ("SINGLESTORE_PASS", "pw"),
            ("SINGLESTORE_DB", "wrong_db"),
            ("SINGLESTORE_DATABASE", "wrong_db2"),
            ("SINGLESTORE_DBNAME", "wrong_db3"),
            ("SINGLESTORE_PORT", "1"),
        ]);
        let fixed = ConnectionSettings::from_secrets(&with_overrides)
            .prefix("SINGLESTORE_")
            .port(3308)
            .database("edw_db")
            .build()
            .unwrap();
        assert_eq!(fixed.database.as_deref(), Some("edw_db"));
        assert_eq!(fixed.port, 3308);
    }

    #[test]
    fn a_key_with_a_multi_byte_character_across_the_prefix_end_does_not_match() {
        // `É` takes bytes 6 and 7, so byte 7 (the length of `SOURCE_`) is inside it.
        let provider = MapProvider::new("vault")
            .with("SOURCEÉX", "unrelated")
            .with("É", "short")
            .with("SOURCE_HOST", "h.example")
            .with("SOURCE_USER", "u")
            .with("SOURCE_PASS", "p");
        let settings = ConnectionSettings::from_secrets(&provider)
            .prefix("SOURCE_")
            .build()
            .unwrap();
        assert_eq!(settings.host, "h.example");
    }

    #[test]
    fn from_secrets_uses_first_of_precedence_across_layers_and_scopes_conflicts() {
        use vdp_secrets::{ChainProvider, SecretProvider};

        let make_env = || {
            MapProvider::new("env")
                .with("SINGLESTORE_HOST", "s2.example")
                .with("SINGLESTORE_USER", "admin")
                .with("SINGLESTORE_PASS", "from-env")
        };
        let make_vault = || {
            MapProvider::new("vault")
                .with("SINGLESTORE_PASSWORD", "from-vault")
                .with("SINGLESTORE_DB", "vault_db")
        };
        for layers in [
            vec![
                Box::new(make_env()) as Box<dyn SecretProvider>,
                Box::new(make_vault()),
            ],
            vec![
                Box::new(make_vault()) as Box<dyn SecretProvider>,
                Box::new(make_env()),
            ],
        ] {
            let chain = ChainProvider::new(layers);
            let resolved = ConnectionSettings::from_secrets(&chain)
                .prefix("SINGLESTORE_")
                .port(3306)
                .database("edw_dv_rdv")
                .build()
                .unwrap();
            assert_eq!(
                resolved.password.as_ref().unwrap().expose_secret(),
                "from-env"
            );
            assert_eq!(resolved.database.as_deref(), Some("edw_dv_rdv"));
            assert_eq!(resolved.port, 3306);
        }

        let single_layer_conflict = MapProvider::new("env")
            .with("SINGLESTORE_HOST", "s2.example")
            .with("SINGLESTORE_USER", "admin")
            .with("SINGLESTORE_PASS", "one")
            .with("SINGLESTORE_PASSWORD", "two");
        let err = ConnectionSettings::from_secrets(&single_layer_conflict)
            .prefix("SINGLESTORE_")
            .build()
            .unwrap_err();
        assert!(
            matches!(
                err,
                SettingsError::ConflictingSynonyms {
                    field: "password",
                    ..
                }
            ),
            "unexpected error: {err:?}"
        );
    }
}
