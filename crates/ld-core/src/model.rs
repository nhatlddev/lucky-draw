//! Domain enums and value objects shared across crates.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SessionStatus {
    Draft,
    Locked,
    Running,
    Finished,
}

impl SessionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "DRAFT",
            Self::Locked => "LOCKED",
            Self::Running => "RUNNING",
            Self::Finished => "FINISHED",
        }
    }
}

impl fmt::Display for SessionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SessionStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "DRAFT" => Ok(Self::Draft),
            "LOCKED" => Ok(Self::Locked),
            "RUNNING" => Ok(Self::Running),
            "FINISHED" => Ok(Self::Finished),
            other => Err(format!("unknown session status: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ParticipantStatus {
    Eligible,
    Excluded,
    Won,
    Absent,
}

impl ParticipantStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Eligible => "ELIGIBLE",
            Self::Excluded => "EXCLUDED",
            Self::Won => "WON",
            Self::Absent => "ABSENT",
        }
    }
}

impl fmt::Display for ParticipantStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ParticipantStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "ELIGIBLE" => Ok(Self::Eligible),
            "EXCLUDED" => Ok(Self::Excluded),
            "WON" => Ok(Self::Won),
            "ABSENT" => Ok(Self::Absent),
            other => Err(format!("unknown participant status: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RoundStatus {
    Committed,
    Spinning,
    Won,
    VoidedAbsent,
}

impl RoundStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Committed => "COMMITTED",
            Self::Spinning => "SPINNING",
            Self::Won => "WON",
            Self::VoidedAbsent => "VOIDED_ABSENT",
        }
    }

    pub fn is_finalized(self) -> bool {
        matches!(self, Self::Won | Self::VoidedAbsent)
    }
}

impl fmt::Display for RoundStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for RoundStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "COMMITTED" => Ok(Self::Committed),
            "SPINNING" => Ok(Self::Spinning),
            "WON" => Ok(Self::Won),
            "VOIDED_ABSENT" => Ok(Self::VoidedAbsent),
            other => Err(format!("unknown round status: {other}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParsedEmployeeRow {
    pub employee_code: String,
    pub full_name: Option<String>,
    pub chinese_name: Option<String>,
    pub department_name: Option<String>,
    /// Normalized `yyyyMMdd` format when present.
    pub hire_date: Option<String>,
    pub ticket_count: u32,
    pub is_business_trip: bool,
    pub is_maternity_leave: bool,
    pub is_remote: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedExcelResult {
    pub rows: Vec<ParsedEmployeeRow>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PoolHashEntry {
    pub employee_code: String,
    pub hire_date: Option<String>,
    pub ticket_count: u32,
    pub ticket_from: Option<u32>,
    pub ticket_to: Option<u32>,
    pub ticket_numbers: Vec<u32>,
    pub eligible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DrawSelectionResult {
    pub result_hash: String,
    pub nonce_counter: u32,
    pub winning_ticket_index: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierSummary {
    pub ticket_count: u32,
    pub label: String,
    pub employee_count: usize,
    pub total_tickets: u64,
    pub share_percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulationGroupResult {
    pub key: String,
    pub employee_count: usize,
    pub ticket_count: u64,
    pub simulated_wins: usize,
    pub expected_percent: f64,
    pub actual_percent: f64,
    pub diff_percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulationResult {
    pub iterations: usize,
    pub total_participants: usize,
    pub total_tickets: u64,
    pub chi_square_statistic: f64,
    pub degrees_of_freedom: usize,
    pub tier_results: Vec<SimulationGroupResult>,
    pub department_results: Vec<SimulationGroupResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyRoundResult {
    pub round_no: u32,
    pub seed_hash_match: bool,
    pub chain_hash_match: bool,
    pub result_hash_match: bool,
    pub ticket_index_match: bool,
    pub winner_match: bool,
    pub valid: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyResult {
    pub session_id: i64,
    pub pool_hash_match: bool,
    pub stored_pool_hash: Option<String>,
    pub recomputed_pool_hash: String,
    pub all_rounds_valid: bool,
    pub rounds: Vec<VerifyRoundResult>,
}

#[derive(Debug, Clone)]
pub struct ExportParticipantRow {
    pub employee_code: String,
    pub full_name: Option<String>,
    pub chinese_name: Option<String>,
    pub department_name: Option<String>,
    pub hire_date: Option<String>,
    pub seniority_years: u32,
    pub ticket_count: u32,
    pub ticket_from: Option<u32>,
    pub ticket_to: Option<u32>,
    pub ticket_numbers: Vec<u32>,
    pub is_business_trip: bool,
    pub is_maternity_leave: bool,
    pub is_remote: bool,
    pub status: String,
    pub won_round_no: Option<u32>,
    pub won_ticket_no: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct ExportRoundRow {
    pub round_no: u32,
    pub status: String,
    pub winning_ticket_no: Option<u32>,
    pub winner_employee_code: Option<String>,
    pub winner_full_name: Option<String>,
    pub winner_chinese_name: Option<String>,
    pub winner_department_name: Option<String>,
    pub winner_is_business_trip: bool,
    pub client_seed: Option<String>,
    pub server_seed_hash: String,
    pub server_seed: Option<String>,
    pub result_hash: Option<String>,
    pub drawn_at: Option<String>,
    pub void_reason: Option<String>,
}
