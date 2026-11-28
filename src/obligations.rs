//! Deriving obligation atoms from California statutory prose.
//!
//! The engine is the one `aion-doe` uses on 34 CFR — read the modal, take the
//! subject nearest it, inherit from a lead-in, exclude definitions, report
//! whatever cannot be settled. What changes is the vocabulary, and it changes
//! more than it looks:
//!
//! - **`shall` is the workhorse.** Federal regulations were rewritten into
//!   `must` decades ago; the California Education Code was not. In Part 30
//!   `shall` outnumbers `must` heavily, so a reader tuned on the CFR would
//!   report a body of law with almost no obligations in it.
//! - **The actors are different people.** There is no Secretary and no
//!   institution here. There is a local educational agency, a SELPA, a county
//!   office, the State Board, the Superintendent, an IEP team, a parent, and —
//!   in California's own words — an *individual with exceptional needs*.
//! - **`may not` is still a prohibition**, and `shall not` joins it.
//!
//! One limitation this vocabulary makes visible more than the federal one did:
//! California writes duties onto **disjunctive subjects**. Ed Code § 56156 says
//! "a … regional center for the developmentally disabled, or public agency
//! shall …", and the duty falls on all of them. The nearest-the-modal rule
//! reports the last, which is arbitrary, so every such atom is flagged
//! `bearer_ambiguous` — 250 of 1,932 in Part 30 — and the choice is visible
//! rather than trusted.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::leginfo::caml::{Content, Paragraph};
use crate::leginfo::tables::Section;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Force {
    May,
    Should,
    Must,
    MustNot,
}

impl Force {
    pub fn label(self) -> &'static str {
        match self {
            Self::May => "MAY",
            Self::Should => "SHOULD",
            Self::Must => "MUST",
            Self::MustNot => "MUST NOT",
        }
    }

    pub fn binding(self) -> bool {
        matches!(self, Self::Must | Self::MustNot)
    }
}

/// Who the duty falls on, in California's vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bearer {
    /// A school district, county office, or charter acting as an LEA.
    LocalAgency,
    /// The Special Education Local Plan Area itself, or its administrative
    /// unit or responsible local agency.
    Selpa,
    CountyOffice,
    /// The State Board of Education.
    StateBoard,
    /// The State Superintendent of Public Instruction.
    Superintendent,
    /// The California Department of Education.
    Department,
    IepTeam,
    /// The child. California says "individual with exceptional needs".
    Student,
    Parent,
    /// A nonpublic, nonsectarian school or agency under contract.
    NonpublicSchool,
    /// A regional center, for Part C and related services.
    RegionalCenter,
    ChartetSchool,
    /// A hearing officer or administrative law judge in a due process matter.
    HearingOfficer,
    /// A community advisory committee, task force, or similar body. Part 30
    /// requires every SELPA to have one (§§ 56190–56194), and gives it duties.
    AdvisoryCommittee,
    /// A program specialist or resource specialist — Part 30 assigns duties to
    /// the role, not only to the agency employing it (§§ 56362, 56368).
    Specialist,
    /// The Commission on Teacher Credentialing.
    Commission,
    /// No pattern matched. Reported, never defaulted.
    Unclassified,
}

impl Bearer {
    pub fn label(self) -> &'static str {
        match self {
            Self::LocalAgency => "local educational agency",
            Self::Selpa => "SELPA",
            Self::CountyOffice => "county office of education",
            Self::StateBoard => "State Board of Education",
            Self::Superintendent => "Superintendent",
            Self::Department => "Department of Education",
            Self::IepTeam => "IEP team",
            Self::Student => "individual with exceptional needs",
            Self::Parent => "parent or guardian",
            Self::NonpublicSchool => "nonpublic school or agency",
            Self::RegionalCenter => "regional center",
            Self::ChartetSchool => "charter school",
            Self::HearingOfficer => "hearing officer",
            Self::AdvisoryCommittee => "advisory committee",
            Self::Specialist => "program or resource specialist",
            Self::Commission => "Commission on Teacher Credentialing",
            Self::Unclassified => "unclassified",
        }
    }
}

/// Longest form first within each actor, so `local educational agency` is not
/// swallowed by `agency` and `special education local plan area` is not read
/// as an LEA.
const BEARER_PATTERNS: &[(&str, Bearer)] = &[
    ("special education local plan areas", Bearer::Selpa),
    ("special education local plan area", Bearer::Selpa),
    ("local plan areas", Bearer::Selpa),
    ("local plan area", Bearer::Selpa),
    ("administrative unit", Bearer::Selpa),
    ("responsible local agency", Bearer::Selpa),
    ("selpa", Bearer::Selpa),
    ("local educational agency", Bearer::LocalAgency),
    ("local education agency", Bearer::LocalAgency),
    ("school district", Bearer::LocalAgency),
    ("district of residence", Bearer::LocalAgency),
    ("district", Bearer::LocalAgency),
    ("county office of education", Bearer::CountyOffice),
    ("county superintendent", Bearer::CountyOffice),
    ("county office", Bearer::CountyOffice),
    ("state board", Bearer::StateBoard),
    ("superintendent", Bearer::Superintendent),
    ("department", Bearer::Department),
    ("individualized education program team", Bearer::IepTeam),
    ("iep team", Bearer::IepTeam),
    ("individual with exceptional needs", Bearer::Student),
    ("individuals with exceptional needs", Bearer::Student),
    ("pupil", Bearer::Student),
    ("child", Bearer::Student),
    ("student", Bearer::Student),
    ("parent", Bearer::Parent),
    ("guardian", Bearer::Parent),
    ("nonpublic, nonsectarian school", Bearer::NonpublicSchool),
    ("nonpublic school", Bearer::NonpublicSchool),
    ("nonpublic agency", Bearer::NonpublicSchool),
    ("regional center", Bearer::RegionalCenter),
    ("charter school", Bearer::ChartetSchool),
    ("hearing officer", Bearer::HearingOfficer),
    ("administrative law judge", Bearer::HearingOfficer),
    ("community advisory committee", Bearer::AdvisoryCommittee),
    ("advisory committee", Bearer::AdvisoryCommittee),
    ("advisory commission", Bearer::AdvisoryCommittee),
    ("task force", Bearer::AdvisoryCommittee),
    ("commission on teacher credentialing", Bearer::Commission),
    ("program specialist", Bearer::Specialist),
    ("program specialists", Bearer::Specialist),
    ("resource specialist", Bearer::Specialist),
    ("resource specialists", Bearer::Specialist),
    ("public agency", Bearer::LocalAgency),
    ("public agencies", Bearer::LocalAgency),
    ("governing board", Bearer::LocalAgency),
];

/// Longest first, so `shall not` is never read as `shall`.
const FORCE_PATTERNS: &[(&str, Force)] = &[
    ("is prohibited from", Force::MustNot),
    ("are prohibited from", Force::MustNot),
    ("shall not", Force::MustNot),
    ("must not", Force::MustNot),
    ("may not", Force::MustNot),
    ("is required to", Force::Must),
    ("are required to", Force::Must),
    ("shall", Force::Must),
    ("must", Force::Must),
    ("should", Force::Should),
    ("may", Force::May),
];

const CONDITIONS: &[&str] = &["only if", "only when", "only to the extent", "unless"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Atom {
    /// `Cal. Educ. Code § 56341(b)(1)`.
    pub citation: String,
    /// `56341.`
    pub section: String,
    pub force: Force,
    pub bearer: Bearer,
    pub subject: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub conditioned: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inherited: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bearer_ambiguous: bool,
    /// Federal citations the paragraph makes in its own text. Ed Code refers
    /// to 34 CFR and to the U.S. Code constantly, and those references are the
    /// join to the federal half of the same obligation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub federal_refs: Vec<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    pub paragraphs: usize,
    pub atoms: usize,
    pub inherited: usize,
    pub definitions_skipped: usize,
    pub unclassified: usize,
    pub bearer_ambiguous: usize,
    pub with_federal_refs: usize,
    pub by_force: BTreeMap<String, usize>,
    pub by_bearer: BTreeMap<String, usize>,
}

/// Word-boundary search, so `may` does not fire inside `maybe`.
fn find_word(haystack: &str, needle: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(offset) = haystack[from..].find(needle) {
        let at = from + offset;
        let before_ok = at == 0
            || !haystack[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '-');
        let after = at + needle.len();
        let after_ok = after >= haystack.len()
            || !haystack[after..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '-');
        if before_ok && after_ok {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// ASCII-only folding, so byte offsets stay valid against the original text —
/// California prose is full of curly apostrophes and en dashes.
fn detect(text: &str) -> Option<(Force, String, bool)> {
    let lower = text.to_ascii_lowercase();
    debug_assert_eq!(lower.len(), text.len());
    let (at, force, width) = FORCE_PATTERNS
        .iter()
        .filter_map(|(pattern, force)| {
            find_word(&lower, pattern).map(|at| (at, *force, pattern.len()))
        })
        .min_by_key(|(at, _, width)| (*at, std::cmp::Reverse(*width)))?;
    let subject = subject_phrase(&text[..at]);
    let tail = &lower[at + width..];
    let conditioned = force == Force::May && CONDITIONS.iter().any(|m| tail.contains(m));
    Some((force, subject, conditioned))
}

fn subject_phrase(before: &str) -> String {
    let start = before
        .char_indices()
        .rev()
        .find(|(_, c)| matches!(c, '.' | ';' | ':' | '\u{2014}'))
        .map_or(0, |(at, c)| at + c.len_utf8());
    before[start..]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

pub fn classify_bearer(subject: &str) -> Bearer {
    classify(subject).0
}

fn classify(subject: &str) -> (Bearer, bool) {
    let lower = subject.to_ascii_lowercase();
    let found: Vec<(usize, usize, Bearer)> = BEARER_PATTERNS
        .iter()
        .filter_map(|(pattern, bearer)| {
            find_word(&lower, pattern).map(|at| (at, at + pattern.len(), *bearer))
        })
        .collect();
    // A match inside another match is part of it, not a rival actor:
    // `special education local plan area` contains `local plan area`.
    let outer: Vec<(usize, usize, Bearer)> = found
        .iter()
        .copied()
        .filter(|(start, end, _)| {
            !found
                .iter()
                .any(|(s, e, _)| (s, e) != (start, end) && s <= start && end <= e)
        })
        .collect();
    let Some((_, _, bearer)) = outer.iter().copied().max_by_key(|(start, _, _)| *start) else {
        return (Bearer::Unclassified, false);
    };
    let distinct: std::collections::BTreeSet<Bearer> = outer.iter().map(|(_, _, b)| *b).collect();
    (bearer, distinct.len() > 1)
}

/// Federal references the paragraph makes in its own text.
///
/// This is the join. Ed Code § 56341(c) says "Sections 300.308 and 300.310 of
/// Title 34 of the Code of Federal Regulations" — the state obligation and the
/// federal one are the same duty, and the statute says so.
pub fn federal_refs(text: &str) -> Vec<String> {
    let mut refs = Vec::new();
    let lower = text.to_ascii_lowercase();

    // `Section(s) 300.308 and 300.310 of Title 34 of the Code of Federal Regulations`
    if lower.contains("code of federal regulations") || lower.contains("c.f.r") {
        for token in text.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
            let trimmed = token.trim_matches('.');
            if let Some((part, _)) = trimmed.split_once('.') {
                if part.len() == 3 && trimmed.len() > part.len() + 1 {
                    refs.push(format!("34 CFR {trimmed}"));
                }
            }
        }
    }
    // `20 U.S.C. Sec. 1400 et seq.`
    if lower.contains("u.s.c") {
        let mut rest = text;
        while let Some(at) = rest.to_ascii_lowercase().find("u.s.c") {
            let tail = &rest[at..];
            let number: String = tail
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(char::is_ascii_digit)
                .collect();
            if !number.is_empty() {
                refs.push(format!("20 U.S.C. {number}"));
            }
            rest = &tail[5.min(tail.len())..];
        }
    }
    refs.sort();
    refs.dedup();
    refs
}

/// A definition, not a duty.
fn is_definition(section_heading_is_definitions: bool, paragraph: &Paragraph) -> bool {
    if section_heading_is_definitions {
        return true;
    }
    let lower = paragraph.text.to_ascii_lowercase();
    ["means", "has the same meaning as"].iter().any(|marker| {
        find_word(&lower, marker).is_some_and(|at| lower[..at].split_whitespace().count() <= 12)
    })
}

fn ancestor_lead_in(paragraphs: &[Paragraph], index: usize) -> Option<&Paragraph> {
    let path = &paragraphs[index].path;
    for candidate in paragraphs[..index].iter().rev() {
        if candidate.path.len() >= path.len() || !path.starts_with(&candidate.path) {
            continue;
        }
        let trimmed = candidate.text.trim_end();
        let introduces = trimmed.ends_with('\u{2014}')
            || trimmed.ends_with(':')
            || trimmed.ends_with("that")
            || trimmed.ends_with("following");
        return introduces.then_some(candidate);
    }
    None
}

fn lead_in(paragraphs: &[Paragraph], index: usize) -> Option<(Force, String, bool)> {
    detect(&ancestor_lead_in(paragraphs, index)?.text)
}

/// Derives the obligations one section states.
pub fn extract(section: &Section, content: &Content) -> (Vec<Atom>, Coverage) {
    let mut atoms = Vec::new();
    let mut coverage = Coverage::default();
    // Ed Code marks definition sections in the history line and by their
    // content; §§ 56020–56035 are the definitional block of Part 30.
    let definitions = section.history.to_ascii_lowercase().contains("definitions");

    for (index, paragraph) in content.paragraphs.iter().enumerate() {
        coverage.paragraphs += 1;
        if is_definition(definitions, paragraph) {
            coverage.definitions_skipped += 1;
            continue;
        }
        let (force, mut subject, conditioned, inherited) = match detect(&paragraph.text) {
            Some((force, subject, conditioned)) => (force, subject, conditioned, false),
            None => match lead_in(&content.paragraphs, index) {
                Some((force, subject, conditioned)) => (force, subject, conditioned, true),
                None => continue,
            },
        };
        if subject.trim().is_empty() {
            if let Some(ancestor) = ancestor_lead_in(&content.paragraphs, index) {
                subject = ancestor
                    .text
                    .trim_end_matches(['\u{2014}', ':'])
                    .trim()
                    .to_string();
            }
        }
        let (bearer, bearer_ambiguous) = classify(&subject);
        let refs = federal_refs(&paragraph.text);

        if bearer == Bearer::Unclassified {
            coverage.unclassified += 1;
        }
        if bearer_ambiguous {
            coverage.bearer_ambiguous += 1;
        }
        if inherited {
            coverage.inherited += 1;
        }
        if !refs.is_empty() {
            coverage.with_federal_refs += 1;
        }
        *coverage
            .by_force
            .entry(force.label().to_string())
            .or_insert(0) += 1;
        *coverage
            .by_bearer
            .entry(bearer.label().to_string())
            .or_insert(0) += 1;

        atoms.push(Atom {
            citation: paragraph.citation.clone(),
            section: section.number.clone(),
            force,
            bearer,
            subject,
            conditioned,
            inherited,
            bearer_ambiguous,
            federal_refs: refs,
            text: paragraph.text.clone(),
        });
    }
    coverage.atoms = atoms.len();
    (atoms, coverage)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paragraph(path: &[&str], text: &str) -> Paragraph {
        Paragraph {
            path: path.iter().map(ToString::to_string).collect(),
            citation: format!("Cal. Educ. Code \u{a7} 56341({})", path.join(")(")),
            continuation: false,
            text: text.to_string(),
        }
    }

    fn section(history: &str) -> Section {
        Section {
            id: "EDC56341.2007".into(),
            law_code: "EDC".into(),
            number: "56341.".into(),
            effective: "2007-10-10".into(),
            history: history.into(),
            lob: "L.lob".into(),
            active: true,
            division: None,
            title: None,
            part: Some("30.".into()),
            chapter: None,
            article: None,
        }
    }

    fn content(paragraphs: Vec<Paragraph>) -> Content {
        Content {
            paragraphs,
            irregularities: Vec::new(),
        }
    }

    #[test]
    fn shall_binds_because_california_never_moved_to_must() {
        let (force, _, _) =
            detect("Each meeting shall be conducted by an individualized education program team.")
                .unwrap();
        assert_eq!(force, Force::Must, "a CFR-tuned reader would miss this");
    }

    #[test]
    fn shall_not_and_may_not_are_both_prohibitions() {
        assert_eq!(
            detect("The local educational agency shall not charge a fee.")
                .unwrap()
                .0,
            Force::MustNot
        );
        assert_eq!(
            detect("A parent may not be denied the opportunity to participate.")
                .unwrap()
                .0,
            Force::MustNot
        );
    }

    #[test]
    fn californias_actors_are_recognised() {
        assert_eq!(
            classify_bearer("The local educational agency"),
            Bearer::LocalAgency
        );
        assert_eq!(
            classify_bearer("A special education local plan area"),
            Bearer::Selpa,
            "the longest form wins, not the `local plan area` inside it"
        );
        assert_eq!(
            classify_bearer("The individualized education program team"),
            Bearer::IepTeam
        );
        assert_eq!(
            classify_bearer("An individual with exceptional needs"),
            Bearer::Student
        );
        assert_eq!(
            classify_bearer("The county office of education"),
            Bearer::CountyOffice
        );
        assert_eq!(
            classify_bearer("A nonpublic, nonsectarian school"),
            Bearer::NonpublicSchool
        );
    }

    #[test]
    fn part_30s_own_bodies_and_roles_are_recognised() {
        assert_eq!(
            classify_bearer("The community advisory committee"),
            Bearer::AdvisoryCommittee
        );
        assert_eq!(classify_bearer("A program specialist"), Bearer::Specialist);
        assert_eq!(classify_bearer("Each public agency"), Bearer::LocalAgency);
        assert_eq!(classify_bearer("The governing board"), Bearer::LocalAgency);
        assert_eq!(
            classify_bearer("The Commission on Teacher Credentialing"),
            Bearer::Commission
        );
    }

    #[test]
    fn plural_actors_match_as_well_as_singular() {
        assert_eq!(
            classify_bearer("Special education local plan areas"),
            Bearer::Selpa,
            "word-boundary matching makes the plural a separate pattern"
        );
        assert_eq!(classify_bearer("Program specialists"), Bearer::Specialist);
    }

    #[test]
    fn a_disjunctive_subject_is_flagged_rather_than_silently_resolved() {
        // Ed Code § 56156: the duty falls on every actor in the list, and
        // nearest-the-modal can only report one of them.
        let (bearer, ambiguous) = classify(
            "A school district, county office, regional center for the developmentally \
             disabled, or public agency",
        );
        assert_eq!(bearer, Bearer::LocalAgency, "the last actor named");
        assert!(
            ambiguous,
            "and the reader is told the subject named several"
        );
    }

    #[test]
    fn an_impersonal_subject_is_left_unclassified() {
        // `Nothing in this section shall be construed …` names no actor, and
        // inventing one would invent a duty.
        assert_eq!(
            classify_bearer("Nothing in this section"),
            Bearer::Unclassified
        );
        assert_eq!(classify_bearer("These services"), Bearer::Unclassified);
    }

    #[test]
    fn an_unmatched_subject_stays_unclassified() {
        assert_eq!(classify_bearer("A widget vendor"), Bearer::Unclassified);
    }

    #[test]
    fn the_actor_nearest_the_modal_binds() {
        assert_eq!(
            classify_bearer("Upon the request of a parent, the local educational agency"),
            Bearer::LocalAgency
        );
    }

    #[test]
    fn federal_regulation_references_are_extracted_as_the_join() {
        // Ed Code § 56341(c), verbatim in shape.
        let refs = federal_refs(
            "In accordance with Sections 300.308 and 300.310 of Title 34 of the Code of \
             Federal Regulations, the team shall proceed.",
        );
        assert_eq!(refs, vec!["34 CFR 300.308", "34 CFR 300.310"]);
    }

    #[test]
    fn united_states_code_references_are_extracted_too() {
        let refs = federal_refs(
            "in accordance with the federal Individuals with Disabilities Education Act \
             (20 U.S.C. Sec. 1400 et seq.)",
        );
        assert_eq!(refs, vec!["20 U.S.C. 1400"]);
    }

    #[test]
    fn prose_without_a_federal_citation_yields_none() {
        let refs = federal_refs("The team shall meet annually.");
        assert!(refs.is_empty(), "no federal reference expected: {refs:?}");
    }

    #[test]
    fn a_lead_in_colon_carries_its_modal_to_the_items() {
        let c = content(vec![
            paragraph(&["a"], "Each meeting shall be conducted by a team."),
            paragraph(
                &["b"],
                "The individualized education program team shall include all of the following:",
            ),
            paragraph(&["b", "1"], "One or both of the parents."),
            paragraph(&["b", "2"], "Not less than one regular education teacher."),
        ]);
        let (atoms, coverage) = extract(&section("Amended by Stats."), &c);
        assert_eq!(atoms.len(), 4);
        assert!(atoms[2].inherited && atoms[3].inherited);
        assert_eq!(atoms[2].force, Force::Must);
        assert_eq!(atoms[2].bearer, Bearer::IepTeam);
        assert_eq!(coverage.inherited, 2);
    }

    #[test]
    fn definitions_are_not_duties() {
        let c = content(vec![paragraph(
            &["a"],
            "\u{201c}Individual with exceptional needs\u{201d} means a pupil who shall be \
             identified by an assessment.",
        )]);
        let (atoms, coverage) = extract(&section("Amended by Stats."), &c);
        assert!(atoms.is_empty(), "expected empty, got {atoms:?}");
        assert_eq!(coverage.definitions_skipped, 1);
    }

    #[test]
    fn coverage_reconciles_with_the_atoms_returned() {
        let c = content(vec![
            paragraph(
                &["a"],
                "The local educational agency shall notify the parent.",
            ),
            paragraph(&["b"], "The parent may request a meeting."),
            paragraph(&["c"], "This subdivision states a fact."),
        ]);
        let (atoms, coverage) = extract(&section("Amended by Stats."), &c);
        assert_eq!(coverage.paragraphs, 3);
        assert_eq!(coverage.atoms, atoms.len());
        assert_eq!(coverage.atoms, 2);
        assert_eq!(coverage.by_force["MUST"], 1);
        assert_eq!(coverage.by_force.values().sum::<usize>(), atoms.len());
    }

    #[test]
    fn a_multibyte_clause_break_does_not_split_a_character() {
        let text =
            "Within 30 days of the referral\u{2014}the local educational agency shall respond.";
        let (force, subject, _) = detect(text).unwrap();
        assert_eq!(force, Force::Must);
        assert_eq!(classify_bearer(&subject), Bearer::LocalAgency);
    }
}
