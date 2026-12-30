//! Seniority/ticket calculation, Commit–Reveal HMAC-SHA256,
//! unbiased 64-bit rejection sampling, prefix-sum binary search,
//! and Monte Carlo simulation with Chi-Square statistic.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::constants::{SERVER_SEED_BYTES, UNKNOWN_DEPARTMENT};
use crate::model::{DrawSelectionResult, PoolHashEntry, SimulationGroupResult, SimulationResult};

type HmacSha256 = Hmac<Sha256>;

pub fn parse_yyyy_mm_dd(value: &str) -> Option<NaiveDate> {
    let trimmed = value.trim();
    if trimmed.len() != 8 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    NaiveDate::parse_from_str(trimmed, "%Y%m%d").ok()
}

pub fn normalize_to_yyyy_mm_dd(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    let parsed = if trimmed.len() == 8 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        NaiveDate::parse_from_str(trimmed, "%Y%m%d")
    } else if trimmed.len() >= 10 && trimmed.as_bytes()[4] == b'-' && trimmed.as_bytes()[7] == b'-'
    {
        NaiveDate::parse_from_str(&trimmed[..10], "%Y-%m-%d")
    } else if trimmed.contains('/') {
        let parts: Vec<&str> = trimmed.split('/').collect();
        if parts.len() != 3 {
            return Err(format!("invalid date format: {trimmed}"));
        }

        let d: u32 = parts[0]
            .parse()
            .map_err(|_| format!("invalid day: {trimmed}"))?;
        let m: u32 = parts[1]
            .parse()
            .map_err(|_| format!("invalid month: {trimmed}"))?;
        let y: i32 = parts[2]
            .parse()
            .map_err(|_| format!("invalid year: {trimmed}"))?;
        let date = NaiveDate::from_ymd_opt(y, m, d)
            .ok_or_else(|| format!("invalid calendar date: {trimmed}"))?;
        return Ok(Some(date.format("%Y%m%d").to_string()));
    } else {
        return Err(format!("unsupported date format: {trimmed}"));
    };

    let date = parsed.map_err(|_| format!("invalid calendar date: {trimmed}"))?;
    Ok(Some(date.format("%Y%m%d").to_string()))
}

pub fn format_dd_mm_yyyy(yyyy_mm_dd: Option<&str>) -> String {
    let Some(s) = yyyy_mm_dd else {
        return String::new();
    };
    if s.len() != 8 {
        return s.to_string();
    }

    format!("{}/{}/{}", &s[6..8], &s[4..6], &s[0..4])
}

pub fn calculate_seniority_months(hire_date: Option<&str>, cutoff_date: &str) -> u32 {
    let (Some(hire_str), Some(cutoff)) = (hire_date, parse_yyyy_mm_dd(cutoff_date)) else {
        return 0;
    };
    let Some(hire) = parse_yyyy_mm_dd(hire_str) else {
        return 0;
    };
    if hire > cutoff {
        return 0;
    }

    let mut months = (cutoff.year() - hire.year()) * 12 + (cutoff.month() as i32 - hire.month() as i32);
    if cutoff.day() < hire.day() {
        months -= 1;
    }

    months.max(0) as u32
}

pub fn calculate_seniority_years(hire_date: Option<&str>, cutoff_date: &str) -> u32 {
    calculate_seniority_months(hire_date, cutoff_date) / 12
}

/// Cách B formula:
/// - If `min_months_eligible > 0` and employee is missing hire_date or below threshold -> `0`.
/// - Otherwise `tickets = 1 + floor(full_years / years_per_bonus)`, capped at `max_tickets`.
pub fn calculate_ticket_count(
    hire_date: Option<&str>,
    cutoff_date: &str,
    years_per_bonus: u32,
    max_tickets: Option<u32>,
    min_months_eligible: u32,
) -> Result<u32, String> {
    if years_per_bonus == 0 {
        return Err("years_per_bonus must be positive".to_string());
    }

    if min_months_eligible > 0 {
        if hire_date.is_none() || parse_yyyy_mm_dd(hire_date.unwrap_or("")).is_none() {
            return Ok(0);
        }

        if calculate_seniority_months(hire_date, cutoff_date) < min_months_eligible {
            return Ok(0);
        }
    }

    let years = calculate_seniority_years(hire_date, cutoff_date);
    let mut tickets = 1 + (years / years_per_bonus);
    if let Some(cap) = max_tickets {
        if cap > 0 {
            tickets = tickets.min(cap);
        }
    }

    Ok(tickets)
}

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }

    out
}

pub fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    bytes_to_hex(&digest)
}

pub fn hmac_sha256_bytes(key: &str, message: &str) -> [u8; 32] {
    let mut mac =
        HmacSha256::new_from_slice(key.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(message.as_bytes());
    let out = mac.finalize().into_bytes();
    let mut bytes = [0u8; 32];
    bytes.copy_from_slice(&out);
    bytes
}

pub fn generate_server_seed() -> String {
    let mut bytes = [0u8; SERVER_SEED_BYTES];
    getrandom::fill(&mut bytes).expect("OS CSPRNG unavailable");
    bytes_to_hex(&bytes)
}

pub fn generate_uuid_v4() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("OS CSPRNG unavailable");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = bytes_to_hex(&bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

pub fn generate_mc_pin() -> String {
    let val = next_csprng_u64_unbiased(1_000_000);
    format!("{val:06}")
}

pub fn generate_auto_client_seed() -> String {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("OS CSPRNG unavailable");
    let ts = chrono::Utc::now().timestamp_millis();
    format!("auto-{ts}-{}", bytes_to_hex(&bytes))
}

pub fn next_csprng_u64_unbiased(bound: u64) -> u64 {
    assert!(bound > 0, "bound must be positive");
    let rem = u64::MAX % bound;
    let limit = u64::MAX - ((rem + 1) % bound);
    let mut buf = [0u8; 8];
    loop {
        getrandom::fill(&mut buf).expect("OS CSPRNG unavailable");
        let v = u64::from_be_bytes(buf);
        if v <= limit {
            return v % bound;
        }
    }
}

/// Generates a uniformly shuffled permutation of `1..=total_tickets`
/// using OS CSPRNG and unbiased Fisher–Yates sampling.
pub fn shuffle_ticket_numbers(total_tickets: u32) -> Vec<u32> {
    let mut tickets: Vec<u32> = (1..=total_tickets).collect();
    if tickets.len() <= 1 {
        return tickets;
    }

    for i in (1..tickets.len()).rev() {
        let j = next_csprng_u64_unbiased((i + 1) as u64) as usize;
        tickets.swap(i, j);
    }

    tickets
}

pub fn format_ticket_numbers(nums: &[u32]) -> String {
    nums.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

pub fn parse_ticket_numbers(raw: Option<&str>) -> Vec<u32> {
    raw.unwrap_or("")
        .split(',')
        .filter_map(|s| s.trim().parse::<u32>().ok())
        .collect()
}

pub fn compute_pool_hash(sorted_entries: &[PoolHashEntry]) -> String {
    let mut payload = String::with_capacity(sorted_entries.len() * 64);
    for e in sorted_entries {
        payload.push_str(&e.employee_code);
        payload.push('|');
        if let Some(hd) = &e.hire_date {
            payload.push_str(hd);
        }

        payload.push('|');
        payload.push_str(&e.ticket_count.to_string());
        payload.push('|');
        if !e.ticket_numbers.is_empty() {
            payload.push_str(&format_ticket_numbers(&e.ticket_numbers));
        } else {
            if let Some(from) = e.ticket_from {
                payload.push_str(&from.to_string());
            }

            payload.push('|');
            if let Some(to) = e.ticket_to {
                payload.push_str(&to.to_string());
            }
        }

        payload.push('|');
        payload.push(if e.eligible { '1' } else { '0' });
        payload.push('\n');
    }

    sha256_hex(&payload)
}

/// Zero-bias ticket selection using HMAC-SHA256 hash chain + unsigned 64-bit rejection sampling.
pub fn select_winning_ticket(
    server_seed: &str,
    prev_round_hash: &str,
    client_seed: &str,
    round_no: u32,
    total_remaining_tickets: u64,
) -> Result<DrawSelectionResult, String> {
    if total_remaining_tickets == 0 {
        return Err("total_remaining_tickets must be positive".to_string());
    }

    let rem = u64::MAX % total_remaining_tickets;
    let limit = if rem == total_remaining_tickets - 1 {
        u64::MAX
    } else {
        u64::MAX - (rem + 1)
    };

    let mut counter: u32 = 0;
    loop {
        let message = format!("{prev_round_hash}:{client_seed}:{round_no}:{counter}");
        let hmac = hmac_sha256_bytes(server_seed, &message);
        let mut head = [0u8; 8];
        head.copy_from_slice(&hmac[..8]);
        let candidate = u64::from_be_bytes(head);
        if candidate <= limit {
            return Ok(DrawSelectionResult {
                result_hash: bytes_to_hex(&hmac),
                nonce_counter: counter,
                winning_ticket_index: candidate % total_remaining_tickets,
            });
        }

        counter = counter
            .checked_add(1)
            .ok_or_else(|| "nonce counter overflow".to_string())?;
    }
}

pub fn build_prefix_sums(weights: &[u32]) -> Vec<u64> {
    let mut prefix = Vec::with_capacity(weights.len());
    let mut running: u64 = 0;
    for &w in weights {
        running += u64::from(w);
        prefix.push(running);
    }

    prefix
}

pub fn find_winner_participant_index(prefix_sums: &[u64], winning_ticket_index: u64) -> usize {
    prefix_sums.partition_point(|&sum| sum <= winning_ticket_index)
}

/// Fast unbiased Monte Carlo simulation seeded from OS CSPRNG.
pub fn simulate_draws(entries: &[(u32, String)], iterations: usize) -> SimulationResult {
    let weights: Vec<u32> = entries.iter().map(|(w, _)| *w).collect();
    let prefix = build_prefix_sums(&weights);
    let total_tickets = *prefix.last().unwrap_or(&0);
    if entries.is_empty() || total_tickets == 0 || iterations == 0 {
        return SimulationResult {
            iterations,
            total_participants: entries.len(),
            total_tickets,
            chi_square_statistic: 0.0,
            degrees_of_freedom: 0,
            tier_results: Vec::new(),
            department_results: Vec::new(),
        };
    }

    let mut tier_emp: BTreeMap<u32, usize> = BTreeMap::new();
    let mut tier_tickets: BTreeMap<u32, u64> = BTreeMap::new();
    let mut tier_wins: BTreeMap<u32, usize> = BTreeMap::new();

    let mut dept_emp: HashMap<&str, usize> = HashMap::new();
    let mut dept_tickets: HashMap<&str, u64> = HashMap::new();
    let mut dept_wins: HashMap<&str, usize> = HashMap::new();

    for (w, dept) in entries {
        let dept_key = if dept.trim().is_empty() {
            UNKNOWN_DEPARTMENT
        } else {
            dept.as_str()
        };
        *tier_emp.entry(*w).or_insert(0) += 1;
        *tier_tickets.entry(*w).or_insert(0) += u64::from(*w);
        tier_wins.entry(*w).or_insert(0);

        *dept_emp.entry(dept_key).or_insert(0) += 1;
        *dept_tickets.entry(dept_key).or_insert(0) += u64::from(*w);
        dept_wins.entry(dept_key).or_insert(0);
    }

    // Seed a tiny SplitMix64 PRNG from OS CSPRNG so 100k iterations finish in <5ms.
    let mut seed_bytes = [0u8; 8];
    getrandom::fill(&mut seed_bytes).expect("OS CSPRNG unavailable");
    let mut state = u64::from_le_bytes(seed_bytes);
    let mut next_u64 = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };

    let rem = u64::MAX % total_tickets;
    let limit = if rem == total_tickets - 1 {
        u64::MAX
    } else {
        u64::MAX - (rem + 1)
    };

    for _ in 0..iterations {
        let pick = loop {
            let v = next_u64();
            if v <= limit {
                break v % total_tickets;
            }
        };
        let idx = find_winner_participant_index(&prefix, pick);
        let (w, dept) = &entries[idx];
        let dept_key = if dept.trim().is_empty() {
            UNKNOWN_DEPARTMENT
        } else {
            dept.as_str()
        };
        *tier_wins.entry(*w).or_insert(0) += 1;
        *dept_wins.entry(dept_key).or_insert(0) += 1;
    }

    let mut chi_square = 0.0;
    let mut tier_results = Vec::with_capacity(tier_tickets.len());
    for (&ticket_tier, &group_tickets) in &tier_tickets {
        let wins = *tier_wins.get(&ticket_tier).unwrap_or(&0);
        let expected_count = (iterations as f64) * (group_tickets as f64) / (total_tickets as f64);
        if expected_count > 0.0 {
            let diff = (wins as f64) - expected_count;
            chi_square += (diff * diff) / expected_count;
        }

        let expected_pct = round_percent((group_tickets as f64) * 100.0 / (total_tickets as f64));
        let actual_pct = round_percent((wins as f64) * 100.0 / (iterations as f64));
        tier_results.push(SimulationGroupResult {
            key: format!("{ticket_tier} phiếu"),
            employee_count: *tier_emp.get(&ticket_tier).unwrap_or(&0),
            ticket_count: group_tickets,
            simulated_wins: wins,
            expected_percent: expected_pct,
            actual_percent: actual_pct,
            diff_percent: round_percent(actual_pct - expected_pct),
        });
    }

    let mut department_results = Vec::with_capacity(dept_tickets.len());
    for (&dept, &group_tickets) in &dept_tickets {
        let wins = *dept_wins.get(dept).unwrap_or(&0);
        let expected_pct = round_percent((group_tickets as f64) * 100.0 / (total_tickets as f64));
        let actual_pct = round_percent((wins as f64) * 100.0 / (iterations as f64));
        department_results.push(SimulationGroupResult {
            key: dept.to_string(),
            employee_count: *dept_emp.get(dept).unwrap_or(&0),
            ticket_count: group_tickets,
            simulated_wins: wins,
            expected_percent: expected_pct,
            actual_percent: actual_pct,
            diff_percent: round_percent(actual_pct - expected_pct),
        });
    }

    department_results.sort_by_key(|a| std::cmp::Reverse(a.ticket_count));
    let degrees_of_freedom = tier_results.len().saturating_sub(1);

    SimulationResult {
        iterations,
        total_participants: entries.len(),
        total_tickets,
        chi_square_statistic: round_percent(chi_square),
        degrees_of_freedom,
        tier_results,
        department_results,
    }
}

pub fn round_percent(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seniority_and_ticket_formula_cach_b() {
        // 20010515 -> 20261231 = 25 years -> 1 + 5 = 6 -> capped at 4
        assert_eq!(calculate_seniority_years(Some("20010515"), "20261231"), 25);
        assert_eq!(
            calculate_ticket_count(Some("20010515"), "20261231", 5, Some(4), 0).unwrap(),
            4
        );
        // Exactly 5 years -> 2 tickets
        assert_eq!(
            calculate_ticket_count(Some("20211231"), "20261231", 5, Some(4), 0).unwrap(),
            2
        );
        // 4 years 11 months -> 1 ticket
        assert_eq!(
            calculate_ticket_count(Some("20220101"), "20261231", 5, Some(4), 0).unwrap(),
            1
        );
        // Probation filter excludes employees with < 6 months or missing hire date
        assert_eq!(
            calculate_ticket_count(Some("20260901"), "20261231", 5, Some(4), 6).unwrap(),
            0
        );
        assert_eq!(
            calculate_ticket_count(None, "20261231", 5, Some(4), 6).unwrap(),
            0
        );
        // Without probation filter, missing hire date still gets 1 base ticket
        assert_eq!(
            calculate_ticket_count(None, "20261231", 5, Some(4), 0).unwrap(),
            1
        );
        // Unlimited cap
        assert_eq!(
            calculate_ticket_count(Some("20010515"), "20261231", 5, None, 0).unwrap(),
            6
        );
    }

    #[test]
    fn date_normalization_handles_all_formats() {
        assert_eq!(
            normalize_to_yyyy_mm_dd("01/02/2025").unwrap(),
            Some("20250201".to_string())
        );
        assert_eq!(
            normalize_to_yyyy_mm_dd("2025-02-01").unwrap(),
            Some("20250201".to_string())
        );
        assert_eq!(
            normalize_to_yyyy_mm_dd("20250201").unwrap(),
            Some("20250201".to_string())
        );
        assert_eq!(normalize_to_yyyy_mm_dd("  ").unwrap(), None);
        assert!(normalize_to_yyyy_mm_dd("31/02/2025").is_err());
        assert!(normalize_to_yyyy_mm_dd("invalid").is_err());
        assert_eq!(format_dd_mm_yyyy(Some("20250201")), "01/02/2025");
    }

    #[test]
    fn provably_fair_selection_is_deterministic_and_prefix_search_exact() {
        let seed = "a".repeat(64);
        let prev = "b".repeat(64);
        let r1 = select_winning_ticket(&seed, &prev, "888666", 1, 1000).unwrap();
        let r2 = select_winning_ticket(&seed, &prev, "888666", 1, 1000).unwrap();
        assert_eq!(r1, r2);
        assert!(r1.winning_ticket_index < 1000);

        let r3 = select_winning_ticket(&seed, &prev, "888667", 1, 1000).unwrap();
        assert_ne!(r1.result_hash, r3.result_hash);

        let prefix = build_prefix_sums(&[4, 1, 2]);
        assert_eq!(prefix, vec![4, 5, 7]);
        assert_eq!(find_winner_participant_index(&prefix, 0), 0);
        assert_eq!(find_winner_participant_index(&prefix, 3), 0);
        assert_eq!(find_winner_participant_index(&prefix, 4), 1);
        assert_eq!(find_winner_participant_index(&prefix, 5), 2);
        assert_eq!(find_winner_participant_index(&prefix, 6), 2);
    }

    #[test]
    fn simulation_and_pool_hash_behave_correctly() {
        let entries = vec![
            (4, "IT".to_string()),
            (1, "HR".to_string()),
            (2, "QA".to_string()),
        ];
        let sim = simulate_draws(&entries, 10_000);
        assert_eq!(sim.iterations, 10_000);
        assert_eq!(sim.total_tickets, 7);
        assert_eq!(sim.tier_results.len(), 3);
        assert_eq!(sim.department_results.len(), 3);

        let pool = vec![PoolHashEntry {
            employee_code: "01050023".to_string(),
            hire_date: Some("20010515".to_string()),
            ticket_count: 4,
            ticket_from: Some(1),
            ticket_to: Some(4),
            ticket_numbers: vec![12, 3, 98, 45],
            eligible: true,
        }];
        let h1 = compute_pool_hash(&pool);
        assert_eq!(h1.len(), 64);
        assert_eq!(h1, compute_pool_hash(&pool));
        assert_eq!(generate_mc_pin().len(), 6);
    }

    #[test]
    fn shuffle_ticket_numbers_returns_valid_non_sequential_permutation() {
        let shuffled = shuffle_ticket_numbers(200);
        assert_eq!(shuffled.len(), 200);
        let ordered: Vec<u32> = (1..=200).collect();
        assert_ne!(shuffled, ordered);
        let mut sorted = shuffled.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, ordered);
        let encoded = format_ticket_numbers(&[14, 89, 245]);
        assert_eq!(encoded, "14,89,245");
        assert_eq!(parse_ticket_numbers(Some(&encoded)), vec![14, 89, 245]);
    }

    #[test]
    fn generate_uuid_v4_matches_rfc4122_format_and_uniqueness() {
        let u1 = generate_uuid_v4();
        let u2 = generate_uuid_v4();
        assert_eq!(u1.len(), 36);
        assert_ne!(u1, u2);
        let bytes = u1.as_bytes();
        for pos in [8, 13, 18, 23] {
            assert_eq!(bytes[pos], b'-');
        }

        assert_eq!(bytes[14], b'4');
        assert!(matches!(bytes[19], b'8' | b'9' | b'a' | b'b'));
    }
}
