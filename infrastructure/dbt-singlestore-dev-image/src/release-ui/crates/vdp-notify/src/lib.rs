//! Release announcements.
//!
//! A building block of the release flow and the release hub: it renders the VDP release announcement and sends it.
//!
//! # Responsibilities
//!
//! - [`Announcement`] renders the announcement of a VDP release (subject, HTML, plain text): the release once, and a
//!   section per technology ([`AnnouncementSection`], [`Technology`]). Only dbt has a section for now: the tickets an
//!   analysis and its selection include and exclude.
//! - [`Mailer`] sends it; [`SmtpMailer`] uses lettre with the `[notify]` settings and the SMTP account from the vdp
//!   secrets.
//! - Without an account it reports [`Delivery::PreviewOnly`] instead of failing, as the Python UI did.
//! - [`Mailer::verify`] tries the account on the mail server without sending anything ([`Verification`]): a password
//!   that is present is not yet one the server accepts.
//!
//! # Example
//!
//! ```
//! use vdp_notify::{
//!     Announcement, AnnouncementInput, AnnouncementRow, AnnouncementSection, Delivery, Mailer, NotifySettings,
//!     SmtpMailer, Technology,
//! };
//! use vdp_secrets::MapProvider;
//!
//! let row = AnnouncementRow { id: "INTEL-1".into(), summary: "Add orders".into(), ..AnnouncementRow::default() };
//! let dbt = AnnouncementSection {
//!     technology: Technology::Dbt,
//!     title: "dbt".into(),
//!     branch: "release/2026_DROP05".into(),
//!     included: vec![row],
//!     excluded: Vec::new(),
//! };
//! let announcement = Announcement::render(AnnouncementInput { release: "2026_DROP05", sections: vec![dbt] });
//! assert_eq!(announcement.subject, "🚀 VDP Release Announcement: 2026_DROP05");
//!
//! // No SMTP account in the secrets: the announcement is only previewed.
//! let mailer = SmtpMailer::new(NotifySettings::default(), &MapProvider::new("none"));
//! let delivery = mailer.send(&announcement, &["team@example.com".to_owned()])?;
//! assert!(matches!(delivery, Delivery::PreviewOnly { .. }));
//! # Ok::<(), vdp_notify::NotifyError>(())
//! ```

mod announcement;
mod mail;
mod settings;

pub use announcement::{
    Announcement, AnnouncementInput, AnnouncementRow, AnnouncementSection, Technology,
};
pub use mail::{Delivery, Mailer, NotifyError, SmtpMailer, Verification};
pub use settings::{NotifySettings, SmtpSecurity};
