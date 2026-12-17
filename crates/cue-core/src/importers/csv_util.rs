//! Shared CSV, timestamp, external-ID, and header normalization utilities for importers.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};

/// Parsed CSV row pairing its 1-based starting line number with cell strings.
pub type CsvRow = (usize, Vec<String>);

/// CSV parser error pairing a 1-based line number with an explanation.
pub type CsvParseError = (usize, String);

/// Parses RFC-4180 CSV text (BOM-tolerant, CRLF/LF, quoted fields & embedded newlines).
///
/// Returns 1-based starting line numbers alongside parsed cell values for each non-empty row.
pub fn parse_csv_rows(content: &str) -> Result<Vec<CsvRow>, CsvParseError> {
    let text = content.strip_prefix('\u{FEFF}').unwrap_or(content);
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut line: usize = 1;
    let mut rows: Vec<(usize, Vec<String>)> = Vec::new();

    while i < len {
        // Skip empty blank lines between rows.
        while i < len && (chars[i] == '\r' || chars[i] == '\n') {
            if chars[i] == '\r' {
                if i + 1 < len && chars[i + 1] == '\n' {
                    i += 1;
                }
                line += 1;
            } else {
                line += 1;
            }
            i += 1;
        }
        if i >= len {
            break;
        }

        let row_start_line = line;
        let mut row: Vec<String> = Vec::new();
        loop {
            let mut field = String::new();
            if i < len && chars[i] == '"' {
                // Quoted field.
                i += 1;
                loop {
                    if i >= len {
                        return Err((
                            row_start_line,
                            "unterminated quoted field in CSV".to_string(),
                        ));
                    }
                    let ch = chars[i];
                    if ch == '"' {
                        if i + 1 < len && chars[i + 1] == '"' {
                            field.push('"');
                            i += 2;
                        } else {
                            i += 1;
                            break;
                        }
                    } else {
                        if ch == '\r' {
                            if i + 1 < len && chars[i + 1] == '\n' {
                                i += 1;
                            }
                            line += 1;
                            field.push('\n');
                        } else {
                            if ch == '\n' {
                                line += 1;
                            }
                            field.push(ch);
                        }
                        i += 1;
                    }
                }
                // Ignore trailing ASCII spaces after closing quote before separator/newline.
                while i < len && chars[i] == ' ' {
                    i += 1;
                }
                if i < len && chars[i] != ',' && chars[i] != '\r' && chars[i] != '\n' {
                    return Err((
                        row_start_line,
                        "unexpected character after closing quote in CSV".to_string(),
                    ));
                }
            } else {
                // Unquoted field.
                while i < len && chars[i] != ',' && chars[i] != '\r' && chars[i] != '\n' {
                    field.push(chars[i]);
                    i += 1;
                }
            }

            row.push(field);

            if i < len && chars[i] == ',' {
                i += 1;
                if i == len {
                    // Trailing comma produces final empty cell.
                    row.push(String::new());
                    break;
                }
                if chars[i] == '\r' || chars[i] == '\n' {
                    // Trailing comma before newline produces final empty cell.
                    row.push(String::new());
                    if chars[i] == '\r' && i + 1 < len && chars[i + 1] == '\n' {
                        i += 1;
                    }
                    i += 1;
                    line += 1;
                    break;
                }
                continue;
            }

            if i < len && (chars[i] == '\r' || chars[i] == '\n') {
                if chars[i] == '\r' && i + 1 < len && chars[i + 1] == '\n' {
                    i += 1;
                }
                i += 1;
                line += 1;
            }
            break;
        }

        if row.iter().any(|cell| !cell.trim().is_empty()) {
            rows.push((row_start_line, row));
        }
    }

    Ok(rows)
}

/// Normalizes a CSV column name by lowercasing ASCII alphanumerics and stripping separators.
pub fn normalize_header_key(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Lookup index for CSV header columns tolerant of case, spaces, hyphens, and underscores.
#[derive(Debug, Clone)]
pub struct HeaderMap {
    indices: BTreeMap<String, usize>,
}

impl HeaderMap {
    /// Builds a [`HeaderMap`] from the header row cells.
    pub fn from_row(headers: &[String]) -> Self {
        let mut indices = BTreeMap::new();
        for (idx, h) in headers.iter().enumerate() {
            let key = normalize_header_key(h);
            if !key.is_empty() {
                indices.entry(key).or_insert(idx);
            }
        }
        Self { indices }
    }

    /// Returns the column index matching any candidate header name.
    pub fn col(&self, candidates: &[&str]) -> Option<usize> {
        for cand in candidates {
            let key = normalize_header_key(cand);
            if let Some(&idx) = self.indices.get(&key) {
                return Some(idx);
            }
        }
        None
    }

    /// Returns `true` when any candidate header exists.
    pub fn has_any(&self, candidates: &[&str]) -> bool {
        self.col(candidates).is_some()
    }

    /// Extracts a trimmed non-empty string cell for the first matching candidate column.
    pub fn get_str<'a>(&self, row: &'a [String], candidates: &[&str]) -> Option<&'a str> {
        let idx = self.col(candidates)?;
        row.get(idx).map(|s| s.trim()).filter(|s| !s.is_empty())
    }
}

/// Parses ISO-8601 dates/datetimes, common SQL/CSV formats, and Unix timestamps (sec/ms/us).
pub fn parse_flexible_datetime(raw: &str) -> Option<DateTime<Utc>> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("null")
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("n/a")
    {
        return None;
    }

    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Utc));
    }

    // Handle timezone-less date+time variants, optional fractional seconds.
    for fmt in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y/%m/%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            return Some(ndt.and_utc());
        }
    }

    // Handle UTC suffixes without colon like `+0000` or ` UTC`.
    if let Some(stripped) = trimmed
        .strip_suffix(" UTC")
        .or_else(|| trimmed.strip_suffix(" +0000"))
        && let Some(dt) = parse_flexible_datetime(stripped)
    {
        return Some(dt);
    }

    for fmt in ["%Y-%m-%d", "%Y/%m/%d", "%m/%d/%Y", "%d-%m-%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(trimmed, fmt) {
            return d.and_hms_opt(0, 0, 0).map(|ndt| ndt.and_utc());
        }
    }

    // Handle integer or scientific-notation Unix timestamps (seconds, ms, or microseconds).
    if let Some(num) = parse_non_negative_number(trimmed) {
        let secs = if num >= 100_000_000_000_000 {
            // Microseconds (e.g. TV Time DynamoDB exports)
            (num / 1_000_000) as i64
        } else if num >= 100_000_000_000 {
            // Milliseconds
            (num / 1_000) as i64
        } else if num >= 100_000_000 {
            // Seconds (approx >= 1973)
            num as i64
        } else {
            return None;
        };
        return DateTime::from_timestamp(secs, 0);
    }

    None
}

fn parse_non_negative_number(raw: &str) -> Option<u64> {
    if raw.bytes().all(|b| b.is_ascii_digit()) {
        return raw.parse::<u64>().ok();
    }
    let f = raw.parse::<f64>().ok()?;
    if !f.is_finite() || f < 0.0 || f > 9_000_000_000_000_000.0 {
        return None;
    }
    Some(f.round() as u64)
}

/// Parses a positive integer ID, supporting spreadsheet `.0` and scientific notation (`3.71572E+05`).
pub fn parse_positive_u64_loose(raw: &str) -> Option<u64> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return trimmed.parse::<u64>().ok().filter(|&v| v > 0);
    }
    let f = trimmed.parse::<f64>().ok()?;
    if !f.is_finite() || f <= 0.0 || f > 9_000_000_000_000_000.0 {
        return None;
    }
    let rounded = f.round();
    if (f - rounded).abs() > 1e-3 && !trimmed.contains('e') && !trimmed.contains('E') {
        return None;
    }
    let val = rounded as u64;
    (val > 0).then_some(val)
}

/// Normalizes an IMDb identifier (e.g. `tt0903747` or `https://www.imdb.com/title/tt0903747/`).
pub fn normalize_imdb_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    for (pos, _) in lower.match_indices("tt") {
        let rest = &lower[pos + 2..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && digits.len() <= 12 {
            return Some(format!("tt{digits}"));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use chrono::Datelike;

    use super::*;

    #[test]
    fn parses_csv_with_bom_quotes_newlines_and_empty_trailing_cells() {
        let input = "\u{FEFF}Name,Year,Review\r\n\"Show, \"\"The\"\"\",2024,\"Line 1\nLine 2\"\r\nOther,2022,\r\n";
        let rows = parse_csv_rows(input).expect("parse csv");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].0, 1);
        assert_eq!(rows[1].0, 2);
        assert_eq!(rows[1].1[0], "Show, \"The\"");
        assert_eq!(rows[1].1[2], "Line 1\nLine 2");
        assert_eq!(rows[2].0, 4);
        assert_eq!(rows[2].1[2], "");
    }

    #[test]
    fn parses_flexible_datetimes_and_scientific_ids() {
        let d1 = parse_flexible_datetime("2025-04-10T21:15:00.000Z").expect("iso");
        assert_eq!((d1.year(), d1.month(), d1.day()), (2025, 4, 10));

        let d2 = parse_flexible_datetime("2024/02/29").expect("date");
        assert_eq!((d2.year(), d2.month(), d2.day()), (2024, 2, 29));

        let d3 = parse_flexible_datetime("1.7000001E+15").expect("micros sci");
        assert_eq!(d3.timestamp(), 1_700_000_100);

        assert_eq!(parse_positive_u64_loose("3.71572E+05"), Some(371_572));
        assert_eq!(parse_positive_u64_loose("95396.0"), Some(95_396));
        assert_eq!(
            normalize_imdb_id("https://www.imdb.com/title/TT0903747/"),
            Some("tt0903747".to_string())
        );
    }
}
