//! io-homecontrol protocol, without any hardware dependencies.
//!
//! - [`frame`]: link-layer frames (shared by 1W and 2W)
//! - [`crypto`]: MACs and key wrapping
//! - [`oneway`]: 1W remote commands and pairing
//!
//! Test with `cargo test` from this directory (runs on the host).

#![no_std]

pub mod crypto;
pub mod frame;
pub mod oneway;
