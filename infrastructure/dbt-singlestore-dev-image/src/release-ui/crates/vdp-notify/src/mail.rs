//! Sending announcements.

use std::fmt::Debug;
use std::time::Duration;

use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Message, SmtpTransport, Transport};
use serde::{Deserialize, Serialize};
use vdp_secrets::{ExposeSecret, SecretProvider};

use crate::announcement::Announcement;
use crate::settings::{NotifySettings, SmtpSecurity};

/// Why an announcement could not be sent.
#[derive(Debug, thiserror::Error)]
pub enum NotifyError {
    #[error("no recipients")]
    NoRecipients,
    #[error("invalid address '{0}': {1}")]
    Address(String, String),
    #[error("could not build the message: {0}")]
    Message(String),
    #[error("SMTP: {0}")]
    Smtp(String),
}

/// What happened to an announcement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Delivery {
    Sent {
        recipients: Vec<String>,
    },
    /// SMTP is not configured: nothing was sent (the caller shows the preview).
    PreviewOnly {
        reason: String,
    },
}

/// What a server said when credentials were tried on it (an SMTP login, a Jira API call): the status of a token or
/// password, as opposed to its mere presence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verification {
    /// The server accepted them.
    Accepted,
    /// The server answered and refused them (wrong, expired or revoked); the text says what it said.
    Refused(String),
    /// The server could not be asked (unreachable, a timeout, an answer that says nothing about the credentials).
    Unreachable(String),
    /// Nothing was tried: there are no credentials to check, or this implementation cannot check.
    Unchecked,
}

/// Sends announcements.
pub trait Mailer: Send + Sync + Debug {
    /// Whether [`Mailer::send`] can deliver, and if not, why.
    ///
    /// # Errors
    ///
    /// The reason as text when the mailer cannot deliver (for example, no SMTP host configured).
    fn readiness(&self) -> Result<(), String>;

    /// Tries the account on the mail server without sending anything. The default cannot check.
    fn verify(&self) -> Verification {
        Verification::Unchecked
    }

    /// Sends `announcement` to `recipients`.
    ///
    /// # Errors
    ///
    /// [`NotifyError::NoRecipients`] when `recipients` is empty; [`NotifyError::Address`] when an address is invalid;
    /// [`NotifyError::Message`] when the message cannot be built; [`NotifyError::Smtp`] when the SMTP server refuses or
    /// cannot be reached. A mailer without an SMTP account does not fail but returns [`Delivery::PreviewOnly`].
    fn send(
        &self,
        announcement: &Announcement,
        recipients: &[String],
    ) -> Result<Delivery, NotifyError>;
}

/// SMTP through lettre (synchronous, rustls).
pub struct SmtpMailer {
    settings: NotifySettings,
    credentials: Option<(String, String)>,
    from: Option<String>,
}

impl Debug for SmtpMailer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpMailer")
            .field("host", &self.settings.smtp_host)
            .field("port", &self.settings.smtp_port)
            .field("security", &self.settings.security)
            .field("credentials", &self.credentials.as_ref().map(|_| "<set>"))
            .field("from", &self.from)
            .finish()
    }
}

impl SmtpMailer {
    /// Reads the account and sender from the secrets named in the settings.
    pub fn new(settings: NotifySettings, secrets: &dyn SecretProvider) -> Self {
        let get = |key: &str| {
            secrets
                .get(key)
                .map(|v| v.expose_secret().trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let credentials = get(&settings.user_secret).zip(get(&settings.password_secret));
        let from = Some(settings.from.trim().to_owned())
            .filter(|f| !f.is_empty())
            .or_else(|| get(&settings.from_secret))
            .or_else(|| credentials.as_ref().map(|(user, _)| user.clone()));
        Self {
            settings,
            credentials,
            from,
        }
    }

    fn transport(&self) -> Result<SmtpTransport, NotifyError> {
        let host = &self.settings.smtp_host;
        let smtp = |e: lettre::transport::smtp::Error| NotifyError::Smtp(e.to_string());
        let mut builder = match self.settings.security {
            SmtpSecurity::Starttls => SmtpTransport::starttls_relay(host).map_err(smtp)?,
            SmtpSecurity::Tls => SmtpTransport::relay(host).map_err(smtp)?,
            SmtpSecurity::None => SmtpTransport::builder_dangerous(host),
        }
        .port(self.settings.smtp_port)
        .timeout(Some(Duration::from_secs(self.settings.timeout_secs)));
        if let Some((user, password)) = &self.credentials {
            builder = builder.credentials(Credentials::new(user.clone(), password.clone()));
        }
        Ok(builder.build())
    }
}

fn mailbox(address: &str) -> Result<Mailbox, NotifyError> {
    address
        .trim()
        .parse()
        .map_err(|e: lettre::address::AddressError| {
            NotifyError::Address(address.to_owned(), e.to_string())
        })
}

impl Mailer for SmtpMailer {
    fn readiness(&self) -> Result<(), String> {
        if self.settings.smtp_host.trim().is_empty() {
            return Err("[notify].smtp_host is empty".into());
        }
        if self.settings.security != SmtpSecurity::None && self.credentials.is_none() {
            return Err(format!(
                "SMTP credentials not configured ({} / {})",
                self.settings.user_secret, self.settings.password_secret
            ));
        }
        if self.from.is_none() {
            return Err(format!(
                "no sender: set [notify].from or {}",
                self.settings.from_secret
            ));
        }
        Ok(())
    }

    /// Connects, upgrades the connection as configured and logs in (lettre does all three for a connection test),
    /// then says `NOOP` and leaves. A permanent SMTP answer (5xx, for example `535` for a wrong password) is a
    /// refusal; everything else that goes wrong says nothing about the account.
    fn verify(&self) -> Verification {
        if self.readiness().is_err() {
            return Verification::Unchecked;
        }
        let server = format!("{}:{}", self.settings.smtp_host, self.settings.smtp_port);
        let transport = match self.transport() {
            Ok(transport) => transport,
            Err(e) => return Verification::Unreachable(format!("{server}: {e}")),
        };
        match transport.test_connection() {
            Ok(true) => Verification::Accepted,
            Ok(false) => Verification::Unreachable(format!("{server} did not answer")),
            Err(e) if e.is_permanent() => {
                Verification::Refused(format!("{server} refused the login: {e}"))
            }
            Err(e) => Verification::Unreachable(format!("{server}: {e}")),
        }
    }

    fn send(
        &self,
        announcement: &Announcement,
        recipients: &[String],
    ) -> Result<Delivery, NotifyError> {
        let recipients: Vec<String> = recipients
            .iter()
            .map(|r| r.trim().to_owned())
            .filter(|r| !r.is_empty())
            .collect();
        if recipients.is_empty() {
            return Err(NotifyError::NoRecipients);
        }
        if let Err(reason) = self.readiness() {
            tracing::info!(%reason, "SMTP not configured; preview only");
            return Ok(Delivery::PreviewOnly { reason });
        }
        let from = self.from.as_deref().unwrap_or_default();
        let mut builder = Message::builder()
            .from(mailbox(from)?)
            .subject(&announcement.subject);
        for recipient in &recipients {
            builder = builder.to(mailbox(recipient)?);
        }
        let message = builder
            .multipart(MultiPart::alternative_plain_html(
                announcement.text.clone(),
                announcement.html.clone(),
            ))
            .map_err(|e| NotifyError::Message(e.to_string()))?;
        self.transport()?
            .send(&message)
            .map_err(|e| NotifyError::Smtp(e.to_string()))?;
        tracing::info!(count = recipients.len(), "announcement sent");
        Ok(Delivery::Sent { recipients })
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use vdp_secrets::MapProvider;

    use super::*;

    /// An SMTP server for one connection that accepts or refuses the login; returns its port.
    fn smtp_server(accept_login: bool) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut stream = stream;
            let mut say = |text: &str| stream.write_all(text.as_bytes()).is_ok();
            say("220 test ESMTP\r\n");
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                let command = line.trim_end().to_uppercase();
                let more = if command.starts_with("EHLO") {
                    say("250-test\r\n250 AUTH PLAIN\r\n")
                } else if command.starts_with("AUTH") {
                    say(if accept_login {
                        "235 2.7.0 accepted\r\n"
                    } else {
                        "535 5.7.8 username and password not accepted\r\n"
                    })
                } else if command.starts_with("QUIT") {
                    say("221 bye\r\n");
                    false
                } else {
                    say("250 ok\r\n")
                };
                if !more {
                    break;
                }
                line.clear();
            }
        });
        port
    }

    fn mailer(port: u16, with_account: bool) -> SmtpMailer {
        let settings = NotifySettings {
            smtp_host: "127.0.0.1".into(),
            smtp_port: port,
            security: SmtpSecurity::None,
            from: "person1@example.com".into(),
            timeout_secs: 5,
            ..NotifySettings::default()
        };
        let mut secrets = MapProvider::new("test");
        if with_account {
            secrets.insert("SMTP_USER", "person1@example.com");
            secrets.insert("SMTP_PASSWORD", "s3cret");
        }
        SmtpMailer::new(settings, &secrets)
    }

    #[test]
    fn verifying_logs_in_and_tells_a_refused_password_from_an_unreachable_server() {
        assert_eq!(
            mailer(smtp_server(true), true).verify(),
            Verification::Accepted
        );

        let refused = mailer(smtp_server(false), true).verify();
        assert!(
            matches!(&refused, Verification::Refused(why) if why.contains("refused the login") && !why.contains("s3cret")),
            "{refused:?}"
        );

        // Nobody listens there: that says nothing about the password.
        let closed = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let unreachable = mailer(closed, true).verify();
        assert!(
            matches!(unreachable, Verification::Unreachable(_)),
            "{unreachable:?}"
        );
    }

    #[test]
    fn a_mailer_that_is_not_ready_has_nothing_to_verify() {
        let settings = NotifySettings::default();
        let without_account = SmtpMailer::new(settings, &MapProvider::new("none"));
        assert!(without_account.readiness().is_err());
        assert_eq!(without_account.verify(), Verification::Unchecked);
    }
}
