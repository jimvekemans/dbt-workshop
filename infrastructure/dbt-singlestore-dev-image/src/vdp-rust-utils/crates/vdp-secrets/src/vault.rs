use std::collections::HashMap;
use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::time::Duration;

use secrecy::{ExposeSecret, SecretString};
use serde_json::{Value, json};
use ureq::Agent;
use ureq::http::Response;
use ureq::tls::{Certificate, PemItem, RootCerts, TlsConfig};

use crate::{SecretError, SecretProvider};

/// Normalizes a Vault base URL by trimming whitespace and trailing slashes, and auto-prefixing
/// `https://` when no HTTP(S) scheme is present. An empty URL stays empty; the clients refuse it.
#[must_use]
pub fn normalize_url(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
    {
        format!("https://{}", &trimmed[8..])
    } else if trimmed
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
    {
        format!("http://{}", &trimmed[7..])
    } else {
        format!("https://{trimmed}")
    }
}

const REVOKE_TIMEOUT: Duration = Duration::from_secs(3);
/// How much of an error response is read for Vault's `errors`.
const ERROR_BODY_LIMIT: u64 = 16 * 1024;
/// At most this many of Vault's `errors`, each cut to this many characters, go into an error message.
const ERRORS_SHOWN: usize = 5;
const ERROR_CHARACTERS_SHOWN: usize = 200;

/// How long a request to Vault may take: to connect, and in all (connect, send, wait, read).
///
/// The default is [`VaultTimeouts::DEFAULT_CONNECT`] and [`VaultTimeouts::DEFAULT_OVERALL`]; a Vault that accepts
/// the connection and never answers fails the request instead of blocking.
///
/// ```
/// use std::time::Duration;
/// use vdp_secrets::VaultTimeouts;
///
/// let timeouts = VaultTimeouts::default()
///     .with_connect(Duration::from_secs(2))
///     .with_overall(Duration::from_secs(5));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultTimeouts {
    connect: Duration,
    overall: Duration,
}

impl VaultTimeouts {
    /// The default time to connect.
    pub const DEFAULT_CONNECT: Duration = Duration::from_secs(10);
    /// The default time for a whole request.
    pub const DEFAULT_OVERALL: Duration = Duration::from_secs(30);

    /// The same timeouts with `timeout` to connect.
    #[must_use]
    pub const fn with_connect(mut self, timeout: Duration) -> Self {
        self.connect = timeout;
        self
    }

    /// The same timeouts with `timeout` for a whole request.
    #[must_use]
    pub const fn with_overall(mut self, timeout: Duration) -> Self {
        self.overall = timeout;
        self
    }
}

impl Default for VaultTimeouts {
    fn default() -> Self {
        Self {
            connect: Self::DEFAULT_CONNECT,
            overall: Self::DEFAULT_OVERALL,
        }
    }
}

/// Minimal client for OpenBao or `HashiCorp` Vault (the same API): `AppRole` login and KV v2 reads.
///
/// TLS is verified, against every certificate of `ca_certificate` (the Vault CA) when given (the Python client used
/// `verify=False`). The proxy comes from the standard proxy environment variables, as in CI. Every request is bounded
/// by [`VaultTimeouts`]. Plain `http://` to a host other than this machine works, with a warning.
///
/// Clients created via [`VaultClient::login_approle`] own their token and revoke it best-effort on
/// [`Drop`] (at most once; calling [`VaultClient::revoke`] explicitly also revokes once) with a
/// bounded timeout. Clients created with a pre-existing token via [`VaultClient::with_token`] never
/// revoke it.
pub struct VaultClient {
    url: String,
    agent: Agent,
    token: SecretString,
    revoke_on_drop: bool,
    revoke_timeout: Duration,
}

/// AppRole authentication inputs for [`VaultClient::login_approle`].
#[derive(Debug, Clone, Copy)]
pub struct AppRoleCredentials<'a> {
    pub url: &'a str,
    pub role_id: &'a SecretString,
    pub secret_id: &'a SecretString,
    pub ca_certificate: Option<&'a Path>,
}

/// A pre-existing token (such as `VAULT_TOKEN`) for [`VaultClient::with_token`].
#[derive(Debug, Clone, Copy)]
pub struct TokenCredentials<'a> {
    pub url: &'a str,
    pub token: &'a SecretString,
    pub ca_certificate: Option<&'a Path>,
}

/// The mount of a KV v2 secrets engine, such as `kv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KvMount<'a>(pub &'a str);

/// The path of a secret below a KV v2 mount, such as `dbt/LDV`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KvPath<'a>(pub &'a str);

impl VaultClient {
    /// Normalizes a Vault base URL using [`normalize_url`].
    #[must_use]
    pub fn normalize_url(url: &str) -> String {
        normalize_url(url)
    }

    /// Logs in with AppRole within the default [`VaultTimeouts`] and keeps the resulting token, which is revoked
    /// when the client is dropped.
    ///
    /// # Errors
    ///
    /// See [`VaultClient::login_approle_within`].
    pub fn login_approle(credentials: &AppRoleCredentials<'_>) -> Result<Self, SecretError> {
        Self::login_approle_within(credentials, VaultTimeouts::default())
    }

    /// [`VaultClient::login_approle`] with every request bounded by `timeouts`.
    ///
    /// # Errors
    ///
    /// [`SecretError::NoVaultUrl`] when the URL is empty; [`SecretError::File`] when the CA certificate file cannot be
    /// read or holds no PEM certificate; [`SecretError::Vault`] when the login request fails (unreachable, timed out,
    /// an HTTP error with Vault's `errors`) or the response carries no `auth.client_token`.
    pub fn login_approle_within(
        credentials: &AppRoleCredentials<'_>,
        timeouts: VaultTimeouts,
    ) -> Result<Self, SecretError> {
        let (url, agent) = connect(credentials.url, credentials.ca_certificate, timeouts)?;
        let login_url = format!("{url}/v1/auth/approle/login");
        let sent = agent.post(&login_url).send_json(json!({
            "role_id": credentials.role_id.expose_secret(),
            "secret_id": credentials.secret_id.expose_secret(),
        }));
        let response = read_vault_json(
            &login_url,
            sent,
            &[credentials.role_id, credentials.secret_id],
        )?;
        let token =
            response["auth"]["client_token"]
                .as_str()
                .ok_or_else(|| SecretError::Vault {
                    url: login_url.clone(),
                    detail: "response has no auth.client_token".into(),
                })?;
        tracing::info!(%url, "logged in to Vault");
        Ok(Self {
            url,
            agent,
            token: SecretString::from(token.to_owned()),
            revoke_on_drop: true,
            revoke_timeout: REVOKE_TIMEOUT,
        })
    }

    /// Creates a client using a pre-existing token, within the default [`VaultTimeouts`].
    ///
    /// Because this client did not acquire the token via login, [`VaultClient::revoke`] and
    /// [`Drop`] will never revoke it.
    ///
    /// # Errors
    ///
    /// See [`VaultClient::with_token_within`].
    pub fn with_token(credentials: &TokenCredentials<'_>) -> Result<Self, SecretError> {
        Self::with_token_within(credentials, VaultTimeouts::default())
    }

    /// [`VaultClient::with_token`] with every request bounded by `timeouts`.
    ///
    /// # Errors
    ///
    /// [`SecretError::NoVaultUrl`] when the URL is empty; [`SecretError::File`] when the CA certificate file cannot be
    /// read or holds no PEM certificate.
    pub fn with_token_within(
        credentials: &TokenCredentials<'_>,
        timeouts: VaultTimeouts,
    ) -> Result<Self, SecretError> {
        let (url, agent) = connect(credentials.url, credentials.ca_certificate, timeouts)?;
        Ok(Self {
            url,
            agent,
            token: credentials.token.clone(),
            revoke_on_drop: false,
            revoke_timeout: REVOKE_TIMEOUT,
        })
    }

    #[cfg(test)]
    const fn with_revoke_timeout(mut self, timeout: Duration) -> Self {
        self.revoke_timeout = timeout;
        self
    }

    /// Reads all values of a KV v2 secret: text as it is, numbers and booleans as their text. Objects, arrays and
    /// null are skipped with a warning naming the key.
    ///
    /// # Errors
    ///
    /// [`SecretError::Vault`] when the request fails (an HTTP error with Vault's `errors`, unreachable server, timed
    /// out) or the response has no `data.data` object.
    pub fn read_kv2(
        &self,
        mount: KvMount<'_>,
        path: KvPath<'_>,
    ) -> Result<HashMap<String, SecretString>, SecretError> {
        let url = format!(
            "{}/v1/{}/data/{}",
            self.url,
            mount.0,
            path.0.trim_matches('/')
        );
        let sent = self
            .agent
            .get(&url)
            .header("X-Vault-Token", self.token.expose_secret())
            .call();
        let response = read_vault_json(&url, sent, &[&self.token])?;
        let data = response["data"]["data"]
            .as_object()
            .ok_or_else(|| SecretError::Vault {
                url: url.clone(),
                detail: "response has no data.data object".into(),
            })?;
        Ok(data
            .iter()
            .filter_map(|(key, value)| {
                kv_text(key, value).map(|text| (key.clone(), SecretString::from(text)))
            })
            .collect())
    }

    fn revoke_if_owned(&mut self) {
        if !self.revoke_on_drop {
            return;
        }
        self.revoke_on_drop = false;
        let url = format!("{}/v1/auth/token/revoke-self", self.url);
        let sent = self
            .agent
            .post(&url)
            .header("X-Vault-Token", self.token.expose_secret())
            .config()
            .timeout_global(Some(self.revoke_timeout))
            .build()
            .send_empty();
        match sent {
            Ok(response) if response.status().is_success() => {}
            Ok(response) => {
                let status = response.status().as_u16();
                tracing::warn!(status, "could not revoke the Vault token");
            }
            Err(error) => tracing::warn!(%error, "could not revoke the Vault token"),
        }
    }

    /// Revokes a login-acquired token at most once; failures are logged only.
    pub fn revoke(mut self) {
        self.revoke_if_owned();
    }
}

impl Drop for VaultClient {
    fn drop(&mut self) {
        self.revoke_if_owned();
    }
}

impl fmt::Debug for VaultClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VaultClient")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

/// The normalized base URL and the agent for it; refuses an empty URL and warns about plain http to another host.
fn connect(
    url: &str,
    ca_certificate: Option<&Path>,
    timeouts: VaultTimeouts,
) -> Result<(String, Agent), SecretError> {
    let url = normalize_url(url);
    if url.is_empty() {
        return Err(SecretError::NoVaultUrl);
    }
    if let Some(authority) = plain_http_remote_authority(&url) {
        tracing::warn!(
            url = %format!("http://{authority}"),
            "the Vault URL uses plain http to another host: the AppRole secret id and the token travel unencrypted"
        );
    }
    Ok((url, build_agent(ca_certificate, timeouts)?))
}

/// The HTTP agent for one Vault.
///
/// - TLS against the system roots, or against every certificate in the PEM file `ca_certificate`.
/// - Every request bounded by `timeouts`.
/// - HTTP error statuses come back as responses, so that Vault's `errors` can be read.
/// - The proxy comes from the standard proxy environment variables (`ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY`, also
///   in lower case, with `NO_PROXY`), which is ureq's default behaviour, spelled out.
fn build_agent(
    ca_certificate: Option<&Path>,
    timeouts: VaultTimeouts,
) -> Result<Agent, SecretError> {
    let mut tls = TlsConfig::builder();
    if let Some(path) = ca_certificate {
        let file_error = |detail: String| SecretError::File {
            path: path.to_owned(),
            detail,
        };
        let pem = std::fs::read(path).map_err(|e| file_error(e.to_string()))?;
        let certificates = parse_ca_certificates(&pem).map_err(file_error)?;
        tls = tls.root_certs(RootCerts::new_with_certs(&certificates));
    }
    Ok(Agent::config_builder()
        .tls_config(tls.build())
        .proxy(ureq::Proxy::try_from_env())
        .timeout_connect(Some(timeouts.connect))
        .timeout_global(Some(timeouts.overall))
        .http_status_as_error(false)
        .build()
        .into())
}

/// Every certificate of a PEM bundle (other items, such as keys, are skipped).
fn parse_ca_certificates(pem: &[u8]) -> Result<Vec<Certificate<'static>>, String> {
    let mut certificates = Vec::new();
    for item in ureq::tls::parse_pem(pem) {
        if let PemItem::Certificate(certificate) =
            item.map_err(|e| format!("not valid PEM: {e}"))?
        {
            certificates.push(certificate);
        }
    }
    if certificates.is_empty() {
        return Err("holds no PEM certificate".into());
    }
    Ok(certificates)
}

/// `host[:port]` of a plain `http://` URL whose host is not this machine (`localhost`, `127.0.0.0/8`, `::1`).
fn plain_http_remote_authority(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("http://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = match host_port.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or(""),
        None => host_port.split(':').next().unwrap_or(""),
    };
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
        || host.parse::<Ipv6Addr>().is_ok_and(|ip| ip.is_loopback());
    (!loopback).then_some(host_port)
}

/// The JSON of a successful response; an HTTP error status becomes a [`SecretError::Vault`] with Vault's `errors`.
fn read_vault_json(
    url: &str,
    sent: Result<Response<ureq::Body>, ureq::Error>,
    secrets: &[&SecretString],
) -> Result<Value, SecretError> {
    let mut response = sent.map_err(|e| vault_error(url, &e))?;
    let status = response.status();
    if !status.is_success() {
        let body = response
            .body_mut()
            .with_config()
            .limit(ERROR_BODY_LIMIT)
            .read_to_string()
            .unwrap_or_default();
        return Err(SecretError::Vault {
            url: url.to_owned(),
            detail: http_error_detail(status.as_u16(), &body, secrets),
        });
    }
    response
        .body_mut()
        .read_json()
        .map_err(|e| vault_error(url, &e))
}

/// `HTTP <status>: <Vault's errors joined by "; ">`: only the strings of the body's `errors` array, at most
/// [`ERRORS_SHOWN`] of them, each cut to [`ERROR_CHARACTERS_SHOWN`] characters, with every `secrets` value redacted.
fn http_error_detail(status: u16, body: &str, secrets: &[&SecretString]) -> String {
    let body: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let reasons: Vec<String> = body["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|reason| !reason.trim().is_empty())
        .take(ERRORS_SHOWN)
        .map(|reason| bounded(&redacted(reason, secrets)))
        .collect();
    if reasons.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {}", reasons.join("; "))
    }
}

fn redacted(text: &str, secrets: &[&SecretString]) -> String {
    secrets
        .iter()
        .map(|secret| secret.expose_secret())
        .filter(|secret| !secret.is_empty())
        .fold(text.to_owned(), |text, secret| {
            text.replace(secret, "[redacted]")
        })
}

fn bounded(text: &str) -> String {
    match text.char_indices().nth(ERROR_CHARACTERS_SHOWN) {
        Some((cut, _)) => format!("{}...", &text[..cut]),
        None => text.to_owned(),
    }
}

fn vault_error(url: &str, error: &ureq::Error) -> SecretError {
    SecretError::Vault {
        url: url.to_owned(),
        detail: error.to_string(),
    }
}

/// A KV value as text: strings as they are, numbers and booleans as their text, anything else skipped with a warning.
fn kv_text(key: &str, value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => {
            tracing::warn!(
                %key,
                "the Vault KV value is not text, a number or a boolean; the key is skipped"
            );
            None
        }
    }
}

/// Secrets read once from one or more KV v2 paths; later paths do not override earlier ones.
pub struct VaultKvProvider {
    label: String,
    values: HashMap<String, SecretString>,
}

impl VaultKvProvider {
    /// Reads every path of the KV v2 `mount` through `client`; for a key present in several paths, the first path wins.
    ///
    /// # Errors
    ///
    /// [`SecretError::Vault`] when any path cannot be read (see [`VaultClient::read_kv2`]).
    pub fn load(
        client: &VaultClient,
        mount: KvMount<'_>,
        paths: &[String],
    ) -> Result<Self, SecretError> {
        let mut values = HashMap::new();
        for path in paths {
            for (key, value) in client.read_kv2(mount, KvPath(path))? {
                values.entry(key).or_insert(value);
            }
        }
        Ok(Self {
            label: format!("vault {}:{}", mount.0, paths.join(",")),
            values,
        })
    }
}

impl fmt::Debug for VaultKvProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VaultKvProvider")
            .field("label", &self.label)
            .field("keys", &self.values.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl SecretProvider for VaultKvProvider {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn get(&self, key: &str) -> Option<SecretString> {
        self.values.get(key).cloned()
    }

    fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.values.keys().cloned().collect();
        keys.sort();
        keys
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::thread;
    use std::time::{Duration, Instant};

    use tiny_http::{Response, Server, StatusCode};

    use super::*;
    use crate::test_support::capture_warnings;

    type RecordedRequests = Arc<Mutex<Vec<(String, String, Option<String>)>>>;

    struct FakeVault {
        base_url: String,
        requests: RecordedRequests,
        stop: Arc<AtomicBool>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl FakeVault {
        fn start(revoke_status: u16) -> Self {
            Self::spawn(revoke_status, false)
        }

        fn start_hanging_revoke() -> Self {
            Self::spawn(204, true)
        }

        fn spawn(revoke_status: u16, hang_revoke: bool) -> Self {
            let server = Server::http("127.0.0.1:0").unwrap();
            let base_url = format!("http://{}", server.server_addr());
            let requests: RecordedRequests = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicBool::new(false));

            let recorded = Arc::clone(&requests);
            let stop_flag = Arc::clone(&stop);
            let wait_for_stop = move || {
                while !stop_flag.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(15));
                }
            };
            let stop_flag = Arc::clone(&stop);
            let handle = thread::spawn(move || {
                while !stop_flag.load(Ordering::Acquire) {
                    let Ok(Some(mut request)) = server.recv_timeout(Duration::from_millis(15))
                    else {
                        continue;
                    };
                    let method = request.method().as_str().to_owned();
                    let url = request.url().to_owned();
                    let token = request
                        .headers()
                        .iter()
                        .find(|h| {
                            h.field
                                .as_str()
                                .as_str()
                                .eq_ignore_ascii_case("x-vault-token")
                        })
                        .map(|h| h.value.as_str().to_owned());
                    let mut body = String::new();
                    let _ = request.as_reader().read_to_string(&mut body);
                    recorded
                        .lock()
                        .unwrap()
                        .push((method.clone(), url.clone(), token));

                    let (status, body) = match (method.as_str(), url.as_str()) {
                        ("POST", "/v1/auth/approle/login") if body.contains("bad-role") => (
                            400,
                            r#"{"errors":["invalid role or secret ID"]}"#.to_owned(),
                        ),
                        // A Vault that repeats the request in its error: the ids must not reach the message.
                        ("POST", "/v1/auth/approle/login") if body.contains("echo-role") => (
                            400,
                            json!({"errors": [format!("cannot use {body}")]}).to_string(),
                        ),
                        ("POST", "/v1/auth/approle/login") => (
                            200,
                            r#"{"auth":{"client_token":"tok-secret-123"}}"#.to_owned(),
                        ),
                        ("GET", "/v1/kv-other/data/app") => {
                            (200, r#"{"data":{"data":{"DB_PASS":"pw"}}}"#.to_owned())
                        }
                        ("GET", "/v1/kv-other/data/typed") => (
                            200,
                            r#"{"data":{"data":{"TEXT":"t","SINGLESTORE_PORT":3306,"RATIO":1.5,
                                "FLAG":true,"NOTHING":null,"LIST":["l1"],"MAP":{"m":"m1"}}}}"#
                                .to_owned(),
                        ),
                        ("GET", "/v1/kv-other/data/denied") => {
                            (403, r#"{"errors":["permission denied"]}"#.to_owned())
                        }
                        ("GET", "/v1/kv-other/data/slow") => {
                            wait_for_stop();
                            (200, String::new())
                        }
                        ("POST", "/v1/auth/token/revoke-self") => {
                            if hang_revoke {
                                wait_for_stop();
                            }
                            (revoke_status, String::new())
                        }
                        _ => (404, r#"{"errors":[]}"#.to_owned()),
                    };
                    let response = Response::from_string(body).with_status_code(StatusCode(status));
                    let _ = request.respond(response);
                }
            });

            Self {
                base_url,
                requests,
                stop,
                handle: Some(handle),
            }
        }

        fn revoke_calls(&self) -> Vec<Option<String>> {
            self.requests
                .lock()
                .unwrap()
                .iter()
                .filter(|(m, u, _)| m == "POST" && u == "/v1/auth/token/revoke-self")
                .map(|(_, _, tok)| tok.clone())
                .collect()
        }

        fn request_count(&self) -> usize {
            self.requests.lock().unwrap().len()
        }

        fn token_client(&self, token: &SecretString) -> VaultClient {
            VaultClient::with_token(&TokenCredentials {
                url: &self.base_url,
                token,
                ca_certificate: None,
            })
            .unwrap()
        }
    }

    impl Drop for FakeVault {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn secret(value: &str) -> SecretString {
        SecretString::from(value.to_owned())
    }

    #[test]
    fn normalize_url_table() {
        let cases = [
            ("vault.example.com:8200", "https://vault.example.com:8200"),
            ("vault.example.com:8200/", "https://vault.example.com:8200"),
            (
                "https://vault.example.com:8200///",
                "https://vault.example.com:8200",
            ),
            ("http://127.0.0.1:8200/", "http://127.0.0.1:8200"),
            ("  http://localhost:8200/  ", "http://localhost:8200"),
            ("HTTPS://h", "https://h"),
            ("Http://h:8200/", "http://h:8200"),
            ("  h:8200/  ", "https://h:8200"),
            ("", ""),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_url(input), expected, "input: {input:?}");
            assert_eq!(
                VaultClient::normalize_url(input),
                expected,
                "input: {input:?}"
            );
        }
    }

    #[test]
    fn empty_url_is_refused_before_any_request() {
        let role = secret("role");
        let token = secret("tok");
        for url in ["", "  ", "/"] {
            let login = VaultClient::login_approle(&AppRoleCredentials {
                url,
                role_id: &role,
                secret_id: &role,
                ca_certificate: None,
            });
            assert!(matches!(login, Err(SecretError::NoVaultUrl)), "{url:?}");
            let with_token = VaultClient::with_token(&TokenCredentials {
                url,
                token: &token,
                ca_certificate: None,
            });
            assert!(
                matches!(with_token, Err(SecretError::NoVaultUrl)),
                "{url:?}"
            );
        }
        assert_eq!(
            SecretError::NoVaultUrl.to_string(),
            "the Vault URL is empty"
        );
    }

    #[test]
    fn plain_http_to_another_host_is_detected_table() {
        let cases = [
            (
                "http://vault.example.com:8200",
                Some("vault.example.com:8200"),
            ),
            ("http://vault.example.com/x?y", Some("vault.example.com")),
            (
                "http://user:pw@vault.example.com/x",
                Some("vault.example.com"),
            ),
            ("http://128.0.0.1", Some("128.0.0.1")),
            ("http://[2001:db8::1]:8200", Some("[2001:db8::1]:8200")),
            ("http://localhost:8200", None),
            ("http://LOCALHOST", None),
            ("http://127.0.0.1:8200", None),
            ("http://127.8.9.1", None),
            ("http://[::1]:8200", None),
            ("https://vault.example.com", None),
        ];
        for (url, expected) in cases {
            assert_eq!(plain_http_remote_authority(url), expected, "url: {url:?}");
        }
    }

    #[test]
    fn plain_http_to_another_host_warns_once_and_still_works() {
        let token = secret("tok");
        let (client, warnings) = capture_warnings(|| {
            VaultClient::with_token(&TokenCredentials {
                url: "http://192.0.2.1:8200/",
                token: &token,
                ca_certificate: None,
            })
        });
        assert!(client.is_ok());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].contains("http://192.0.2.1:8200"),
            "{warnings:?}"
        );

        let (_, warnings) = capture_warnings(|| {
            VaultClient::with_token(&TokenCredentials {
                url: "https://192.0.2.1:8200/",
                token: &token,
                ca_certificate: None,
            })
        });
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn agent_has_default_timeouts_and_returns_http_errors_as_responses() {
        let agent = build_agent(None, VaultTimeouts::default()).unwrap();
        let timeouts = agent.config().timeouts();
        assert_eq!(timeouts.connect, Some(VaultTimeouts::DEFAULT_CONNECT));
        assert_eq!(timeouts.global, Some(VaultTimeouts::DEFAULT_OVERALL));
        assert!(!agent.config().http_status_as_error());

        let custom = VaultTimeouts::default()
            .with_connect(Duration::from_secs(1))
            .with_overall(Duration::from_secs(2));
        let timeouts = build_agent(None, custom).unwrap().config().timeouts();
        assert_eq!(timeouts.connect, Some(Duration::from_secs(1)));
        assert_eq!(timeouts.global, Some(Duration::from_secs(2)));
    }

    #[test]
    fn unanswered_kv_read_fails_within_the_overall_timeout() {
        let vault = FakeVault::start(204);
        let token = secret("tok");
        let client = VaultClient::with_token_within(
            &TokenCredentials {
                url: &vault.base_url,
                token: &token,
                ca_certificate: None,
            },
            VaultTimeouts::default().with_overall(Duration::from_millis(300)),
        )
        .unwrap();
        let (tx, rx) = mpsc::channel();
        let reader = thread::spawn(move || {
            let started = Instant::now();
            let result = client.read_kv2(KvMount("kv-other"), KvPath("slow"));
            let _ = tx.send((
                started.elapsed(),
                result.map(|_| ()).map_err(|e| e.to_string()),
            ));
        });
        let (elapsed, result) = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the KV read hung past its timeout");
        reader.join().unwrap();
        assert!(elapsed < Duration::from_secs(3), "took {elapsed:?}");
        let error = result.unwrap_err();
        assert!(error.contains("/v1/kv-other/data/slow"), "{error}");
        assert!(error.contains("timeout"), "{error}");
    }

    #[test]
    fn every_certificate_of_a_pem_bundle_is_trusted() {
        let certificate = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
        let key = "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n";
        let bundle = format!("root\n{certificate}{key}intermediate\n{certificate}");
        assert_eq!(parse_ca_certificates(bundle.as_bytes()).unwrap().len(), 2);
        assert_eq!(
            parse_ca_certificates(key.as_bytes()).unwrap_err(),
            "holds no PEM certificate"
        );
        assert_eq!(
            parse_ca_certificates(b"").unwrap_err(),
            "holds no PEM certificate"
        );

        let dir = tempfile::tempdir().unwrap();
        let bundle_path = dir.path().join("root_intermediate.cert");
        std::fs::write(&bundle_path, &bundle).unwrap();
        assert!(build_agent(Some(&bundle_path), VaultTimeouts::default()).is_ok());
        let empty_path = dir.path().join("empty.cert");
        std::fs::write(&empty_path, "").unwrap();
        let error = build_agent(Some(&empty_path), VaultTimeouts::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains(&empty_path.display().to_string()), "{error}");
        assert!(error.contains("holds no PEM certificate"), "{error}");
        let missing = build_agent(
            Some(&dir.path().join("absent.cert")),
            VaultTimeouts::default(),
        )
        .unwrap_err();
        assert!(matches!(missing, SecretError::File { .. }), "{missing}");
    }

    #[test]
    fn kv_numbers_and_booleans_become_text_and_other_values_warn_by_key() {
        let vault = FakeVault::start(204);
        let token = secret("tok");
        let client = vault.token_client(&token);
        let (values, warnings) = capture_warnings(|| {
            client
                .read_kv2(KvMount("kv-other"), KvPath("/typed/"))
                .unwrap()
        });
        let mut texts: Vec<(String, String)> = values
            .into_iter()
            .map(|(k, v)| (k, v.expose_secret().to_owned()))
            .collect();
        texts.sort();
        assert_eq!(
            texts,
            [
                ("FLAG".into(), "true".into()),
                ("RATIO".into(), "1.5".into()),
                ("SINGLESTORE_PORT".into(), "3306".into()),
                ("TEXT".into(), "t".into()),
            ]
        );
        assert_eq!(warnings.len(), 3, "{warnings:?}");
        for key in ["LIST", "MAP", "NOTHING"] {
            assert!(
                warnings.iter().any(|w| w.contains(key)),
                "{key}: {warnings:?}"
            );
        }
        assert!(
            !warnings
                .iter()
                .any(|w| w.contains("l1") || w.contains("m1")),
            "value leaked: {warnings:?}"
        );
    }

    #[test]
    fn http_errors_carry_vaults_reason_but_no_secret() {
        let vault = FakeVault::start(204);
        let token = secret("tok-for-kv");
        let error = vault
            .token_client(&token)
            .read_kv2(KvMount("kv-other"), KvPath("denied"))
            .unwrap_err()
            .to_string();
        assert!(error.ends_with("HTTP 403: permission denied"), "{error}");
        assert!(!error.contains("tok-for-kv"), "{error}");

        let login = |role: &str| {
            let role = secret(role);
            let secret_id = secret("s3cret-id-value");
            VaultClient::login_approle(&AppRoleCredentials {
                url: &vault.base_url,
                role_id: &role,
                secret_id: &secret_id,
                ca_certificate: None,
            })
            .unwrap_err()
            .to_string()
        };
        let error = login("bad-role");
        assert!(error.contains("/v1/auth/approle/login"), "{error}");
        assert!(
            error.ends_with("HTTP 400: invalid role or secret ID"),
            "{error}"
        );
        let error = login("echo-role");
        assert!(error.contains("HTTP 400: cannot use"), "{error}");
        assert!(error.contains("[redacted]"), "{error}");
        assert!(!error.contains("echo-role"), "{error}");
        assert!(!error.contains("s3cret-id-value"), "{error}");
    }

    #[test]
    fn http_error_detail_table() {
        let token = secret("tok-123");
        let long = "x".repeat(500);
        let many = json!({"errors": ["1", "2", "3", "4", "5", "6"]}).to_string();
        let long_body = json!({"errors": [long]}).to_string();
        let cases: [(u16, &str, String); 7] = [
            (400, r#"{"errors":["a","b"]}"#, "HTTP 400: a; b".into()),
            (404, r#"{"errors":[]}"#, "HTTP 404".into()),
            (502, "<html>bad gateway</html>", "HTTP 502".into()),
            (
                500,
                r#"{"errors":[1, null, " ", "real"]}"#,
                "HTTP 500: real".into(),
            ),
            (
                403,
                r#"{"errors":["token tok-123 is bad"]}"#,
                "HTTP 403: token [redacted] is bad".into(),
            ),
            (400, &many, "HTTP 400: 1; 2; 3; 4; 5".into()),
            (
                400,
                &long_body,
                format!("HTTP 400: {}...", "x".repeat(ERROR_CHARACTERS_SHOWN)),
            ),
        ];
        for (status, body, expected) in cases {
            assert_eq!(
                http_error_detail(status, body, &[&token]),
                expected,
                "{body}"
            );
        }
    }

    #[test]
    fn kv_provider_reads_paths_below_a_mount() {
        let vault = FakeVault::start(204);
        let token = secret("tok");
        let client = vault.token_client(&token);
        let provider = VaultKvProvider::load(
            &client,
            KvMount("kv-other"),
            &["app".into(), "typed".into()],
        )
        .unwrap();
        assert_eq!(provider.name(), "vault kv-other:app,typed");
        assert_eq!(provider.get("DB_PASS").unwrap().expose_secret(), "pw");
        assert_eq!(
            provider.get("SINGLESTORE_PORT").unwrap().expose_secret(),
            "3306"
        );
        assert_eq!(vault.request_count(), 2);
    }

    #[test]
    fn login_and_drop_revokes_token_once() {
        let vault = FakeVault::start(204);
        let role = secret("role");
        let secret_id = secret("secret");
        {
            let base_url = format!("{}/", vault.base_url);
            let client = VaultClient::login_approle(&AppRoleCredentials {
                url: &base_url,
                role_id: &role,
                secret_id: &secret_id,
                ca_certificate: None,
            })
            .unwrap();
            let kv = client.read_kv2(KvMount("kv-other"), KvPath("app")).unwrap();
            assert_eq!(kv["DB_PASS"].expose_secret(), "pw");
        }
        assert_eq!(vault.revoke_calls(), vec![Some("tok-secret-123".into())]);
    }

    #[test]
    fn explicit_revoke_then_drop_revokes_token_only_once() {
        let vault = FakeVault::start(204);
        let role = secret("role");
        let secret_id = secret("secret");
        let client = VaultClient::login_approle(&AppRoleCredentials {
            url: &vault.base_url,
            role_id: &role,
            secret_id: &secret_id,
            ca_certificate: None,
        })
        .unwrap();
        client.revoke();
        assert_eq!(vault.revoke_calls(), vec![Some("tok-secret-123".into())]);
    }

    #[test]
    fn external_token_is_never_revoked_on_drop_or_explicit_revoke() {
        let vault = FakeVault::start(204);
        let tok = secret("external-token-xyz");
        {
            let client = vault.token_client(&tok);
            let kv = client.read_kv2(KvMount("kv-other"), KvPath("app")).unwrap();
            assert_eq!(kv["DB_PASS"].expose_secret(), "pw");
        }
        let client = vault.token_client(&tok);
        client.revoke();
        assert!(
            vault.revoke_calls().is_empty(),
            "external token must never be revoked: {:?}",
            vault.revoke_calls()
        );
    }

    #[test]
    fn revoke_500_logs_one_warning_without_token_and_does_not_panic() {
        let vault = FakeVault::start(500);
        let role = secret("role");
        let secret_id = secret("secret");
        let ((), captured) = capture_warnings(|| {
            let client = VaultClient::login_approle(&AppRoleCredentials {
                url: &vault.base_url,
                role_id: &role,
                secret_id: &secret_id,
                ca_certificate: None,
            })
            .unwrap();
            drop(client);
        });

        assert_eq!(vault.revoke_calls(), vec![Some("tok-secret-123".into())]);
        assert_eq!(captured.len(), 1, "expected 1 warning, got: {captured:?}");
        assert!(
            captured[0].contains("could not revoke the Vault token"),
            "unexpected warning: {}",
            captured[0]
        );
        assert!(
            !captured[0].contains("tok-secret-123"),
            "token leaked in warning: {}",
            captured[0]
        );
    }

    #[test]
    fn unanswered_revoke_times_out_within_bound_and_logs_one_warning() {
        assert!(REVOKE_TIMEOUT <= Duration::from_secs(5));
        let vault = FakeVault::start_hanging_revoke();
        let role = secret("role");
        let secret_id = secret("secret");
        let client = VaultClient::login_approle(&AppRoleCredentials {
            url: &vault.base_url,
            role_id: &role,
            secret_id: &secret_id,
            ca_certificate: None,
        })
        .unwrap()
        .with_revoke_timeout(Duration::from_millis(200));

        let (tx, rx) = mpsc::channel();
        let drop_handle = thread::spawn(move || {
            let started = Instant::now();
            let ((), captured) = capture_warnings(move || drop(client));
            let _ = tx.send((started.elapsed(), captured));
        });

        let (elapsed, captured) = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("revoke on Drop hung past timeout bound");
        drop_handle.join().unwrap();
        assert!(
            elapsed < Duration::from_secs(2),
            "revoke drop took too long: {elapsed:?}"
        );
        assert_eq!(vault.revoke_calls(), vec![Some("tok-secret-123".into())]);
        assert_eq!(captured.len(), 1, "expected 1 warning, got: {captured:?}");
        assert!(
            captured[0].contains("could not revoke the Vault token"),
            "unexpected warning: {}",
            captured[0]
        );
        assert!(
            !captured[0].contains("tok-secret-123"),
            "token leaked in warning: {}",
            captured[0]
        );
    }
}
