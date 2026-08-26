//! California legislative data: the Education Code, read out of a 1.16 GB
//! archive a few kilobytes at a time.

pub mod caml;
pub mod paragraph;
pub mod tables;

use anyhow::{Context, Result};
use std::collections::BTreeMap;

use crate::remote_zip::{Identity, RemoteZip, Source};
use tables::Section;

const BASE: &str = "https://downloads.leginfo.legislature.ca.gov";
const AGENT: &str = "selpa-aion (+https://github.com/aion-context/selpa-aion)";

/// The Education Code.
pub const EDC: &str = "EDC";
/// Part 30 — Special Education Programs, Cal. Educ. Code §§ 56000–56865.
pub const SPECIAL_EDUCATION: &str = "30.";

/// The four members that carry the codes. Everything else in the archive is
/// bills, analyses and votes — 201,657 entries this never touches.
pub const SECTION_TABLE: &str = "LAW_SECTION_TBL.dat";

/// A biennium archive. `pubinfo_load.zip` looks like the obvious entry point
/// and is a trap: it is 0 bytes and has not moved since 2021. The daily files
/// (`pubinfo_daily_Mon.zip` …) rotate by weekday and carry bills only — no
/// `LAW_SECTION_TBL` — so the biennium file is the one that holds the codes.
pub struct Archive {
    zip: RemoteZip,
    pub name: String,
}

impl Archive {
    pub fn open(biennium: &str) -> Result<Self> {
        let name = format!("pubinfo_{biennium}.zip");
        let zip = RemoteZip::open(Source::http(format!("{BASE}/{name}"), AGENT))
            .with_context(|| format!("opening {name}"))?;
        anyhow::ensure!(
            zip.entry(SECTION_TABLE).is_some(),
            "{name} has no {SECTION_TABLE}; it is not a biennium archive \
             (the daily files carry bills only)"
        );
        Ok(Self { zip, name })
    }

    /// Replay from an archive already on disk, so the logic runs offline.
    pub fn from_bytes(name: &str, bytes: Vec<u8>) -> Result<Self> {
        Ok(Self {
            zip: RemoteZip::open(Source::Bytes(bytes))?,
            name: name.to_string(),
        })
    }

    pub fn identity(&self) -> &Identity {
        &self.zip.identity
    }

    pub fn members(&self) -> usize {
        self.zip.len()
    }

    /// What reading the section table costs, against the whole archive.
    pub fn section_table_cost(&self) -> (u64, u64) {
        (self.zip.cost(&[SECTION_TABLE]), self.zip.identity.len)
    }

    /// Every version of every section in the archive.
    pub fn sections(&self) -> Result<Vec<Section>> {
        tables::parse(&self.zip.read(SECTION_TABLE)?)
    }

    /// The operative sections of one code and part, keyed by section number.
    pub fn part(&self, law_code: &str, part: &str) -> Result<BTreeMap<String, Section>> {
        Ok(tables::operative(&self.sections()?, law_code, part))
    }

    /// The raw CAML bytes for one section, as stored.
    pub fn raw_text(&self, section: &Section) -> Result<Vec<u8>> {
        anyhow::ensure!(
            !section.lob.is_empty(),
            "{} carries no text member",
            section.citation()
        );
        self.zip
            .read(&section.lob)
            .with_context(|| format!("reading {} for {}", section.lob, section.citation()))
    }

    /// One section's text, fetched by the range its row points at.
    pub fn text(&self, section: &Section) -> Result<caml::Content> {
        anyhow::ensure!(
            !section.lob.is_empty(),
            "{} carries no text member",
            section.citation()
        );
        let raw = self
            .zip
            .read(&section.lob)
            .with_context(|| format!("reading {} for {}", section.lob, section.citation()))?;
        caml::parse(&raw, &section.citation())
    }

    /// What one section's text costs to fetch.
    pub fn text_cost(&self, section: &Section) -> u64 {
        self.zip.cost(&[section.lob.as_str()])
    }
}
