use std::fmt;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use vdp_secrets::{ExposeSecret, SecretString};

use crate::SshError;

/// Where and how to connect. Host keys are always checked strictly; `known_hosts` overrides the user's file.
#[derive(Clone)]
pub struct SshEndpoint {
    pub user: String,
    pub host: String,
    pub port: u16,
    pub identity_file: Option<PathBuf>,
    /// Private key (PEM) materialized into a temporary `0600` file only while invoking `ssh`/`sftp`.
    pub private_key: Option<SecretString>,
    pub known_hosts: Option<PathBuf>,
}

impl fmt::Debug for SshEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SshEndpoint")
            .field("user", &self.user)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("identity_file", &self.identity_file)
            .field(
                "private_key",
                &self.private_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("known_hosts", &self.known_hosts)
            .finish()
    }
}

impl SshEndpoint {
    /// Checks that `user` and `host` are non-empty, free of whitespace/control characters, and do
    /// not begin with `-` (so OpenSSH never interprets them as options).
    ///
    /// # Errors
    ///
    /// [`SshError::InvalidEndpoint`] when `user` or `host` is invalid.
    pub fn validate(&self) -> Result<(), SshError> {
        let valid_field = |value: &str, name: &str| -> Result<(), SshError> {
            let trimmed = value.trim();
            if trimmed.is_empty() || trimmed != value {
                return Err(SshError::InvalidEndpoint(format!(
                    "{name} `{value}` must be non-empty without surrounding whitespace"
                )));
            }
            if value.starts_with('-') {
                return Err(SshError::InvalidEndpoint(format!(
                    "{name} `{value}` must not start with '-'"
                )));
            }
            if value.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return Err(SshError::InvalidEndpoint(format!(
                    "{name} `{value}` must not contain whitespace or control characters"
                )));
            }
            Ok(())
        };
        valid_field(&self.user, "user")?;
        valid_field(&self.host, "host")?;
        Ok(())
    }

    /// The `user@host` form `ssh` and `sftp` take as destination.
    pub fn destination(&self) -> String {
        format!("{}@{}", self.user, self.host)
    }

    /// Base options shared by `ssh` and `sftp` before ephemeral key materialization.
    pub(crate) fn base_options(&self) -> Vec<String> {
        let mut options = vec![
            "-o".into(),
            "BatchMode=yes".into(),
            "-o".into(),
            "StrictHostKeyChecking=yes".into(),
            "-o".into(),
            "ConnectTimeout=30".into(),
            "-o".into(),
            "ServerAliveInterval=15".into(),
            "-o".into(),
            "ServerAliveCountMax=3".into(),
        ];
        if let Some(identity) = &self.identity_file {
            options.extend(["-i".into(), identity.display().to_string()]);
            options.extend(["-o".into(), "IdentitiesOnly=yes".into()]);
        }
        if let Some(known_hosts) = &self.known_hosts {
            options.extend([
                "-o".into(),
                format!("UserKnownHostsFile={}", known_hosts.display()),
            ]);
        }
        options
    }

    /// Validates the endpoint and materializes any in-memory `private_key` into a mode-`0600`
    /// temporary file held only for the lifetime of the returned guard.
    pub(crate) fn command_options(
        &self,
    ) -> Result<(Vec<String>, Option<tempfile::NamedTempFile>), SshError> {
        self.validate()?;
        let mut options = self.base_options();
        let mut key_file = None;
        if let Some(key) = &self.private_key {
            let key_error = |source| SshError::Io {
                path: std::env::temp_dir(),
                source,
            };
            let mut file = tempfile::NamedTempFile::new().map_err(key_error)?;
            file.as_file()
                .set_permissions(std::fs::Permissions::from_mode(0o600))
                .map_err(key_error)?;
            let mut pem = key.expose_secret().trim().to_owned();
            pem.push('\n');
            file.write_all(pem.as_bytes()).map_err(key_error)?;
            if self.identity_file.is_none() {
                options.extend(["-i".into(), file.path().display().to_string()]);
                options.extend(["-o".into(), "IdentitiesOnly=yes".into()]);
            }
            key_file = Some(file);
        }
        Ok((options, key_file))
    }
}
