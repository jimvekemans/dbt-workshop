//! The VDP release announcement: one mail per release, with a section per technology.
//!
//! A VDP release spans several technologies, each released from its own repository. The announcement names the
//! release once and gives every technology a section of its own ([`AnnouncementSection`], [`Technology`]). For now
//! only dbt has a section: the tickets a release analysis includes and excludes, as the ticket tables of the Python
//! `ReleaseEmailBuilder` (`email_service.py`) showed them. Further technologies add a [`Technology`], a constructor
//! like [`AnnouncementSection::dbt`] and their own body in `section_html` and `section_text`.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use vdp_release::{Analysis, AnalysisKind, TicketEntry};

/// One ticket line of the overview.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AnnouncementRow {
    /// `INTEL-1234` or `hotfix/<slug>`.
    pub id: String,
    /// The Jira page; empty for hotfix/bugfix branches.
    pub url: String,
    /// The Jira summary, else the subject of its latest merge.
    pub summary: String,
    /// The fix versions, comma-separated.
    pub fix_version: String,
    pub status: String,
    /// Author of its latest merge.
    pub committed_by: String,
    pub reporter: String,
}

impl AnnouncementRow {
    /// Builds a row from one ticket entry.
    pub fn from_ticket(ticket: &TicketEntry) -> Self {
        let latest = ticket.merges.last().or(ticket.reverted_on_compare.as_ref());
        let subject = latest.map(|c| c.subject.clone()).unwrap_or_default();
        let jira = ticket.jira.as_ref();
        Self {
            id: ticket.id.clone(),
            url: jira.map(|j| j.url.clone()).unwrap_or_default(),
            summary: jira
                .map(|j| j.summary.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| readable_subject(&subject)),
            fix_version: jira.map(|j| j.fix_versions.join(", ")).unwrap_or_default(),
            status: jira.map(|j| j.status.clone()).unwrap_or_default(),
            committed_by: latest.map(|c| c.author.clone()).unwrap_or_default(),
            reporter: jira.and_then(|j| j.reporter.clone()).unwrap_or_default(),
        }
    }
}

/// A merge subject without its git wrappers, for the fallback summary: strips any number of leading
/// `Revert "…"` / `Reapply "…"` wrappers, then a leading `Merge branch '…' into '…'` with the `: ` after it.
/// Returns the whole subject when nothing readable is left.
fn readable_subject(subject: &str) -> String {
    let mut text = subject.trim();
    while let Some(inner) = ["Revert \"", "Reapply \""]
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))
        .and_then(|rest| rest.strip_suffix('"'))
    {
        text = inner.trim();
    }
    let title = text
        .strip_prefix("Merge branch '")
        .and_then(|rest| rest.split_once("' into '"))
        .and_then(|(_, rest)| rest.split_once('\''))
        .map_or(text, |(_, after)| after.strip_prefix(':').unwrap_or(after))
        .trim();
    if title.is_empty() {
        subject.to_owned()
    } else {
        title.to_owned()
    }
}

/// A technology with a section of its own in the announcement. Only dbt for now: the others follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Technology {
    Dbt,
}

impl Technology {
    /// The name the announcement shows.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dbt => "dbt",
        }
    }
}

/// What one technology brings to the release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AnnouncementSection {
    pub technology: Technology,
    /// The section's heading (the technology's name).
    pub title: String,
    /// The release branch in this technology's repository.
    pub branch: String,
    pub included: Vec<AnnouncementRow>,
    pub excluded: Vec<AnnouncementRow>,
}

impl AnnouncementSection {
    /// The dbt section of an analysis with a selection: for a release the selection is what gets reverted (so
    /// excluded), for a patch what gets added (so included). Only selectable tickets are listed: a release lists
    /// the tickets merged since the merge-base, a patch the ones the release branch lacks.
    pub fn dbt(analysis: &Analysis, selection: &BTreeSet<String>, branch: &str) -> Self {
        let mut included = Vec::new();
        let mut excluded = Vec::new();
        for ticket in analysis.tickets.iter().filter(|t| t.selectable) {
            let selected = selection.contains(&ticket.id);
            let goes_in = match analysis.request.kind {
                AnalysisKind::Release => !selected,
                AnalysisKind::Patch => selected,
            };
            let row = AnnouncementRow::from_ticket(ticket);
            if goes_in {
                included.push(row);
            } else {
                excluded.push(row);
            }
        }
        Self {
            technology: Technology::Dbt,
            title: Technology::Dbt.label().to_owned(),
            branch: branch.to_owned(),
            included,
            excluded,
        }
    }

    /// The tickets of the section, included and excluded.
    pub fn total(&self) -> usize {
        self.included.len() + self.excluded.len()
    }
}

/// A rendered announcement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Announcement {
    pub subject: String,
    pub html: String,
    pub text: String,
    /// The release announced (the DROP, `2026_DROP25`).
    pub release: String,
    /// One section per technology, in the order of the mail.
    pub sections: Vec<AnnouncementSection>,
}

/// Inputs for [`Announcement::render`].
#[derive(Debug, Clone)]
pub struct AnnouncementInput<'a> {
    /// The release announced (the DROP).
    pub release: &'a str,
    pub sections: Vec<AnnouncementSection>,
}

impl Announcement {
    /// The announcement of the release a dbt analysis is for, with that analysis and its selection as the dbt
    /// section ([`AnnouncementSection::dbt`]): the one section there is for now.
    pub fn for_analysis(analysis: &Analysis, selection: &BTreeSet<String>, branch: &str) -> Self {
        Self::render(AnnouncementInput {
            release: &analysis.request.fix_version,
            sections: vec![AnnouncementSection::dbt(analysis, selection, branch)],
        })
    }

    /// Renders the subject, HTML and plain text for `input`.
    pub fn render(input: AnnouncementInput<'_>) -> Self {
        let AnnouncementInput { release, sections } = input;
        Self {
            subject: format!("🚀 VDP Release Announcement: {}", or(release, "N/A")),
            html: html(release, &sections),
            text: text(release, &sections),
            release: release.to_owned(),
            sections,
        }
    }
}

/// Python's `html.escape(s, quote=True)`.
pub(crate) fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            c => out.push(c),
        }
    }
    out
}

fn or<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.is_empty() { fallback } else { value }
}

fn row_html(row: &AnnouncementRow) -> String {
    let id = escape(or(&row.id, "-"));
    let url = escape(&row.url);
    let message = escape(&row.summary);
    let fix_version = escape(or(&row.fix_version, "None"));
    let status = escape(or(&row.status, "Unknown"));
    let author = escape(or(&row.committed_by, "Unknown"));
    let reporter = escape(or(&row.reporter, "Unknown"));
    format!(
        r#"
            <tr>
              <td style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0; font-weight: 600;">
                <a href="{url}" style="color: #2563eb; text-decoration: none;">{id}</a>
              </td>
              <td style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0; font-size: 13px; max-width: 320px; word-break: break-word;">
                {message}
              </td>
              <td style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0; font-size: 13px; text-align: center;">
                <span style="background-color: #f1f5f9; color: #475569; padding: 2px 8px; border-radius: 4px; font-family: monospace;">{fix_version}</span>
              </td>
              <td style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0; font-size: 13px; text-align: center;">
                <span style="background-color: #e0f2fe; color: #0369a1; padding: 2px 8px; border-radius: 4px;">{status}</span>
              </td>
              <td style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0; font-size: 13px;">
                👤 {author}
              </td>
              <td style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0; font-size: 13px;">
                📋 {reporter}
              </td>
            </tr>
            "#
    )
}

/// One ticket table (the included or the excluded tickets of a section).
fn table_html(title: &str, icon: &str, rows: &[AnnouncementRow], header_bg: &str) -> String {
    let count = rows.len();
    let body = if rows.is_empty() {
        r#"<tr><td colspan="6" style="padding: 16px; text-align: center; color: #94a3b8; font-style: italic;">No features in this section</td></tr>"#.to_owned()
    } else {
        rows.iter().map(row_html).collect()
    };
    format!(
        r#"
            <div style="margin-bottom: 30px; background: #ffffff; border-radius: 8px; border: 1px solid #e2e8f0; overflow: hidden; box-shadow: 0 1px 3px rgba(0,0,0,0.05);">
              <div style="background-color: {header_bg}; padding: 12px 18px; border-bottom: 1px solid #cbd5e1;">
                <h3 style="margin: 0; color: #0f172a; font-size: 16px; font-weight: 700;">
                  {icon} {title} ({count})
                </h3>
              </div>
              <table style="width: 100%; border-collapse: collapse; text-align: left; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;">
                <thead>
                  <tr style="background-color: #f8fafc; color: #64748b; font-size: 12px; text-transform: uppercase; letter-spacing: 0.05em;">
                    <th style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0;">Ticket</th>
                    <th style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0;">Summary / Commit</th>
                    <th style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0; text-align: center;">Fix Version</th>
                    <th style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0; text-align: center;">Status</th>
                    <th style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0;">Committed By</th>
                    <th style="padding: 10px 12px; border-bottom: 1px solid #e2e8f0;">Jira Reporter</th>
                  </tr>
                </thead>
                <tbody>
                  {body}
                </tbody>
              </table>
            </div>
            "#
    )
}

/// One technology's section: its heading, where it is released from, and its ticket tables.
fn section_html(section: &AnnouncementSection) -> String {
    let title = escape(or(&section.title, section.technology.label()));
    let branch = escape(or(&section.branch, "N/A"));
    let total = section.total();
    let included = table_html("Included Features", "✅", &section.included, "#f0fdf4");
    let excluded = table_html(
        "Excluded Features (Filtered)",
        "🚫",
        &section.excluded,
        "#fef2f2",
    );
    format!(
        r#"
    <!-- Section: {title} -->
    <div style="margin: 0 0 14px 0; padding: 10px 16px; background-color: #e2e8f0; border-left: 4px solid #0f172a; border-radius: 6px;">
      <h2 style="margin: 0; color: #0f172a; font-size: 19px; font-weight: 700;">{title}</h2>
      <div style="margin-top: 4px; font-size: 13px; color: #475569;">
        <strong>Release Branch:</strong> <span style="font-family: monospace;">{branch}</span> &nbsp;|&nbsp;
        <strong>Total Tickets:</strong> {total}
      </div>
    </div>
    {included}
    {excluded}
"#
    )
}

fn html(release: &str, sections: &[AnnouncementSection]) -> String {
    let release_text = escape(or(release, "N/A"));
    let names = if sections.is_empty() {
        "none".to_owned()
    } else {
        sections
            .iter()
            .map(|s| escape(or(&s.title, s.technology.label())))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let body: String = if sections.is_empty() {
        r#"
    <div style="padding: 16px; text-align: center; color: #94a3b8; font-style: italic;">No sections in this announcement</div>
"#
        .to_owned()
    } else {
        sections.iter().map(section_html).collect()
    };
    format!(
        r#"<!DOCTYPE html>
<html>
<head>
  <meta charset="utf-8">
  <title>VDP Release Announcement - {release_text}</title>
</head>
<body style="margin: 0; padding: 20px; background-color: #f1f5f9; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; color: #334155;">
  <div style="max-width: 960px; margin: 0 auto;">

    <!-- Banner -->
    <div style="background: linear-gradient(135deg, #1e293b 0%, #0f172a 100%); color: #ffffff; padding: 24px; border-radius: 8px; margin-bottom: 24px; box-shadow: 0 4px 6px -1px rgba(0,0,0,0.1);">
      <h1 style="margin: 0 0 8px 0; font-size: 24px; font-weight: 700;">🚀 VDP Release Announcement</h1>
      <div style="font-size: 14px; color: #94a3b8;">
        <strong>Release:</strong> <span style="color: #38bdf8;">{release_text}</span> &nbsp;|&nbsp;
        <strong>Sections:</strong> <span style="color: #38bdf8;">{names}</span>
      </div>
    </div>
{body}
    <!-- Footer -->
    <div style="text-align: center; color: #94a3b8; font-size: 12px; margin-top: 30px; padding-top: 20px; border-top: 1px solid #cbd5e1;">
      Sent via Release Manager UI
    </div>

  </div>
</body>
</html>"#
    )
}

fn section_text(out: &mut String, section: &AnnouncementSection) {
    let title = or(&section.title, section.technology.label()).to_uppercase();
    let _ = write!(
        out,
        "\n\n{title}\n{}\nBranch: {}\nTotal Tickets: {}\n\nINCLUDED FEATURES ({}):",
        "-".repeat(60),
        or(&section.branch, "N/A"),
        section.total(),
        section.included.len()
    );
    let line = |out: &mut String, row: &AnnouncementRow| {
        let _ = write!(
            out,
            "\n- {} | Status: {} | FixVersion: {} | Committed by: {} | Reporter: {}\n  Summary: {}",
            row.id, row.status, row.fix_version, row.committed_by, row.reporter, row.summary
        );
    };
    for row in &section.included {
        line(out, row);
    }
    let _ = write!(out, "\n\nEXCLUDED FEATURES ({}):", section.excluded.len());
    for row in &section.excluded {
        line(out, row);
    }
}

fn text(release: &str, sections: &[AnnouncementSection]) -> String {
    let mut out = format!(
        "VDP RELEASE ANNOUNCEMENT - {}\n{}",
        or(release, "N/A"),
        "=".repeat(60)
    );
    if sections.is_empty() {
        out.push_str("\n\nNo sections in this announcement");
    }
    for section in sections {
        section_text(&mut out, section);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, summary: &str) -> AnnouncementRow {
        AnnouncementRow {
            id: id.into(),
            summary: summary.into(),
            ..AnnouncementRow::default()
        }
    }

    fn dbt(included: Vec<AnnouncementRow>, excluded: Vec<AnnouncementRow>) -> AnnouncementSection {
        AnnouncementSection {
            technology: Technology::Dbt,
            title: "dbt".into(),
            branch: "release/2026_DROP25".into(),
            included,
            excluded,
        }
    }

    fn ticket(subject: &str, jira: Option<&str>) -> TicketEntry {
        use vdp_release::{Classification, CommitInfo, JiraInfo, TicketKind};
        TicketEntry {
            id: "INTEL-104".into(),
            kind: TicketKind::Jira,
            merges: vec![CommitInfo {
                hash: "a".repeat(40),
                short: "aaaaaaaa".into(),
                author: "Dev".into(),
                timestamp: 0,
                subject: subject.into(),
                position: Some(0),
            }],
            reverted_on_compare: None,
            reenabled_on_compare: None,
            already_on_compare: false,
            also_mentions: vec![],
            jira: jira.map(|summary| JiraInfo {
                summary: summary.into(),
                status: String::new(),
                fix_versions: vec![],
                assignee: None,
                reporter: None,
                components: vec![],
                sprint: None,
                url: String::new(),
            }),
            jira_error: None,
            classification: Classification::NoFixVersion,
            emergency: false,
            selectable: true,
            selected_by_default: false,
        }
    }

    fn summary(subject: &str) -> String {
        AnnouncementRow::from_ticket(&ticket(subject, None)).summary
    }

    #[test]
    fn a_plain_subject_is_kept() {
        assert_eq!(summary("Fix the orders model"), "Fix the orders model");
    }

    #[test]
    fn a_merge_subject_keeps_its_title() {
        assert_eq!(
            summary("Merge branch 'feature/INTEL-104' into 'dev': INTEL-104 snapshot corrigeren"),
            "INTEL-104 snapshot corrigeren"
        );
    }

    #[test]
    fn a_merge_subject_without_a_title_falls_back_to_the_whole_subject() {
        let subject = "Merge branch 'feature/INTEL-104' into 'dev'";
        assert_eq!(summary(subject), subject);
    }

    #[test]
    fn a_revert_of_a_merge_shows_the_title() {
        assert_eq!(
            summary(
                "Revert \"Merge branch 'feature/INTEL-104' into 'dev': INTEL-104 snapshot corrigeren\""
            ),
            "INTEL-104 snapshot corrigeren"
        );
    }

    #[test]
    fn a_reapply_of_a_revert_of_a_merge_shows_the_title() {
        assert_eq!(
            summary(
                "Reapply \"Revert \"Merge branch 'feature/INTEL-104' into 'dev': INTEL-104 snapshot corrigeren\"\""
            ),
            "INTEL-104 snapshot corrigeren"
        );
    }

    #[test]
    fn a_jira_summary_is_never_cleaned() {
        let row = AnnouncementRow::from_ticket(&ticket(
            "Revert \"Merge branch 'a' into 'b': x\"",
            Some("Revert \"Keep as written\""),
        ));
        assert_eq!(row.summary, "Revert \"Keep as written\"");
    }

    #[test]
    fn escapes_like_python() {
        assert_eq!(
            escape(r#"<a href="x">Tom & Jerry's</a>"#),
            "&lt;a href=&quot;x&quot;&gt;Tom &amp; Jerry&#x27;s&lt;/a&gt;"
        );
    }

    #[test]
    fn the_subject_names_the_release_not_a_technology() {
        let a = Announcement::render(AnnouncementInput {
            release: "2026_DROP25",
            sections: vec![dbt(vec![], vec![])],
        });
        assert_eq!(a.subject, "🚀 VDP Release Announcement: 2026_DROP25");
        assert_eq!(a.release, "2026_DROP25");
        assert!(a.html.contains("No features in this section"));
        let empty = Announcement::render(AnnouncementInput {
            release: "",
            sections: vec![],
        });
        assert_eq!(empty.subject, "🚀 VDP Release Announcement: N/A");
        assert!(empty.html.contains("No sections in this announcement"));
        assert!(empty.text.ends_with("No sections in this announcement"));
    }

    #[test]
    fn each_technology_gets_a_section_of_its_own_with_its_branch_and_tickets() {
        let a = Announcement::render(AnnouncementInput {
            release: "2026_DROP25",
            sections: vec![dbt(
                vec![row("INTEL-1", "Add <orders>")],
                vec![row("INTEL-2", "Later"), row("INTEL-3", "Much later")],
            )],
        });
        // The banner names the release and the sections; the section its own branch and counts.
        assert!(a.html.contains(
            "<strong>Release:</strong> <span style=\"color: #38bdf8;\">2026_DROP25</span>"
        ));
        assert!(
            a.html
                .contains("<strong>Sections:</strong> <span style=\"color: #38bdf8;\">dbt</span>")
        );
        assert!(a.html.contains("<!-- Section: dbt -->"));
        assert!(
            a.html
                .contains("<span style=\"font-family: monospace;\">release/2026_DROP25</span>")
        );
        assert!(a.html.contains("<strong>Total Tickets:</strong> 3"));
        assert!(a.html.contains("✅ Included Features (1)"));
        assert!(a.html.contains("🚫 Excluded Features (Filtered) (2)"));
        assert!(a.html.contains("Add &lt;orders&gt;") && !a.html.contains("Add <orders>"));
        assert_eq!(a.sections.len(), 1);
        assert_eq!(a.sections[0].total(), 3);
        assert_eq!(
            a.text,
            format!(
                "VDP RELEASE ANNOUNCEMENT - 2026_DROP25\n{}\n\nDBT\n{}\nBranch: release/2026_DROP25\nTotal Tickets: 3\n\n\
                 INCLUDED FEATURES (1):\n\
                 - INTEL-1 | Status:  | FixVersion:  | Committed by:  | Reporter: \n  Summary: Add <orders>\n\n\
                 EXCLUDED FEATURES (2):\n\
                 - INTEL-2 | Status:  | FixVersion:  | Committed by:  | Reporter: \n  Summary: Later\n\
                 - INTEL-3 | Status:  | FixVersion:  | Committed by:  | Reporter: \n  Summary: Much later",
                "=".repeat(60),
                "-".repeat(60)
            )
        );
    }

    #[test]
    fn a_technology_is_serialised_by_its_name() {
        assert_eq!(serde_json::to_value(Technology::Dbt).unwrap(), "dbt");
        assert_eq!(Technology::Dbt.label(), "dbt");
    }
}
