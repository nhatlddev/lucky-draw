//! Pure-Rust Excel import (`calamine`) and styled export (`rust_xlsxwriter`).

use std::collections::HashMap;
use std::io::Cursor;

use calamine::{open_workbook_auto_from_rs, Data, Reader};
use chrono::{Duration, NaiveDate};
use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook};

use crate::constants::MAX_EXCEL_HEADER_SCAN_ROWS;
use crate::crypto::normalize_to_yyyy_mm_dd;
use crate::model::{ExportParticipantRow, ExportRoundRow, ParsedEmployeeRow, ParsedExcelResult};

fn strip_vietnamese_diacritics(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.to_lowercase().chars() {
        if ('\u{0300}'..='\u{036F}').contains(&ch) {
            continue;
        }

        let mapped = match ch {
            'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ' | 'ắ'
            | 'ặ' | 'ẳ' | 'ẵ' => 'a',
            'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' => 'e',
            'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' => 'i',
            'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ' | 'ớ'
            | 'ợ' | 'ở' | 'ỡ' => 'o',
            'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' => 'u',
            'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' => 'y',
            'đ' => 'd',
            other => other,
        };
        out.push(mapped);
    }

    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_header(val: &str) -> String {
    val.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn cell_to_trimmed_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if f.fract().abs() < f64::EPSILON && f.is_finite() {
                format!("{:.0}", f)
            } else {
                f.to_string()
            }
        }
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => excel_serial_to_yyyy_mm_dd(dt.as_f64()).unwrap_or_default(),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.trim().to_string(),
        Data::Error(_) => String::new(),
    }
}

fn excel_serial_to_yyyy_mm_dd(serial: f64) -> Option<String> {
    if !serial.is_finite() || serial < 1.0 {
        return None;
    }

    // Excel's epoch starts at 1899-12-30 due to the 1900 leap-year quirk.
    let epoch = NaiveDate::from_ymd_opt(1899, 12, 30)?;
    let days = serial.floor() as i64;
    let date = epoch.checked_add_signed(Duration::days(days))?;
    Some(date.format("%Y%m%d").to_string())
}

fn parse_hire_date_cell(cell: &Data) -> Result<Option<String>, String> {
    match cell {
        Data::Empty => Ok(None),
        Data::DateTime(dt) => Ok(excel_serial_to_yyyy_mm_dd(dt.as_f64())),
        Data::Float(f) => {
            if *f >= 10_000.0 && *f <= 100_000.0 {
                Ok(excel_serial_to_yyyy_mm_dd(*f))
            } else if f.fract().abs() < f64::EPSILON && *f >= 19_500_101.0 && *f <= 21_001_231.0 {
                normalize_to_yyyy_mm_dd(&format!("{:.0}", f))
            } else {
                Err(format!("unsupported numeric date: {f}"))
            }
        }
        Data::Int(i) => {
            let s = i.to_string();
            normalize_to_yyyy_mm_dd(&s)
        }
        Data::DateTimeIso(s) | Data::String(s) => normalize_to_yyyy_mm_dd(s),
        _ => Err(format!("invalid date cell: {cell}")),
    }
}

fn parse_flag_cell(cell: &Data) -> bool {
    match cell {
        Data::Empty | Data::Error(_) => false,
        Data::Bool(b) => *b,
        Data::Int(i) => *i != 0,
        Data::Float(f) => f.is_finite() && *f != 0.0,
        Data::String(s) => {
            let raw = s.trim().to_lowercase();
            let stripped = strip_vietnamese_diacritics(s);
            matches!(
                stripped.as_str(),
                "x" | "1"
                    | "yes"
                    | "y"
                    | "true"
                    | "co"
                    | "v"
                    | "ct"
                    | "cong tac"
                    | "di cong tac"
                    | "dang cong tac"
                    | "thai san"
                    | "nghi thai san"
                    | "o xa"
                    | "tu xa"
            ) || matches!(
                raw.as_str(),
                "×" | "✕" | "✖" | "ｘ" | "✓" | "✔" | "☑" | "是" | "出差" | "產假" | "産假" | "遠端" | "駐外"
            )
        }
        _ => false,
    }
}

fn parse_ticket_count_cell(cell: &Data) -> Result<Option<u32>, String> {
    match cell {
        Data::Empty => Ok(None),
        Data::Int(i) => {
            if *i < 0 || *i > u32::MAX as i64 {
                Err(format!("invalid ticket count: {i}"))
            } else {
                Ok(Some(*i as u32))
            }
        }
        Data::Float(f) => {
            if !f.is_finite() || *f < 0.0 || f.fract().abs() > f64::EPSILON || *f > u32::MAX as f64 {
                Err(format!("invalid ticket count: {f}"))
            } else {
                Ok(Some(*f as u32))
            }
        }
        Data::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }

            trimmed
                .parse::<u32>()
                .map(Some)
                .map_err(|_| format!("invalid ticket count: {trimmed}"))
        }
        _ => Err(format!("invalid ticket count cell: {cell}")),
    }
}

/// Parses an HR employee Excel file (`.xlsx` / `.xls`).
///
/// Auto-detects the header row within the first 15 rows:
/// - `MSNV` / `Mã NV` / `employee_code` (required, preserves leading zeros)
/// - `Số phiếu` / `Tickets` / `籤數` (required, integer >= 0)
/// - `Bộ phận` / `Department` (optional, automatically fills down blank merged cells)
/// - `Họ tên` / `Full Name` (+ adjacent column for Chinese name when present)
/// - `Ngày nhận việc` / `Hire Date` (optional)
/// - `Công tác` / `Business Trip` / `出差` (optional, `x` marks true)
/// - `Thai sản` / `Maternity` / `產假` (optional, `x` marks true)
/// - `Ở xa` / `Remote` / `遠端` (optional, `x` marks true)
///
/// Duplicate `MSNV` rows are deduplicated (last occurrence wins, with a warning).
pub fn parse_employee_excel(bytes: &[u8]) -> Result<ParsedExcelResult, String> {
    let cursor = Cursor::new(bytes);
    let mut workbook = open_workbook_auto_from_rs(cursor)
        .map_err(|e| format!("Failed to read Excel file: {e}"))?;
    let sheet_names = workbook.sheet_names().to_vec();
    let Some(first_sheet) = sheet_names.first() else {
        return Err("Excel workbook contains no sheets.".to_string());
    };

    let range = workbook
        .worksheet_range(first_sheet)
        .map_err(|e| format!("Failed to read sheet '{first_sheet}': {e}"))?;

    let mut header_row: Option<usize> = None;
    let mut code_col: Option<usize> = None;
    let mut dept_col: Option<usize> = None;
    let mut name_col: Option<usize> = None;
    let mut chinese_col: Option<usize> = None;
    let mut hire_date_col: Option<usize> = None;
    let mut ticket_col: Option<usize> = None;
    let mut business_trip_col: Option<usize> = None;
    let mut maternity_col: Option<usize> = None;
    let mut remote_col: Option<usize> = None;

    for (r_idx, row) in range.rows().take(MAX_EXCEL_HEADER_SCAN_ROWS).enumerate() {
        let found_code = row.iter().position(|cell| {
            let h = strip_vietnamese_diacritics(&cell_to_trimmed_string(cell));
            matches!(
                h.as_str(),
                "msnv" | "ma nv" | "employee code" | "employeecode" | "employee_code" | "ma nhan vien"
            )
        });
        if let Some(c_idx) = found_code {
            header_row = Some(r_idx);
            code_col = Some(c_idx);
            dept_col = row.iter().position(|cell| {
                let raw = normalize_header(&cell_to_trimmed_string(cell));
                let h = strip_vietnamese_diacritics(&raw);
                h.contains("bo phan")
                    || h.contains("phong ban")
                    || h.contains("phong")
                    || h.contains("don vi")
                    || h.contains("department")
                    || h.contains("dept")
                    || h.contains("xuong")
                    || raw.contains("部門")
                    || raw.contains("單位")
                    || raw.contains("組別")
                    || matches!(h.as_str(), "bp" | "b.p" | "to")
            });
            name_col = row.iter().position(|cell| {
                let h = strip_vietnamese_diacritics(&cell_to_trimmed_string(cell));
                h.contains("ho ten") || h.contains("ho va ten") || h.contains("full name") || h.contains("fullname")
            });
            hire_date_col = row.iter().position(|cell| {
                let h = strip_vietnamese_diacritics(&cell_to_trimmed_string(cell));
                h.contains("nhan viec") || h.contains("hire date") || h.contains("hiredate") || h.contains("hire_date") || h.contains("vao lam")
            });
            ticket_col = row.iter().position(|cell| {
                let raw = normalize_header(&cell_to_trimmed_string(cell));
                let h = strip_vietnamese_diacritics(&raw);
                h.contains("so phieu")
                    || h.contains("phieu")
                    || h.contains("ticket")
                    || raw.contains("籤數")
                    || raw.contains("張數")
                    || raw.contains("票數")
            });
            business_trip_col = row.iter().position(|cell| {
                let raw = normalize_header(&cell_to_trimmed_string(cell));
                let h = strip_vietnamese_diacritics(&raw);
                h.contains("cong tac")
                    || h.contains("business trip")
                    || h.contains("c.tac")
                    || h.contains("c. tac")
                    || h == "ct"
                    || h.contains("di ct")
                    || raw.contains("出差")
            });
            maternity_col = row.iter().position(|cell| {
                let raw = normalize_header(&cell_to_trimmed_string(cell));
                let h = strip_vietnamese_diacritics(&raw);
                h.contains("thai san")
                    || h.contains("maternity")
                    || h == "ts"
                    || raw.contains("產假")
                    || raw.contains("産假")
                    || raw.contains("育嬰")
            });
            remote_col = row.iter().position(|cell| {
                let raw = normalize_header(&cell_to_trimmed_string(cell));
                let h = strip_vietnamese_diacritics(&raw);
                h.contains("o xa")
                    || h.contains("tu xa")
                    || h.contains("remote")
                    || raw.contains("遠端")
                    || raw.contains("駐外")
                    || raw.contains("外派")
            });
            // Column B (index 1) fallback when department header has an unexpected or blank label.
            if dept_col.is_none() && 1 < row.len() {
                let col_b = Some(1);
                let col_b_hdr = strip_vietnamese_diacritics(&cell_to_trimmed_string(&row[1]));
                let is_taken = col_b == code_col
                    || col_b == name_col
                    || col_b == hire_date_col
                    || col_b == ticket_col
                    || col_b == business_trip_col
                    || col_b == maternity_col
                    || col_b == remote_col;
                let is_index_col = matches!(col_b_hdr.as_str(), "stt" | "tt" | "no" | "no." | "#");
                if !is_taken && !is_index_col {
                    dept_col = col_b;
                }
            }

            if let Some(nc) = name_col {
                let next = Some(nc + 1);
                if nc + 1 < row.len()
                    && next != hire_date_col
                    && next != code_col
                    && next != dept_col
                    && next != ticket_col
                    && next != business_trip_col
                    && next != maternity_col
                    && next != remote_col
                {
                    chinese_col = next;
                }
            }

            break;
        }
    }

    let (Some(h_row), Some(c_col)) = (header_row, code_col) else {
        return Err("Could not find employee code column (MSNV / employee_code) within the first 15 rows.".to_string());
    };
    let Some(t_col) = ticket_col else {
        return Err("Could not find ticket count column (So phieu / Tickets) within the first 15 rows.".to_string());
    };

    let mut rows: Vec<ParsedEmployeeRow> = Vec::new();
    let mut index_by_code: HashMap<String, usize> = HashMap::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut last_dept = String::new();

    for (r_idx, row) in range.rows().enumerate().skip(h_row + 1) {
        let code = row.get(c_col).map(cell_to_trimmed_string).unwrap_or_default();
        if code.is_empty() {
            continue;
        }

        if let Some(dc) = dept_col {
            let dept = row.get(dc).map(cell_to_trimmed_string).unwrap_or_default();
            if !dept.is_empty() {
                last_dept = dept;
            }
        }

        let full_name = name_col
            .and_then(|nc| row.get(nc))
            .map(cell_to_trimmed_string)
            .filter(|s| !s.is_empty());
        let chinese_name = chinese_col
            .and_then(|cc| row.get(cc))
            .map(cell_to_trimmed_string)
            .filter(|s| !s.is_empty());
        let department_name = if last_dept.is_empty() {
            None
        } else {
            Some(last_dept.clone())
        };

        let hire_date = match hire_date_col.and_then(|hc| row.get(hc)) {
            Some(cell) => match parse_hire_date_cell(cell) {
                Ok(v) => v,
                Err(_) => {
                    let raw = cell_to_trimmed_string(cell);
                    if !raw.is_empty() {
                        warnings.push(format!(
                            "Row {} ({code}): invalid hire date \"{raw}\"",
                            r_idx + 1
                        ));
                    }

                    None
                }
            },
            None => None,
        };

        let ticket_count = match row.get(t_col) {
            Some(cell) => match parse_ticket_count_cell(cell) {
                Ok(Some(v)) => v,
                Ok(None) => {
                    warnings.push(format!(
                        "Row {} ({code}): missing ticket count, defaulted to 0.",
                        r_idx + 1
                    ));
                    0
                }
                Err(_) => {
                    let raw = cell_to_trimmed_string(cell);
                    warnings.push(format!(
                        "Row {} ({code}): invalid ticket count \"{raw}\", defaulted to 0.",
                        r_idx + 1
                    ));
                    0
                }
            },
            None => {
                warnings.push(format!(
                    "Row {} ({code}): missing ticket count, defaulted to 0.",
                    r_idx + 1
                ));
                0
            }
        };

        let is_business_trip = business_trip_col
            .and_then(|col| row.get(col))
            .is_some_and(parse_flag_cell);
        let is_maternity_leave = maternity_col
            .and_then(|col| row.get(col))
            .is_some_and(parse_flag_cell);
        let is_remote = remote_col
            .and_then(|col| row.get(col))
            .is_some_and(parse_flag_cell);

        let parsed_row = ParsedEmployeeRow {
            employee_code: code.clone(),
            full_name,
            chinese_name,
            department_name,
            hire_date,
            ticket_count,
            is_business_trip,
            is_maternity_leave,
            is_remote,
        };

        if let Some(&existing_idx) = index_by_code.get(&code) {
            warnings.push(format!(
                "Row {} ({code}): duplicate employee code, overwritten with latest row.",
                r_idx + 1
            ));
            rows[existing_idx] = parsed_row;
        } else {
            index_by_code.insert(code, rows.len());
            rows.push(parsed_row);
        }
    }

    Ok(ParsedExcelResult { rows, warnings })
}

pub fn export_participants_xlsx(
    session_name: &str,
    branch_name: &str,
    _cutoff_date: &str,
    pool_hash: Option<&str>,
    rows: &[ExportParticipantRow],
) -> Result<Vec<u8>, String> {
    let mut wb = Workbook::new();
    let sheet = wb.add_worksheet();
    sheet.set_name("Tickets").map_err(|e| e.to_string())?;

    let title_fmt = Format::new()
        .set_bold()
        .set_font_size(14)
        .set_font_color(Color::RGB(0x8B1A1A));
    let header_fmt = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x8B1A1A))
        .set_align(FormatAlign::Center);

    sheet
        .write_string_with_format(
            0,
            0,
            format!("DANH SÁCH PHIẾU QUAY SỐ - {session_name} ({branch_name})"),
            &title_fmt,
        )
        .map_err(|e| e.to_string())?;
    sheet
        .write_string(
            1,
            0,
            format!("Pool Hash: {}", pool_hash.unwrap_or("CHƯA CHỐT")),
        )
        .map_err(|e| e.to_string())?;

    let headers = [
        "MSNV",
        "Họ tên",
        "Tên tiếng Hoa",
        "Bộ phận",
        "Số phiếu",
        "Mã phiếu",
        "Công tác",
        "Thai sản",
        "Ở xa",
        "Trạng thái",
        "Lượt trúng",
        "Phiếu trúng",
    ];
    for (col, h) in headers.iter().enumerate() {
        sheet
            .write_string_with_format(2, col as u16, *h, &header_fmt)
            .map_err(|e| e.to_string())?;
    }

    for (idx, p) in rows.iter().enumerate() {
        let row = (idx + 3) as u32;
        sheet.write_string(row, 0, &p.employee_code).map_err(|e| e.to_string())?;
        sheet.write_string(row, 1, p.full_name.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
        sheet.write_string(row, 2, p.chinese_name.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
        sheet.write_string(row, 3, p.department_name.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
        sheet.write_number(row, 4, f64::from(p.ticket_count)).map_err(|e| e.to_string())?;
        let tickets_str = if !p.ticket_numbers.is_empty() {
            p.ticket_numbers
                .iter()
                .map(|n| format!("#{n}"))
                .collect::<Vec<_>>()
                .join(", ")
        } else if let (Some(from), Some(to)) = (p.ticket_from, p.ticket_to) {
            format!("#{from}-#{to}")
        } else {
            String::new()
        };
        sheet.write_string(row, 5, tickets_str).map_err(|e| e.to_string())?;
        sheet.write_string(row, 6, if p.is_business_trip { "X" } else { "" }).map_err(|e| e.to_string())?;
        sheet.write_string(row, 7, if p.is_maternity_leave { "X" } else { "" }).map_err(|e| e.to_string())?;
        sheet.write_string(row, 8, if p.is_remote { "X" } else { "" }).map_err(|e| e.to_string())?;
        sheet.write_string(row, 9, &p.status).map_err(|e| e.to_string())?;
        if let Some(v) = p.won_round_no {
            sheet.write_number(row, 10, f64::from(v)).map_err(|e| e.to_string())?;
        }

        if let Some(v) = p.won_ticket_no {
            sheet.write_number(row, 11, f64::from(v)).map_err(|e| e.to_string())?;
        }
    }

    let widths = [14.0, 26.0, 16.0, 22.0, 11.0, 26.0, 11.0, 11.0, 10.0, 13.0, 11.0, 11.0];
    for (col, w) in widths.iter().enumerate() {
        sheet.set_column_width(col as u16, *w).map_err(|e| e.to_string())?;
    }

    wb.save_to_buffer().map_err(|e| e.to_string())
}

pub fn export_winners_xlsx(
    session_name: &str,
    branch_name: &str,
    pool_hash: Option<&str>,
    rounds: &[ExportRoundRow],
) -> Result<Vec<u8>, String> {
    let mut wb = Workbook::new();
    let sheet = wb.add_worksheet();
    sheet.set_name("Results").map_err(|e| e.to_string())?;

    let title_fmt = Format::new()
        .set_bold()
        .set_font_size(14)
        .set_font_color(Color::RGB(0x8B1A1A));
    let header_fmt = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x8B1A1A))
        .set_align(FormatAlign::Center);

    sheet
        .write_string_with_format(
            0,
            0,
            format!("KẾT QUẢ QUAY SỐ - {session_name} ({branch_name})"),
            &title_fmt,
        )
        .map_err(|e| e.to_string())?;
    sheet
        .write_string(1, 0, format!("Pool Hash: {}", pool_hash.unwrap_or("CHƯA CHỐT")))
        .map_err(|e| e.to_string())?;

    let headers = [
        "Lượt quay",
        "Trạng thái",
        "Phiếu trúng",
        "MSNV",
        "Họ tên",
        "Tên tiếng Hoa",
        "Bộ phận",
        "Công tác",
        "Client Seed",
        "Server Seed Hash",
        "Server Seed",
        "Result Hash",
        "Thời gian",
        "Ghi chú",
    ];
    for (col, h) in headers.iter().enumerate() {
        sheet
            .write_string_with_format(2, col as u16, *h, &header_fmt)
            .map_err(|e| e.to_string())?;
    }

    for (idx, r) in rounds.iter().enumerate() {
        let row = (idx + 3) as u32;
        sheet.write_number(row, 0, f64::from(r.round_no)).map_err(|e| e.to_string())?;
        sheet.write_string(row, 1, &r.status).map_err(|e| e.to_string())?;
        if let Some(v) = r.winning_ticket_no {
            sheet.write_number(row, 2, f64::from(v)).map_err(|e| e.to_string())?;
        }

        sheet.write_string(row, 3, r.winner_employee_code.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
        sheet.write_string(row, 4, r.winner_full_name.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
        sheet.write_string(row, 5, r.winner_chinese_name.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
        sheet.write_string(row, 6, r.winner_department_name.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
        sheet.write_string(row, 7, if r.winner_is_business_trip { "X" } else { "" }).map_err(|e| e.to_string())?;
        sheet.write_string(row, 8, r.client_seed.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
        sheet.write_string(row, 9, &r.server_seed_hash).map_err(|e| e.to_string())?;
        sheet.write_string(row, 10, r.server_seed.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
        sheet.write_string(row, 11, r.result_hash.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
        sheet.write_string(row, 12, r.drawn_at.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
        sheet.write_string(row, 13, r.void_reason.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
    }

    let widths = [11.0, 14.0, 12.0, 14.0, 26.0, 16.0, 22.0, 11.0, 22.0, 32.0, 32.0, 32.0, 20.0, 20.0];
    for (col, w) in widths.iter().enumerate() {
        sheet.set_column_width(col as u16, *w).map_err(|e| e.to_string())?;
    }

    wb.save_to_buffer().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excel_roundtrip_filldown_chinese_name_and_dedup() {
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.write_string(0, 0, "DANH SÁCH NHÂN VIÊN").unwrap();
        ws.write_string(1, 0, "STT").unwrap();
        ws.write_string(1, 1, "Bộ phận").unwrap();
        ws.write_string(1, 2, "MSNV").unwrap();
        ws.write_string(1, 3, "Họ Tên").unwrap();
        ws.write_string(1, 5, "Ngày\nnhận việc").unwrap();
        ws.write_string(1, 6, "Số phiếu").unwrap();
        ws.write_string(1, 7, "Công tác").unwrap();
        ws.write_string(1, 8, "Thai sản").unwrap();
        ws.write_string(1, 9, "Ở xa").unwrap();

        ws.write_number(2, 0, 1.0).unwrap();
        ws.write_string(2, 1, "VP TỔNG").unwrap();
        ws.write_string(2, 2, "01050023").unwrap();
        ws.write_string(2, 3, "Lý Chí Vĩ").unwrap();
        ws.write_string(2, 4, "李志偉").unwrap();
        ws.write_string(2, 5, "15/05/2001").unwrap();
        ws.write_number(2, 6, 4.0).unwrap();
        ws.write_string(2, 7, "x").unwrap();

        ws.write_number(3, 0, 2.0).unwrap();
        ws.write_string(3, 1, "").unwrap(); // should fill-down "VP TỔNG"
        ws.write_string(3, 2, "25020015").unwrap();
        ws.write_string(3, 3, "Chen Wen Hsu").unwrap();
        ws.write_string(3, 4, "陳文旭").unwrap();
        ws.write_number(3, 5, 45689.0).unwrap(); // Excel serial for 2025-02-01
        ws.write_number(3, 6, 1.0).unwrap();

        // Duplicate row for 25020015 should overwrite and emit warning
        ws.write_number(4, 0, 3.0).unwrap();
        ws.write_string(4, 1, "IT").unwrap();
        ws.write_string(4, 2, "25020015").unwrap();
        ws.write_string(4, 3, "Chen Wen Hsu").unwrap();
        ws.write_string(4, 4, "陳文旭").unwrap();
        ws.write_string(4, 5, "2025-02-02").unwrap();
        ws.write_number(4, 6, 2.0).unwrap();
        ws.write_string(4, 8, "X").unwrap();
        ws.write_string(4, 9, "x").unwrap();

        let bytes = wb.save_to_buffer().unwrap();
        let parsed = parse_employee_excel(&bytes).unwrap();
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.warnings.len(), 1);

        assert_eq!(parsed.rows[0].employee_code, "01050023");
        assert_eq!(parsed.rows[0].department_name.as_deref(), Some("VP TỔNG"));
        assert_eq!(parsed.rows[0].full_name.as_deref(), Some("Lý Chí Vĩ"));
        assert_eq!(parsed.rows[0].chinese_name.as_deref(), Some("李志偉"));
        assert_eq!(parsed.rows[0].hire_date.as_deref(), Some("20010515"));
        assert_eq!(parsed.rows[0].ticket_count, 4);
        assert!(parsed.rows[0].is_business_trip);
        assert!(!parsed.rows[0].is_maternity_leave);
        assert!(!parsed.rows[0].is_remote);

        assert_eq!(parsed.rows[1].employee_code, "25020015");
        assert_eq!(parsed.rows[1].department_name.as_deref(), Some("IT"));
        assert_eq!(parsed.rows[1].hire_date.as_deref(), Some("20250202"));
        assert_eq!(parsed.rows[1].ticket_count, 2);
        assert!(!parsed.rows[1].is_business_trip);
        assert!(parsed.rows[1].is_maternity_leave);
        assert!(parsed.rows[1].is_remote);

        let export = export_participants_xlsx(
            "Tất niên 2026",
            "BD",
            "20261231",
            Some("abc"),
            &[ExportParticipantRow {
                employee_code: "01050023".into(),
                full_name: Some("Lý Chí Vĩ".into()),
                chinese_name: Some("李志偉".into()),
                department_name: Some("VP TỔNG".into()),
                hire_date: Some("20010515".into()),
                seniority_years: 25,
                ticket_count: 4,
                ticket_from: Some(1),
                ticket_to: Some(4),
                ticket_numbers: vec![3, 14, 27, 41],
                is_business_trip: true,
                is_maternity_leave: false,
                is_remote: false,
                status: "ELIGIBLE".into(),
                won_round_no: None,
                won_ticket_no: None,
            }],
        )
        .unwrap();
        assert!(!export.is_empty());
    }

    #[test]
    fn parse_column_b_department_fallback_and_book2() {
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.write_string(0, 0, "STT").unwrap();
        ws.write_string(0, 1, "").unwrap(); // blank header in column B
        ws.write_string(0, 2, "MSNV").unwrap();
        ws.write_string(0, 3, "Họ tên").unwrap();
        ws.write_string(0, 4, "Số phiếu").unwrap();

        ws.write_number(1, 0, 1.0).unwrap();
        ws.write_string(1, 1, "XƯỞNG A").unwrap();
        ws.write_string(1, 2, "1001").unwrap();
        ws.write_string(1, 3, "Nguyen Van A").unwrap();
        ws.write_number(1, 4, 2.0).unwrap();

        ws.write_number(2, 0, 2.0).unwrap();
        ws.write_string(2, 1, "").unwrap(); // fill-down from column B
        ws.write_string(2, 2, "1002").unwrap();
        ws.write_string(2, 3, "Tran Thi B").unwrap();
        ws.write_number(2, 4, 1.0).unwrap();

        let bytes = wb.save_to_buffer().unwrap();
        let parsed = parse_employee_excel(&bytes).unwrap();
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.rows[0].department_name.as_deref(), Some("XƯỞNG A"));
        assert_eq!(parsed.rows[1].department_name.as_deref(), Some("XƯỞNG A"));

        let book2_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Book2.xlsx");
        if book2_path.exists() {
            let b2_bytes = std::fs::read(&book2_path).unwrap();
            let b2 = parse_employee_excel(&b2_bytes).unwrap();
            assert!(b2.rows.len() > 1000);
            let lu = b2.rows.iter().find(|r| r.employee_code == "11040050").expect("11040050");
            assert_eq!(lu.department_name.as_deref(), Some("VP TỔNG"));
            let truc = b2.rows.iter().find(|r| r.employee_code == "20080030").expect("20080030");
            assert_eq!(truc.department_name.as_deref(), Some("VP TỔNG"));
            let chau = b2.rows.iter().find(|r| r.employee_code == "09070054").expect("09070054");
            assert_eq!(chau.department_name.as_deref(), Some("PHÁP VỤ"));
        }
    }

    #[test]
    fn parse_flag_cell_handles_common_marks_and_rejects_falsy() {
        for truthy in ["x", "X", "×", "ｘ", "✔", "có", "co\u{0301}", "công tác", "出差"] {
            assert!(
                parse_flag_cell(&Data::String(truthy.to_string())),
                "expected truthy for {truthy:?}"
            );
        }

        for falsy in ["", "0", "không", "-", "no"] {
            assert!(
                !parse_flag_cell(&Data::String(falsy.to_string())),
                "expected falsy for {falsy:?}"
            );
        }
    }

    #[test]
    fn parse_tien_giang_business_trip_06022043() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../PHIẾU BỐC THĂM Tiền Giang.xlsx");
        if !path.exists() {
            return;
        }

        let bytes = std::fs::read(&path).unwrap();
        let parsed = parse_employee_excel(&bytes).unwrap();
        let bt_count = parsed.rows.iter().filter(|r| r.is_business_trip).count();
        let mat_count = parsed.rows.iter().filter(|r| r.is_maternity_leave).count();
        let emp = parsed
            .rows
            .iter()
            .find(|r| r.employee_code == "06022043")
            .expect("06022043 should exist in Tiền Giang Excel");
        assert_eq!(emp.full_name.as_deref(), Some("Đỗ Quốc Minh"));
        assert_eq!(emp.department_name.as_deref(), Some("BP. SẢN XUẤT TS"));
        assert_eq!(emp.ticket_count, 4);
        assert!(emp.is_business_trip, "expected is_business_trip=true for 06022043, got {emp:?}");
        assert!(!emp.is_maternity_leave);
        assert!(!emp.is_remote);
        assert_eq!(bt_count, 8, "expected 8 business trip rows");
        assert_eq!(mat_count, 3, "expected 3 maternity leave rows");
    }
}
