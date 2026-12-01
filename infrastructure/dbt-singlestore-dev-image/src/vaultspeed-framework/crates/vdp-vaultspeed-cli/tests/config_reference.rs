//! The configuration key tables (`README.md`, `.agents/skills/vdp-vaultspeed-framework/references/config.md`)
//! and root `--help` against the `*Settings` structs: same sections, same keys, same defaults.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use clap::CommandFactory as _;
use serde_json::Value;
use vdp_vaultspeed::config::{
    DagSettings, EnvironmentSettings, FailureSettings, HistorySettings, LedgerSettings,
    PathSettings, PlanningSettings, SnapshotSettings, VaultspeedSettings,
};
use vdp_vaultspeed_cli::args::Cli;
use vdp_vaultspeed_domain::Environment;
use vdp_vaultspeed_release::VsReleaseSettings;

const START: &str = "<!-- config-tables:start -->";
const END: &str = "<!-- config-tables:end -->";

fn read_block(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (_, rest) = text
        .split_once(START)
        .unwrap_or_else(|| panic!("{relative}: no {START}"));
    let (block, _) = rest
        .split_once(END)
        .unwrap_or_else(|| panic!("{relative}: no {END}"));
    block.trim().to_owned()
}

fn readme() -> String {
    read_block("README.md")
}

struct Row {
    key: String,
    default: String,
}

struct Section {
    heading: String,
    type_name: String,
    rows: Vec<Row>,
}

fn cells(line: &str) -> Vec<String> {
    line.trim()
        .trim_matches('|')
        .split(" | ")
        .map(|c| c.trim().to_owned())
        .collect()
}

fn unquote(cell: &str) -> &str {
    cell.trim_matches('`')
}

fn parse(block: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut in_table = false;
    for line in block.lines() {
        if let Some(rest) = line.strip_prefix("**`[") {
            let (heading, rest) = rest.split_once("]`**").expect("heading end");
            let type_name = rest
                .trim_start_matches(" (`")
                .split(['`', ';'])
                .next()
                .unwrap()
                .to_owned();
            sections.push(Section {
                heading: heading.to_owned(),
                type_name,
                rows: Vec::new(),
            });
            in_table = false;
        } else if line.starts_with('|') {
            let section = sections.last_mut().expect("a table without a heading");
            let columns = cells(line);
            if columns[0] == "Key" {
                in_table = true;
            } else if in_table && !columns[0].starts_with("---") {
                assert_eq!(columns.len(), 4, "expected 4 columns in row: {line}");
                section.rows.push(Row {
                    key: unquote(&columns[0]).to_owned(),
                    default: columns[2].clone(),
                });
            }
        }
    }
    sections
}

/// Formats a JSON value as the markdown tables write TOML literals.
fn literal(value: &Value) -> String {
    match value {
        Value::Null => "not set".into(),
        Value::String(s) => format!("{s:?}"),
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(literal).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(map) if map.is_empty() => "{}".into(),
        Value::Object(map) => format!(
            "{{ {} }}",
            map.iter()
                .map(|(k, v)| format!("{k} = {}", literal(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        other => other.to_string(),
    }
}

struct Expected {
    heading: &'static str,
    type_name: &'static str,
    defaults: Vec<Value>,
    omit_keys: &'static [&'static str],
}

fn expected_values(
    heading: &'static str,
    type_name: &'static str,
    defaults: Vec<Value>,
    omit_keys: &'static [&'static str],
) -> Expected {
    Expected {
        heading,
        type_name,
        defaults,
        omit_keys,
    }
}

macro_rules! expected {
    ($heading:expr, $ty:ident, [$($val:expr),+ $(,)?], $omit:expr) => {
        expected_values(
            $heading,
            stringify!($ty),
            vec![$(serde_json::to_value(&$val).unwrap()),+],
            $omit,
        )
    };
}

fn from_code() -> Vec<Expected> {
    const VAULTSPEED_SUBSECTIONS: &[&str] = &[
        "paths",
        "planning",
        "failure",
        "snapshot",
        "ledger",
        "history",
        "dags",
        "environments",
    ];
    vec![
        expected!(
            "vaultspeed",
            VaultspeedSettings,
            [VaultspeedSettings::default()],
            VAULTSPEED_SUBSECTIONS
        ),
        expected!(
            "vaultspeed.paths",
            PathSettings,
            [PathSettings::default()],
            &[]
        ),
        expected!(
            "vaultspeed.planning",
            PlanningSettings,
            [PlanningSettings::default()],
            &[]
        ),
        expected!(
            "vaultspeed.failure",
            FailureSettings,
            [FailureSettings::default()],
            &[]
        ),
        expected!(
            "vaultspeed.snapshot",
            SnapshotSettings,
            [SnapshotSettings::default()],
            &[]
        ),
        expected!(
            "vaultspeed.ledger",
            LedgerSettings,
            [LedgerSettings::default()],
            &[]
        ),
        expected!(
            "vaultspeed.history",
            HistorySettings,
            [HistorySettings::default()],
            &[]
        ),
        expected!(
            "vaultspeed.dags",
            DagSettings,
            [DagSettings::default()],
            &[]
        ),
        expected!(
            "vaultspeed.environments.<ENV>",
            EnvironmentSettings,
            [
                EnvironmentSettings::defaults_for(Environment::LDV),
                EnvironmentSettings::defaults_for(Environment::ABT),
                EnvironmentSettings::defaults_for(Environment::CBT),
                EnvironmentSettings::defaults_for(Environment::PRD),
            ],
            &[]
        ),
        expected!(
            "vaultspeed_release",
            VsReleaseSettings,
            [VsReleaseSettings::default()],
            &[]
        ),
    ]
}

#[test]
fn the_two_copies_of_the_key_tables_are_equal() {
    assert_eq!(
        readme(),
        read_block(".agents/skills/vdp-vaultspeed-framework/references/config.md"),
        "README.md and references/config.md must hold the same text between the config-tables comments"
    );
}

#[test]
fn the_key_tables_match_the_settings_structs() {
    let documented = parse(&readme());
    let expected = from_code();

    let headings: BTreeSet<&str> = documented.iter().map(|s| s.heading.as_str()).collect();
    let known: BTreeSet<&str> = expected.iter().map(|e| e.heading).collect();
    assert_eq!(
        headings, known,
        "the documented sections and the settings structs differ"
    );

    let by_heading: BTreeMap<&str, &Section> =
        documented.iter().map(|s| (s.heading.as_str(), s)).collect();
    for section in &expected {
        let doc = by_heading[section.heading];
        let at = format!("[{}]", section.heading);
        assert_eq!(
            doc.type_name, section.type_name,
            "{at}: the type named in the heading"
        );

        let omitted: BTreeSet<&str> = section.omit_keys.iter().copied().collect();
        let in_code: BTreeSet<&str> = section.defaults[0]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .filter(|k| !omitted.contains(k))
            .collect();
        let in_doc: BTreeSet<&str> = doc.rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(
            in_code, in_doc,
            "{at}: documented keys differ from struct fields"
        );

        for row in &doc.rows {
            if section.defaults.len() == 1 {
                let want = literal(&section.defaults[0][&row.key]);
                assert!(
                    unquote(&row.default) == want,
                    "{at} {}: the table says {}, the struct's default is {want}",
                    row.key,
                    row.default
                );
            } else {
                for default in &section.defaults {
                    let want = literal(&default[&row.key]);
                    assert!(
                        row.default.contains(&want),
                        "{at} {}: the table says {}, which lacks the default {want}",
                        row.key,
                        row.default
                    );
                }
            }
        }
    }
}

#[test]
fn root_help_names_every_vaultspeed_config_key_and_env_var() {
    let help = Cli::command().render_long_help().to_string();
    let expected = from_code();
    let mut missing = Vec::new();
    for section in expected
        .into_iter()
        .filter(|s| s.heading.starts_with("vaultspeed"))
    {
        if section.heading == "vaultspeed_release" {
            if !help.contains("[vaultspeed_release]") {
                missing.push("[vaultspeed_release]".to_owned());
            }
            continue;
        }
        let omitted: BTreeSet<&str> = section.omit_keys.iter().copied().collect();
        for key in section.defaults[0]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .filter(|k| !omitted.contains(k))
        {
            if !help.contains(key) {
                missing.push(format!("[{}].{key}", section.heading));
            }
        }
    }
    for var in [
        "TARGET_BRANCH",
        "VDP_VAULTSPEED_DIR",
        "CI_COMMIT_SHA",
        "VDP_ADBC_DRIVER",
        "DBT_DEPLOY_TARGET",
        "KEYVAULT_ROLE_ID",
        "KEYVAULT_SECRET_ID",
        "SINGLESTORE_HOST",
        "SINGLESTORE_USER",
        "SINGLESTORE_PASS",
        "AIRFLOW_URL",
        "AIRFLOW_HOST",
        "AIRFLOW_PRIVATE_KEY",
    ] {
        if !help.contains(var) {
            missing.push(format!("env {var}"));
        }
    }
    assert!(
        missing.is_empty(),
        "root --help is missing items:\n{}\n\n{help}",
        missing.join("\n")
    );
}
