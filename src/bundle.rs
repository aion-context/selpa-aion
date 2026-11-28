//! The signed payload.
//!
//! The archive this is read from is **rebuilt every day** whether or not a
//! word of law changed — the same trap `fedramp-aion` hits with a marketplace
//! export rewritten nightly. So the archive's identity is recorded in the
//! payload but is never the gate: the gate is the section ledger, and a run
//! that finds no section moved commits nothing, leaving the previously
//! recorded identity in place as the one that actually produced the text.
//!
//! What is signed is the ledger, a digest per section, and the derived
//! obligation index — including what the derivation could not settle. The
//! statutory text lives in `data/`, bound by those digests.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::canon;

pub const SCHEMA: &str = "selpa-aion/1";

/// Which archive build produced the text. Recorded, never gated on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivePin {
    pub name: String,
    pub bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
}

/// One operative section as signed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionRecord {
    /// `Cal. Educ. Code § 56341`.
    pub citation: String,
    /// When this version took effect — the change gate.
    pub effective: String,
    /// `Amended by Stats. 2007, Ch. 454, Sec. 17.` — names the bill behind it.
    pub history: String,
    /// Digest of the parsed content, not of the stored bytes, so a
    /// republication that changes nothing cannot look like an amendment.
    pub sha256: String,
    pub paragraphs: usize,
    pub atoms: usize,
    pub binding: usize,
    /// Designator sequences the reader could not place. Signed, so the
    /// artifact never claims a cleaner read than it achieved.
    pub unresolved: usize,
    pub unclassified_bearer: usize,
    pub bearer_ambiguous: usize,
    /// Federal law this section cites in its own text — the join to
    /// `aion-doe`, carried in the payload so it is signed rather than derived
    /// again by whoever reads it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub federal_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_force: BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_bearer: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    pub sections: usize,
    pub paragraphs: usize,
    pub atoms: usize,
    pub binding: usize,
    pub unresolved: usize,
    pub unclassified_bearer: usize,
    pub bearer_ambiguous: usize,
    pub citing_federal_law: usize,
    pub by_force: BTreeMap<String, usize>,
    pub by_bearer: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bundle {
    pub schema: String,
    pub law_code: String,
    pub part: String,
    pub biennium: String,
    pub archive: ArchivePin,
    /// The newest effective date across the part.
    pub latest_effective: String,
    pub sections: BTreeMap<String, SectionRecord>,
    pub totals: Totals,
}

impl Bundle {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let bundle: Self =
            serde_json::from_slice(bytes).context("chain payload is not a selpa-aion bundle")?;
        anyhow::ensure!(
            bundle.schema == SCHEMA,
            "chain payload declares schema `{}`, expected `{SCHEMA}`",
            bundle.schema
        );
        Ok(bundle)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let value = serde_json::to_value(self)?;
        let oversized = canon::unsafe_integers(&value);
        anyhow::ensure!(
            oversized.is_empty(),
            "refusing to sign: JCS would round these integers past 2^53 — {}",
            oversized.join(", ")
        );
        canon::canonical_bytes(&value)
    }

    pub fn digest(&self) -> Result<String> {
        Ok(canon::sha256_hex(&self.to_bytes()?))
    }

    /// The digest the gate reads: everything except which archive build the
    /// text came from. Without this projection the daily rebuild would sign a
    /// new version every morning and say nothing.
    pub fn substance_digest(&self) -> Result<String> {
        let mut value = serde_json::to_value(self)?;
        if let Some(map) = value.as_object_mut() {
            map.remove("archive");
        }
        canon::digest_value(&value)
    }

    /// Midnight UTC on the newest effective date, never the wall clock.
    pub fn pinned_timestamp(&self) -> Option<u64> {
        epoch_seconds(&self.latest_effective)
    }

    /// Sections whose text moved, plus those added and removed.
    pub fn sections_that_moved(&self, previous: &Bundle) -> Vec<String> {
        let mut moved: Vec<String> = self
            .sections
            .iter()
            .filter(|(number, record)| {
                previous
                    .sections
                    .get(*number)
                    .is_none_or(|old| old.sha256 != record.sha256)
            })
            .map(|(number, _)| number.clone())
            .collect();
        moved.extend(
            previous
                .sections
                .keys()
                .filter(|number| !self.sections.contains_key(*number))
                .cloned(),
        );
        moved.sort_by_key(|number| sort_key(number));
        moved.dedup();
        moved
    }

    /// Sections whose effective date moved — a real amendment, as opposed to a
    /// correction that changed text without one.
    pub fn newly_effective(&self, previous: &Bundle) -> Vec<String> {
        let mut moved: Vec<String> = self
            .sections
            .iter()
            .filter(|(number, record)| {
                previous
                    .sections
                    .get(*number)
                    .is_some_and(|old| old.effective != record.effective)
            })
            .map(|(number, _)| number.clone())
            .collect();
        moved.sort_by_key(|number| sort_key(number));
        moved
    }
}

/// `56341.5` sorts after `56341` and before `56342`.
pub fn sort_key(number: &str) -> (u64, String) {
    let digits: String = number.chars().take_while(char::is_ascii_digit).collect();
    (digits.parse().unwrap_or(u64::MAX), number.to_string())
}

pub fn epoch_seconds(date: &str) -> Option<u64> {
    let format = time::macros::format_description!("[year]-[month]-[day]");
    let parsed = time::Date::parse(date, format).ok()?;
    u64::try_from(parsed.midnight().assume_utc().unix_timestamp()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(sha: &str, effective: &str) -> SectionRecord {
        SectionRecord {
            citation: "Cal. Educ. Code \u{a7} 56341".into(),
            effective: effective.into(),
            history: "Amended by Stats.".into(),
            sha256: sha.into(),
            paragraphs: 1,
            atoms: 1,
            binding: 1,
            unresolved: 0,
            unclassified_bearer: 0,
            bearer_ambiguous: 0,
            federal_refs: Vec::new(),
            by_force: BTreeMap::new(),
            by_bearer: BTreeMap::new(),
        }
    }

    fn bundle(etag: &str, sections: &[(&str, &str, &str)]) -> Bundle {
        Bundle {
            schema: SCHEMA.into(),
            law_code: "EDC".into(),
            part: "30.".into(),
            biennium: "2025".into(),
            archive: ArchivePin {
                name: "pubinfo_2025.zip".into(),
                bytes: 1_218_000_000,
                etag: Some(etag.into()),
                last_modified: Some("Mon, 24 Aug 2026 04:25:48 GMT".into()),
            },
            latest_effective: "2026-07-09".into(),
            sections: sections
                .iter()
                .map(|(n, sha, eff)| ((*n).to_string(), record(sha, eff)))
                .collect(),
            totals: Totals::default(),
        }
    }

    #[test]
    fn a_bundle_round_trips_through_its_canonical_bytes() {
        let original = bundle("\"a\"", &[("56341.", "aa", "2007-10-10")]);
        assert_eq!(
            Bundle::parse(&original.to_bytes().unwrap()).unwrap(),
            original
        );
    }

    #[test]
    fn a_foreign_payload_is_refused() {
        assert!(Bundle::parse(br#"{"schema":"doe-aion/1"}"#).is_err());
    }

    #[test]
    fn the_daily_rebuild_does_not_change_the_substance_digest() {
        // The archive is rebuilt every morning. If its ETag reached the gate,
        // the chain would sign a new version daily and say nothing.
        let monday = bundle("\"monday\"", &[("56341.", "aa", "2007-10-10")]);
        let tuesday = bundle("\"tuesday\"", &[("56341.", "aa", "2007-10-10")]);
        assert_eq!(
            monday.substance_digest().unwrap(),
            tuesday.substance_digest().unwrap()
        );
        assert_ne!(monday.digest().unwrap(), tuesday.digest().unwrap());
    }

    #[test]
    fn a_changed_section_does_change_the_substance_digest() {
        let before = bundle("\"a\"", &[("56341.", "aa", "2007-10-10")]);
        let after = bundle("\"a\"", &[("56341.", "bb", "2026-01-01")]);
        assert_ne!(
            before.substance_digest().unwrap(),
            after.substance_digest().unwrap()
        );
    }

    #[test]
    fn only_sections_whose_text_moved_are_reported() {
        let before = bundle(
            "\"a\"",
            &[
                ("56341.", "aa", "2007-10-10"),
                ("56345.", "bb", "2020-01-01"),
            ],
        );
        let after = bundle(
            "\"b\"",
            &[
                ("56341.", "aa", "2007-10-10"),
                ("56345.", "cc", "2026-01-01"),
            ],
        );
        assert_eq!(after.sections_that_moved(&before), vec!["56345."]);
    }

    #[test]
    fn an_effective_date_moving_is_distinguished_from_text_moving() {
        // A correction changes text with no new effective date; an amendment
        // changes both. The report must not call the first an amendment.
        let before = bundle("\"a\"", &[("56341.", "aa", "2007-10-10")]);
        let corrected = bundle("\"b\"", &[("56341.", "bb", "2007-10-10")]);
        let amended = bundle("\"b\"", &[("56341.", "bb", "2026-01-01")]);
        let newly = corrected.newly_effective(&before);
        assert!(
            newly.is_empty(),
            "a correction must not make anything newly effective: {newly:?}"
        );
        assert_eq!(corrected.sections_that_moved(&before), vec!["56341."]);
        assert_eq!(amended.newly_effective(&before), vec!["56341."]);
    }

    #[test]
    fn added_and_removed_sections_both_count_as_movement() {
        let before = bundle("\"a\"", &[("56341.", "aa", "2007-10-10")]);
        let after = bundle("\"a\"", &[("56364.3.", "cc", "2026-01-01")]);
        assert_eq!(
            after.sections_that_moved(&before),
            vec!["56341.", "56364.3."]
        );
    }

    #[test]
    fn the_version_timestamp_is_the_effective_date_not_the_clock() {
        let b = bundle("\"a\"", &[]);
        assert_eq!(b.pinned_timestamp(), epoch_seconds("2026-07-09"));
        assert_eq!(epoch_seconds("1970-01-01"), Some(0));
        assert_eq!(epoch_seconds("whenever"), None);
    }

    #[test]
    fn decimal_sections_sort_between_their_neighbours() {
        let mut keys = [sort_key("56342."), sort_key("56341.5."), sort_key("56341.")];
        keys.sort();
        assert_eq!(
            keys.iter().map(|k| k.1.as_str()).collect::<Vec<_>>(),
            vec!["56341.", "56341.5.", "56342."]
        );
    }
}
