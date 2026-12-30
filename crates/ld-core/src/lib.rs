//! `ld-core`: pure domain logic for the standalone Lucky Draw system.
//!
//! Includes:
//! - Cách B seniority & ticket calculation (`1 + floor(years / step)`, capped).
//! - Provably Fair Commit–Reveal HMAC-SHA256 + Hash Chain + 64-bit Rejection Sampling.
//! - Unbiased prefix-sum binary search & Monte Carlo simulation with Chi-Square.
//! - Pure-Rust Excel import (`calamine`) and styled export (`rust_xlsxwriter`).

#![forbid(unsafe_code)]

pub mod constants;
pub mod crypto;
pub mod excel;
pub mod model;

pub use constants::*;
pub use crypto::*;
pub use excel::*;
pub use model::*;
