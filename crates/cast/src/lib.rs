//! Cast is a Swiss Army knife for interacting with Ethereum applications from the command line.

#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![recursion_limit = "256"]

#[macro_use]
extern crate foundry_common;
#[macro_use]
extern crate tracing;

#[cfg(feature = "optimism")]
use op_alloy_consensus as _;

pub use foundry_evm::*;

pub mod args;
pub mod cmd;
pub mod opts;
pub mod tempo;
pub mod tron;

pub mod base;
pub mod call_spec;
pub(crate) mod debug;
mod evm_version;
mod rlp_converter;
pub mod rpc_trace;
pub mod tx;

/// Converts a decimal TRX amount to SUN (1 TRX = 10^6 SUN).
pub fn to_sun(value: &str) -> eyre::Result<String> {
    Ok(foundry_tron_primitives::units::parse_trx_to_sun(value)?.to_string())
}

/// Converts a SUN amount to a decimal TRX string (6 fractional digits).
pub fn from_sun(value: &str) -> eyre::Result<String> {
    let sun: u64 = value.trim().parse().map_err(|_| eyre::eyre!("invalid SUN amount: {value}"))?;
    Ok(foundry_tron_primitives::units::format_sun_as_trx(sun))
}
