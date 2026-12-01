# Audits

Reviews of parts of this repository, kept as they were written. Each file says when and how it was done and what it
could not check.

| File | Subject | Question |
|---|---|---|
| [release-ui-non-technical-review.md](release-ui-non-technical-review.md) | the release hub's web application | Can a release coordinator who does not know git use it? Two reviews before the rework of 2026-12-01, one after. |
| [vdp-rust-utils-script-audit.md](vdp-rust-utils-script-audit.md) | the `vdp` toolkit | For every functionality: why does it exist, and could a quick script replace it? |
| [vaultspeed-framework-script-audit.md](vaultspeed-framework-script-audit.md) | the VaultSpeed deployer and release model | The same question. |

## The two script audits in short

Roughly half of each code base is work a script or an existing tool could do; the other half is not, and for a reason
that can be pointed at.

| | A script would do | A script minus one named check | Keep | Questionable in itself |
|---|---|---|---|---|
| `vdp-rust-utils` | about 20% | about 25% | about 30% | about 25% |
| `vaultspeed-framework` | about 20% | about 29% | about 40% | about 11% |

- **Where the outsider is right:** the stack's CI and Airflow call plain `dbt`; about 9,100 lines of release, git and Jira
  code have no caller in the workshop and the VaultSpeed framework is not wired in; these are cleaned copies whose scenario
  tests, comparison suite against real dbt and live suites were removed; a change needs a Rust toolchain while the rest of
  the stack is Python, SQL and YAML; VaultSpeed release management has no command line, only the web application.
- **Where the outsider is wrong:** the parts to keep exist because the scripts before them got something wrong. The old
  Python guard against building the whole project was bypassed by `dbt --debug build`; the Python framework ran a full DDL
  generation's `DROP TABLE` and `CREATE TABLE` on populated raw-vault tables; setting a release live overwrites `main`, and
  the check that nobody pushed since the preview is what makes that safe.
- **Nobody would miss:** the DuckDB history next to the ledger and git, five report formats, the help-text machinery, the
  traits with one implementation.
