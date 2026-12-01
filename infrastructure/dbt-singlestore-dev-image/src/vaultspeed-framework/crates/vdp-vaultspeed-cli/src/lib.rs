//! `vdp-vaultspeed`: the `vdp` command line (as a library, `vdp-cli`) plus the VaultSpeed module.
//!
//! The framework's composition root and CLI entry point: the only crate that names concrete implementations of the
//! framework's ports. The library holds what the `vdp-vaultspeed` binary runs.
//!
//! # Responsibilities
//!
//! It adds to `vdp`:
//! - `vaultspeed deploy|plan|ledger|rules|dags|history` ([`commands::vaultspeed`], [`commands::history`]);
//! - the DuckDB object history of applying runs ([`commands::vaultspeed`] opens it, [`commands::history`] reads it).
//!
//! Every other command is `vdp`'s own and runs through `vdp_cli::commands::run_command`. [`args`] holds the command
//! line and [`bootstrap`] the infrastructure a run needs (secrets, the database session, the ledger, Airflow access).
//!
//! The release hub is not served here: the `release-ui` repository holds the hub extension of the VaultSpeed releases
//! (`vdp-vaultspeed-hub`) and serves it with `vdp-release-ui release serve`. This workspace depends on
//! `vdp-rust-utils` only.
//!
//! # Example
//!
//! ```
//! use clap::Parser;
//! use vdp_vaultspeed_cli::args::{Cli, Command};
//!
//! let cli = Cli::try_parse_from(["vdp-vaultspeed", "vaultspeed", "plan", "--offline"])?;
//! assert!(matches!(cli.command, Command::Vaultspeed(_)));
//! // Every command of `vdp` is accepted too.
//! let cli = Cli::try_parse_from(["vdp-vaultspeed", "env", "show"])?;
//! assert!(matches!(cli.command, Command::Core(_)));
//! # Ok::<(), clap::Error>(())
//! ```

pub mod args;
pub mod bootstrap;
pub mod commands;
mod help;
