//! Building the bundle: read the ledger, fetch what moved, derive, compare.

use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::bundle::{ArchivePin, Bundle, SectionRecord, Totals, SCHEMA};
use crate::canon;
use crate::leginfo::{self, caml, tables::Section, Archive};
use crate::obligations;
use crate::severity::Severity;

/// Where the corpus comes from. `Live` reads the remote archive by byte range;
/// `Dir` replays what `capture` wrote, so the pipeline runs offline.
pub enum Corpus {
    Live(Box<Archive>),
    Dir(PathBuf),
}

impl Corpus {
    pub fn live(biennium: &str) -> Result<Self> {
        Ok(Self::Live(Box::new(Archive::open(biennium)?)))
    }

    pub fn dir(root: impl Into<PathBuf>) -> Self {
        Self::Dir(root.into())
    }

    fn pin(&self, biennium: &str) -> ArchivePin {
        match self {
            Self::Live(archive) => {
                let identity = archive.identity();
                ArchivePin {
                    name: archive.name.clone(),
                    bytes: identity.len,
                    etag: identity.etag.clone(),
                    last_modified: identity.last_modified.clone(),
                }
            }
            Self::Dir(root) => ArchivePin {
                name: format!("pubinfo_{biennium}.zip (replayed from {})", root.display()),
                bytes: 0,
                etag: None,
                last_modified: None,
            },
        }
    }

    fn sections(&self) -> Result<BTreeMap<String, Section>> {
        match self {
            Self::Live(archive) => archive.part(leginfo::EDC, leginfo::SPECIAL_EDUCATION),
            Self::Dir(root) => {
                let raw = std::fs::read(root.join("sections.json"))
                    .with_context(|| format!("reading {}/sections.json", root.display()))?;
                let list: Vec<Section> = serde_json::from_slice(&raw)?;
                Ok(list
                    .into_iter()
                    .map(|section| (section.number.clone(), section))
                    .collect())
            }
        }
    }

    fn content(&self, section: &Section) -> Result<caml::Content> {
        match self {
            Self::Live(archive) => archive.text(section),
            Self::Dir(root) => {
                let path = root.join("text").join(format!("{}xml", section.number));
                let raw =
                    std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
                caml::parse(&raw, &section.citation())
            }
        }
    }
}

/// How much of the part to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// Read every section.
    Full,
    /// Read only sections whose ledger row moved, carrying the rest forward.
    Incremental,
}

#[derive(Debug)]
pub struct Parsed {
    pub number: String,
    pub document: serde_json::Value,
}

#[derive(Debug)]
pub struct Plan {
    pub bundle: Bundle,
    pub parsed: Vec<Parsed>,
    pub carried: Vec<String>,
}

/// Reads Part 30 and derives everything the payload carries.
///
/// Incremental runs re-read a section only when its ledger row moved — a new
/// effective date, a different text member, or a section that was not there
/// before. Everything else is carried forward from the previous signed
/// version. A correction that changed text without touching the ledger is
/// therefore invisible until the next full read, which is the same trade
/// `aion-doe` makes and for the same reason.
pub fn build(
    corpus: &Corpus,
    biennium: &str,
    previous: Option<&Bundle>,
    read: Read,
) -> Result<Plan> {
    let sections = corpus.sections()?;
    anyhow::ensure!(
        !sections.is_empty(),
        "the section table yielded no operative sections of Part 30; \
         refusing to read that as a repealed part"
    );

    let mut records = BTreeMap::new();
    let mut parsed = Vec::new();
    let mut carried = Vec::new();
    let mut totals = Totals::default();
    let mut latest_effective = String::new();

    for (number, section) in &sections {
        if section.effective > latest_effective {
            latest_effective.clone_from(&section.effective);
        }
        let carry = match (read, previous) {
            (Read::Incremental, Some(previous)) => previous
                .sections
                .get(number)
                .filter(|record| record.effective == section.effective),
            _ => None,
        };
        let record = if let Some(record) = carry {
            carried.push(number.clone());
            record.clone()
        } else {
            let content = corpus.content(section)?;
            let (atoms, coverage) = obligations::extract(section, &content);
            let document = serde_json::to_value(&content)?;
            let mut federal_refs: Vec<String> = atoms
                .iter()
                .flat_map(|atom| atom.federal_refs.clone())
                .collect();
            federal_refs.sort();
            federal_refs.dedup();
            let record = SectionRecord {
                citation: section.citation(),
                effective: section.effective.clone(),
                history: section.history.clone(),
                sha256: canon::digest_value(&document)?,
                paragraphs: coverage.paragraphs,
                atoms: atoms.len(),
                binding: atoms.iter().filter(|a| a.force.binding()).count(),
                unresolved: content.irregularities.len(),
                unclassified_bearer: coverage.unclassified,
                bearer_ambiguous: coverage.bearer_ambiguous,
                federal_refs,
                by_force: coverage.by_force,
                by_bearer: coverage.by_bearer,
            };
            parsed.push(Parsed {
                number: number.clone(),
                document,
            });
            record
        };

        totals.sections += 1;
        totals.paragraphs += record.paragraphs;
        totals.atoms += record.atoms;
        totals.binding += record.binding;
        totals.unresolved += record.unresolved;
        totals.unclassified_bearer += record.unclassified_bearer;
        totals.bearer_ambiguous += record.bearer_ambiguous;
        if !record.federal_refs.is_empty() {
            totals.citing_federal_law += 1;
        }
        for (key, count) in &record.by_force {
            *totals.by_force.entry(key.clone()).or_insert(0) += count;
        }
        for (key, count) in &record.by_bearer {
            *totals.by_bearer.entry(key.clone()).or_insert(0) += count;
        }
        records.insert(number.clone(), record);
    }

    Ok(Plan {
        bundle: Bundle {
            schema: SCHEMA.to_string(),
            law_code: leginfo::EDC.to_string(),
            part: leginfo::SPECIAL_EDUCATION.to_string(),
            biennium: biennium.to_string(),
            archive: corpus.pin(biennium),
            latest_effective,
            sections: records,
            totals,
        },
        parsed,
        carried,
    })
}

/// What moved between two signed versions.
#[derive(Debug)]
pub struct Changes {
    pub severity: Severity,
    /// Sections whose effective date moved — real amendments.
    pub amended: Vec<String>,
    /// Sections whose text moved, amendments included.
    pub moved: Vec<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub genesis: bool,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        !self.genesis && self.moved.is_empty() && self.added.is_empty() && self.removed.is_empty()
    }
}

pub fn compare(current: &Bundle, previous: Option<&Bundle>) -> Result<Changes> {
    let Some(previous) = previous else {
        return Ok(Changes {
            severity: Severity::Major,
            amended: Vec::new(),
            moved: current.sections.keys().cloned().collect(),
            added: current.sections.keys().cloned().collect(),
            removed: Vec::new(),
            genesis: true,
        });
    };

    let added: Vec<String> = current
        .sections
        .keys()
        .filter(|number| !previous.sections.contains_key(*number))
        .cloned()
        .collect();
    let removed: Vec<String> = previous
        .sections
        .keys()
        .filter(|number| !current.sections.contains_key(*number))
        .cloned()
        .collect();
    let amended = current.newly_effective(previous);
    let moved = current.sections_that_moved(previous);

    let severity = if !amended.is_empty() || !added.is_empty() || !removed.is_empty() {
        Severity::Major
    } else if !moved.is_empty() {
        // Text changed with no new effective date behind it.
        Severity::Minor
    } else if current.substance_digest()? != previous.substance_digest()? {
        Severity::Routine
    } else if current.archive != previous.archive {
        // The archive was rebuilt, as it is every morning, and nothing in
        // Part 30 moved. Nothing here is worth a version.
        Severity::Metadata
    } else {
        Severity::None
    };

    Ok(Changes {
        severity,
        amended,
        moved,
        added,
        removed,
        genesis: false,
    })
}

/// Writes the reviewable per-section JSON the payload's digests bind.
pub fn write_data(plan: &Plan, data_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let expected: std::collections::BTreeSet<String> = plan
        .bundle
        .sections
        .keys()
        .map(|number| format!("{number}json"))
        .collect();
    for parsed in &plan.parsed {
        std::fs::write(
            data_dir.join(format!("{}json", parsed.number)),
            canon::canonical_bytes(&parsed.document)?,
        )?;
    }
    // A section that stopped being operative must not linger, or the committed
    // tree claims law that is no longer in force.
    for entry in std::fs::read_dir(data_dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if std::path::Path::new(&name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            && !expected.contains(&name)
        {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}
