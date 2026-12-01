# vaultspeed-framework

Cargo workspace (eight crates, Rust 1.96) with the VaultSpeed Automation Framework's deployer, binary `vdp-vaultspeed`
(`vdp`'s command line plus `vaultspeed ...`): it deploys PML scripts and VaultSpeed generation zips to SingleStore and
Airflow, keeps a ledger of what ran and a local DuckDB history of every object it changed, and holds the VaultSpeed
release model and flows (`vdp-vaultspeed-release`). The hub extension that serves those releases lives in `release-ui`
(`vdp-vaultspeed-hub`, served by `vdp-release-ui release serve`); `vdp-vaultspeed` has no `release serve`. **Standalone:**
built into no image and not used by the workshop's compose, nginx, overview or CI, nor by any stack target of the
workshop's Makefile (only the Rust checks, `make rust-check W=vaultspeed-framework`, reach its copy there).

`vdp-rust-utils` is a git submodule (`vdp-rust-utils/`, path deps `vdp-rust-utils/crates/<name>`; excluded from this
workspace): run `git submodule update --init --recursive` after a clone. Direction: `vdp-rust-utils <- vaultspeed-framework
<- release-ui`; this workspace never depends on `release-ui`, which pins this repository as its own submodule.

Read the skill before working here: [.agents/skills/vdp-vaultspeed-framework/SKILL.md](.agents/skills/vdp-vaultspeed-framework/SKILL.md)
(loaded as `.claude/skills/vdp-vaultspeed-framework`). The long reference is [README.md](README.md).

## Where things are

| What | Where |
|---|---|
| command line, help texts | `crates/vdp-vaultspeed-cli/src/{args,help}.rs`, `commands/{vaultspeed,history}.rs` |
| engine, planner, executor, ledger, sources, reports | `crates/vdp-vaultspeed/src/` (`engine/`, `planner/`, `executor/`, `ledger/`, `sources/`, `report/`) |
| the one place that picks implementations | `crates/vdp-vaultspeed/src/wiring.rs` |
| settings `[vaultspeed]` | `crates/vdp-vaultspeed/src/config/model.rs` |
| pure model (no IO) | `crates/vdp-vaultspeed-domain/` |
| SQL rewrite, classify, fingerprint | `crates/vdp-vaultspeed-sql/` |
| DAG alteration and publication | `crates/vdp-vaultspeed-dags/`, `crates/vdp-ssh/` |
| object history (DuckDB) | `crates/vdp-vaultspeed-history/` |
| release rules and flows | `crates/vdp-vaultspeed-release/` |
| hub extension (routes, `[release_hub.vaultspeed]`) | not here: `release-ui`, `crates/vdp-vaultspeed-hub/` |
| the `vdp` toolkit this builds on | `vdp-rust-utils/` (submodule) |

## Commands (the first build compiles DuckDB and tree-sitter and takes long)

The workshop repository keeps its own copies of the three workspaces and checks them in Docker from its root, so the host
needs no Rust toolchain (pinned 1.96, version read from the dev image `Dockerfile`). The registry and the build output live
in Docker volumes, so no 13 GB `target/` appears there.

```
make rust-check W=vaultspeed-framework                       # the whole gate: fmt, clippy (all features), tests, docs
make rust-test W=vaultspeed-framework S="-p vdp-vaultspeed"  # only tests (S= goes to cargo test)
make rust-check                                              # all three workspaces
make rust-cargo W=vaultspeed-framework S="build --release --locked -p vdp-vaultspeed-cli"   # any other cargo command
```

With a host `cargo` (rustup installs the pinned toolchain itself) from this folder:

```
git submodule update --init --recursive                   # vdp-rust-utils
cargo build --release --locked -p vdp-vaultspeed-cli      # target/release/vdp-vaultspeed
cargo fmt --check && cargo clippy --workspace --all-targets && cargo test --workspace
RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps
```

## Rules that are easy to break

- The ledger decides what runs; the history only records. Offline (`--offline`, hub plan previews) touches no Vault,
  database or Airflow; a preview writes only reports.
- `wiring.rs` is the only composition of implementations; the CLI and the hub's plan preview (via `vdp-vaultspeed-release`) both
  use it so they plan identically.
- `raw_fp` drives decisions. Do not change `normalize`, the splitter or classification without treating every existing
  ledger as at risk.
- A refused group is a failed group; a run with failures is `Outcome::Failures` (exit 1), a setup error exits 2.
- Branch model: `main` is the neutral skeleton, environment branches `LDV` `ABT` `CBT` `PRD` sit on top, nothing flows back
  or sideways, `release/*` zip branches are never written. Release management has no CLI, only the hub (in `release-ui`).
- Branches are deleted only by spring cleaning (`flows::delete_branches`): zip and release branches on origin, never `main`
  or an environment, each with a lease on the head the overview (`cleanup::report`) showed.
- Help text is tested (about, long_about, `Examples:`, 100 columns); a config key is three edits (struct, `Default`, test).
- Dependencies go one way: this workspace uses `vdp-rust-utils` only through its submodule and never depends on `release-ui`.
  No code is copied between the three. A change in `vdp-rust-utils` arrives by bumping the submodule pointer; after a bump run
  `cargo build --workspace --locked` and `cargo test --workspace --locked` here (`cargo check` is not enough). A change to a
  public item here (above all `vdp-vaultspeed-release`, `vdp-vaultspeed`, `vdp-vaultspeed-domain`) can break `release-ui`:
  bump this repository's pointer there and build and test it too.
- The SQL ledger is one table per SingleStore server, not per environment; the depth is in
  `.agents/skills/vdp-vaultspeed-framework/references/` (`engine.md`, `commands.md`, `config.md`, `release-model.md`).
- Leave `target/` out of searches: it measured about 13 GB after a debug build plus a test build (the debug binary alone is
  1.1 GB; a release build is smaller but slow).
