//! Parsing California's legislative table dumps.
//!
//! The `.dat` members are tab-delimited rows whose text fields are wrapped in
//! backticks rather than quotes, with unquoted `NULL` for absent values and
//! unquoted timestamps. `LAW_SECTION_TBL` is the one that matters: it holds
//! every version of every code section, with the date it took effect and a
//! flag for whether it is the operative one.
//!
//! That makes it the same shape as eCFR's amendment ledger — a per-section
//! record of when the text last moved — which is what lets a run fetch only
//! the sections that changed.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One version of one code section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    /// `EDC56341.200745417` — unique per version, not per section.
    pub id: String,
    /// `EDC` for the Education Code.
    pub law_code: String,
    /// `56341.` as published, trailing period included.
    pub number: String,
    /// When this version took effect. The change gate.
    pub effective: String,
    /// `Amended by Stats. 2007, Ch. 454, Sec. 17. Effective October 10, 2007.`
    pub history: String,
    /// The archive member holding this version's text.
    pub lob: String,
    /// Whether this is the operative version.
    pub active: bool,
    pub division: Option<String>,
    pub title: Option<String>,
    pub part: Option<String>,
    pub chapter: Option<String>,
    pub article: Option<String>,
}

impl Section {
    /// `56341.` → `56341`, so a citation reads the way a person writes it.
    pub fn citation(&self) -> String {
        format!(
            "{} \u{a7} {}",
            match self.law_code.as_str() {
                "EDC" => "Cal. Educ. Code",
                other => other,
            },
            self.number.trim_end_matches('.')
        )
    }

    /// Sorts `56341.5` after `56341` and before `56342`.
    pub fn sort_key(&self) -> (u64, String) {
        let digits: String = self
            .number
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        (digits.parse().unwrap_or(u64::MAX), self.number.clone())
    }
}

/// Strips the backticks California wraps text fields in; `NULL` becomes absent.
fn field(raw: &str) -> Option<String> {
    let trimmed = raw.trim_end_matches('\r');
    if trimmed == "NULL" || trimmed.is_empty() {
        return None;
    }
    Some(
        trimmed
            .strip_prefix('`')
            .and_then(|v| v.strip_suffix('`'))
            .unwrap_or(trimmed)
            .to_string(),
    )
}

/// Column positions in `LAW_SECTION_TBL`, named from observed content. The
/// dump ships no header row, so a shift here would silently mislabel every
/// section; [`parse`] therefore rejects rows of unexpected width rather than
/// indexing into whatever arrives.
const COLUMNS: usize = 18;
const ID: usize = 0;
const LAW_CODE: usize = 1;
const NUMBER: usize = 2;
const EFFECTIVE: usize = 6;
const DIVISION: usize = 8;
const TITLE: usize = 9;
const PART: usize = 10;
const CHAPTER: usize = 11;
const ARTICLE: usize = 12;
const HISTORY: usize = 13;
const LOB: usize = 14;
const ACTIVE: usize = 15;

/// Every version of every section, keyed by version id.
pub fn parse(data: &[u8]) -> Result<Vec<Section>> {
    let text = String::from_utf8_lossy(data);
    let mut sections = Vec::new();
    let mut malformed = 0usize;
    for line in text.split('\n') {
        if line.trim().is_empty() {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() != COLUMNS {
            malformed += 1;
            continue;
        }
        let Some(id) = field(cells[ID]) else {
            malformed += 1;
            continue;
        };
        sections.push(Section {
            id,
            law_code: field(cells[LAW_CODE]).unwrap_or_default(),
            number: field(cells[NUMBER]).unwrap_or_default(),
            effective: field(cells[EFFECTIVE])
                .unwrap_or_default()
                .split(' ')
                .next()
                .unwrap_or_default()
                .to_string(),
            history: field(cells[HISTORY]).unwrap_or_default(),
            lob: field(cells[LOB]).unwrap_or_default(),
            active: field(cells[ACTIVE]).as_deref() == Some("Y"),
            division: field(cells[DIVISION]),
            title: field(cells[TITLE]),
            part: field(cells[PART]),
            chapter: field(cells[CHAPTER]),
            article: field(cells[ARTICLE]),
        });
    }
    anyhow::ensure!(
        !sections.is_empty(),
        "LAW_SECTION_TBL parsed to nothing across {malformed} unusable rows; \
         refusing to read that as an empty code"
    );
    Ok(sections)
}

/// The operative version of each section in one code and part.
///
/// A section can carry several rows — § 56341 has four — and only the active
/// one states current law. Taking the newest effective date instead would pick
/// up a version enacted with a future operative date.
pub fn operative(sections: &[Section], law_code: &str, part: &str) -> BTreeMap<String, Section> {
    let mut current: BTreeMap<String, Section> = BTreeMap::new();
    for section in sections {
        if section.law_code != law_code || section.part.as_deref() != Some(part) || !section.active
        {
            continue;
        }
        match current.get(&section.number) {
            Some(existing) if existing.effective >= section.effective => {}
            _ => {
                current.insert(section.number.clone(), section.clone());
            }
        }
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped exactly like the real dump, including the trailing columns.
    #[allow(clippy::uninlined_format_args)]
    fn row(number: &str, effective: &str, part: &str, active: &str, lob: &str) -> String {
        format!(
            "`EDC{n}.{e}`\t`EDC`\t`{n}`\t`2007`\t`454`\t`17`\t{e} 00:00:00\t\
             `id_x`\t`4.`\t`2.`\t`{p}.`\t`4.`\t`3.`\t`Amended by Stats.`\t{lob}\t`{a}`\t\
             `LEG_ESI`\t2026-07-18 01:00:29",
            n = number,
            e = effective,
            p = part,
            a = active,
            lob = lob
        )
    }

    fn dump(rows: &[String]) -> Vec<u8> {
        rows.join("\n").into_bytes()
    }

    #[test]
    fn backticked_fields_and_bare_timestamps_both_parse() {
        let parsed = parse(&dump(&[row("56341.", "2007-10-10", "30", "Y", "L_1.lob")])).unwrap();
        assert_eq!(parsed.len(), 1);
        let s = &parsed[0];
        assert_eq!(s.law_code, "EDC");
        assert_eq!(s.number, "56341.");
        assert_eq!(s.effective, "2007-10-10", "the time of day is dropped");
        assert_eq!(s.lob, "L_1.lob");
        assert_eq!(s.part.as_deref(), Some("30."));
        assert!(s.active);
    }

    #[test]
    fn null_becomes_absent_rather_than_the_string_null() {
        let mut cells: Vec<String> = row("56341.", "2007-10-10", "30", "Y", "L_1.lob")
            .split('\t')
            .map(ToString::to_string)
            .collect();
        cells[TITLE] = "NULL".into();
        let parsed = parse(&dump(&[cells.join("\t")])).unwrap();
        assert_eq!(parsed[0].title, None);
    }

    #[test]
    fn a_row_of_the_wrong_width_is_skipped_not_misread() {
        // A column shift would relabel every field. Better to lose the row.
        let good = row("56341.", "2007-10-10", "30", "Y", "L_1.lob");
        let short = "`EDC1.`\t`EDC`\t`1.`".to_string();
        let parsed = parse(&dump(&[good, short])).unwrap();
        assert_eq!(parsed.len(), 1);
    }

    #[test]
    fn a_dump_of_only_junk_is_an_error_not_an_empty_code() {
        assert!(parse(b"garbage\nmore garbage").is_err());
    }

    #[test]
    fn the_operative_version_is_the_active_one_not_the_newest() {
        // 56341 has four rows; a superseded one can carry a later effective
        // date than the operative version if it was enacted and then repealed.
        let rows = vec![
            row("56341.", "2007-10-10", "30", "Y", "current.lob"),
            row("56341.", "2019-01-01", "30", "N", "superseded.lob"),
            row("56341.", "1998-01-01", "30", "N", "older.lob"),
        ];
        let parsed = parse(&dump(&rows)).unwrap();
        let live = operative(&parsed, "EDC", "30.");
        assert_eq!(live.len(), 1);
        assert_eq!(live["56341."].lob, "current.lob");
    }

    #[test]
    fn only_the_requested_code_and_part_are_returned() {
        let rows = vec![
            row("56341.", "2007-10-10", "30", "Y", "sped.lob"),
            row("17000.", "2007-10-10", "10", "Y", "other.lob"),
        ];
        let parsed = parse(&dump(&rows)).unwrap();
        let live = operative(&parsed, "EDC", "30.");
        assert_eq!(live.keys().collect::<Vec<_>>(), vec!["56341."]);
    }

    #[test]
    fn citations_read_the_way_a_person_writes_them() {
        let parsed = parse(&dump(&[row("56341.", "2007-10-10", "30", "Y", "L.lob")])).unwrap();
        assert_eq!(parsed[0].citation(), "Cal. Educ. Code \u{a7} 56341");
    }

    #[test]
    fn decimal_sections_sort_between_their_neighbours() {
        let mut keys = [
            parse(&dump(&[row("56342.", "2007-01-01", "30", "Y", "a.lob")])).unwrap()[0].sort_key(),
            parse(&dump(&[row("56341.5.", "2007-01-01", "30", "Y", "b.lob")])).unwrap()[0]
                .sort_key(),
            parse(&dump(&[row("56341.", "2007-01-01", "30", "Y", "c.lob")])).unwrap()[0].sort_key(),
        ];
        keys.sort();
        assert_eq!(
            keys.iter().map(|k| k.1.as_str()).collect::<Vec<_>>(),
            vec!["56341.", "56341.5.", "56342."]
        );
    }
}
