//! The human-readable change report.

use std::fmt::Write as _;

use crate::bundle::Bundle;
use crate::plan::{Changes, Plan};

pub fn headline(changes: &Changes, bundle: &Bundle) -> String {
    if changes.genesis {
        return format!(
            "Ed Code Part 30 genesis \u{2014} {} sections, {} obligations as of {}",
            bundle.totals.sections, bundle.totals.atoms, bundle.latest_effective
        );
    }
    format!(
        "{} \u{2014} {} amended, {} added, {} removed",
        changes.severity.headline(),
        changes.amended.len(),
        changes.added.len(),
        changes.removed.len()
    )
}

#[allow(clippy::too_many_lines)]
pub fn markdown(plan: &Plan, changes: &Changes, previous: Option<&Bundle>) -> String {
    let bundle = &plan.bundle;
    let mut out = String::new();
    let _ = writeln!(out, "# {}", headline(changes, bundle));
    let _ = writeln!(out);
    let _ = writeln!(out, "| | |");
    let _ = writeln!(out, "|---|---|");
    let _ = writeln!(
        out,
        "| law | Cal. Educ. Code Part 30 \u{2014} Special Education Programs |"
    );
    let _ = writeln!(
        out,
        "| latest effective date | `{}` |",
        bundle.latest_effective
    );
    let _ = writeln!(out, "| severity | **{}** |", changes.severity);
    let _ = writeln!(out, "| operative sections | {} |", bundle.totals.sections);
    let _ = writeln!(
        out,
        "| obligation atoms | {} ({} binding) |",
        bundle.totals.atoms, bundle.totals.binding
    );
    let _ = writeln!(
        out,
        "| citing federal law | {} sections |",
        bundle.totals.citing_federal_law
    );
    let _ = writeln!(out, "| archive | `{}` |", bundle.archive.name);
    if let Some(modified) = &bundle.archive.last_modified {
        let _ = writeln!(out, "| archive rebuilt | {modified} |");
    }
    if let Some(previous) = previous {
        let _ = writeln!(
            out,
            "| previous effective date | `{}` |",
            previous.latest_effective
        );
    }
    let _ = writeln!(out);

    if changes.genesis {
        let _ = writeln!(
            out,
            "Genesis. The whole part is signed for the first time; there is no delta to show.\n"
        );
    }

    if !changes.amended.is_empty() {
        let _ = writeln!(out, "## Sections amended\n");
        let _ = writeln!(
            out,
            "A new effective date, which means the Legislature acted.\n"
        );
        for number in changes.amended.iter().take(60) {
            if let Some(record) = bundle.sections.get(number) {
                let _ = writeln!(
                    out,
                    "- **{}** \u{2014} effective `{}` \u{2014} {}",
                    record.citation, record.effective, record.history
                );
            }
        }
        let _ = writeln!(out);
    }

    if !changes.added.is_empty() && !changes.genesis {
        let _ = writeln!(out, "## Sections added\n");
        for number in changes.added.iter().take(40) {
            if let Some(record) = bundle.sections.get(number) {
                let _ = writeln!(out, "- **{}** \u{2014} {}", record.citation, record.history);
            }
        }
        let _ = writeln!(out);
    }

    if !changes.removed.is_empty() {
        let _ = writeln!(out, "## Sections no longer operative\n");
        for number in changes.removed.iter().take(40) {
            let _ = writeln!(out, "- `{}`", number.trim_end_matches('.'));
        }
        let _ = writeln!(out);
    }

    let corrections: Vec<&String> = changes
        .moved
        .iter()
        .filter(|number| !changes.amended.contains(number) && !changes.added.contains(number))
        .collect();
    if !corrections.is_empty() {
        let _ = writeln!(out, "## Text changed without a new effective date\n");
        let _ = writeln!(
            out,
            "A republication or a correction. Reported because it is not nothing, and \
             separated from the amendments because it is not one.\n"
        );
        let _ = writeln!(
            out,
            "> Section digests are taken over the *parsed* text, so a change in how this \
             program reads the statute produces the same signal as a change upstream. \
             If this run followed a change to the reader, that is the likelier \
             explanation, and the two are not distinguishable from the payload alone.\n"
        );
        for number in corrections.iter().take(40) {
            if let Some(record) = bundle.sections.get(*number) {
                let _ = writeln!(out, "- **{}**", record.citation);
            }
        }
        let _ = writeln!(out);
    }

    let mut joined: Vec<(&String, &crate::bundle::SectionRecord)> = bundle
        .sections
        .iter()
        .filter(|(number, record)| {
            !record.federal_refs.is_empty() && (changes.genesis || changes.moved.contains(number))
        })
        .collect();
    joined.sort_by_key(|(number, _)| crate::bundle::sort_key(number));
    if !joined.is_empty() {
        let _ = writeln!(out, "## Federal law these sections cite\n");
        let _ = writeln!(
            out,
            "The join to [`aion-doe`](https://github.com/aion-context/aion-doe): the state \
             obligation and the federal one are the same duty, and the statute says so.\n"
        );
        let _ = writeln!(out, "| section | cites |");
        let _ = writeln!(out, "|---|---|");
        for (_, record) in joined.iter().take(40) {
            let _ = writeln!(
                out,
                "| {} | {} |",
                record.citation,
                record.federal_refs.join(", ")
            );
        }
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "## Derivation coverage\n");
    let _ = writeln!(
        out,
        "Obligations are derived from statutory prose, not read from a `force` field. \
         What the derivation could not settle is reported rather than assumed.\n"
    );
    let _ = writeln!(out, "| | |");
    let _ = writeln!(out, "|---|---|");
    let _ = writeln!(out, "| paragraphs read | {} |", bundle.totals.paragraphs);
    let _ = writeln!(
        out,
        "| unresolved designator sequences | {} ({:.2}%) |",
        bundle.totals.unresolved,
        percent(bundle.totals.unresolved, bundle.totals.paragraphs)
    );
    let _ = writeln!(
        out,
        "| unclassified bearer | {} ({:.1}%) |",
        bundle.totals.unclassified_bearer,
        percent(bundle.totals.unclassified_bearer, bundle.totals.atoms)
    );
    let _ = writeln!(
        out,
        "| ambiguous bearer \u{2014} the subject named several actors | {} ({:.1}%) |",
        bundle.totals.bearer_ambiguous,
        percent(bundle.totals.bearer_ambiguous, bundle.totals.atoms)
    );
    for (force, count) in &bundle.totals.by_force {
        let _ = writeln!(out, "| `{force}` | {count} |");
    }
    if !plan.carried.is_empty() {
        let _ = writeln!(
            out,
            "\n{} sections were carried forward from the previous version without being \
             re-read, because their ledger rows did not move.",
            plan.carried.len()
        );
    }
    out
}

/// Counts are in the thousands, far inside f64's exact range.
#[allow(clippy::cast_precision_loss)]
fn percent(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        return 0.0;
    }
    100.0 * part as f64 / whole as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::{ArchivePin, SectionRecord, Totals};
    use crate::severity::Severity;
    use std::collections::BTreeMap;

    fn record(citation: &str, refs: &[&str]) -> SectionRecord {
        SectionRecord {
            citation: citation.into(),
            effective: "2026-01-01".into(),
            history: "Amended by Stats. 2025, Ch. 579, Sec. 3.   (SB 373)".into(),
            sha256: "aa".into(),
            paragraphs: 4,
            atoms: 3,
            binding: 2,
            unresolved: 0,
            unclassified_bearer: 1,
            bearer_ambiguous: 1,
            federal_refs: refs.iter().map(ToString::to_string).collect(),
            by_force: BTreeMap::new(),
            by_bearer: BTreeMap::new(),
        }
    }

    fn bundle() -> Bundle {
        Bundle {
            schema: crate::bundle::SCHEMA.into(),
            law_code: "EDC".into(),
            part: "30.".into(),
            biennium: "2025".into(),
            archive: ArchivePin {
                name: "pubinfo_2025.zip".into(),
                bytes: 1_218_000_000,
                etag: None,
                last_modified: Some("Mon, 24 Aug 2026 04:25:48 GMT".into()),
            },
            latest_effective: "2026-07-09".into(),
            sections: BTreeMap::from([(
                "56341.".to_string(),
                record("Cal. Educ. Code \u{a7} 56341", &["34 CFR 300.321"]),
            )]),
            totals: Totals {
                sections: 401,
                paragraphs: 2413,
                atoms: 1932,
                binding: 1692,
                unresolved: 10,
                unclassified_bearer: 738,
                bearer_ambiguous: 250,
                citing_federal_law: 178,
                ..Totals::default()
            },
        }
    }

    fn changes(severity: Severity, amended: &[&str], moved: &[&str]) -> Changes {
        Changes {
            severity,
            amended: amended.iter().map(ToString::to_string).collect(),
            moved: moved.iter().map(ToString::to_string).collect(),
            added: Vec::new(),
            removed: Vec::new(),
            genesis: false,
        }
    }

    fn plan(bundle: Bundle, carried: usize) -> Plan {
        Plan {
            bundle,
            parsed: Vec::new(),
            carried: (0..carried).map(|i| i.to_string()).collect(),
        }
    }

    #[test]
    fn an_amendment_is_named_with_the_bill_behind_it() {
        let text = markdown(
            &plan(bundle(), 0),
            &changes(Severity::Major, &["56341."], &["56341."]),
            None,
        );
        assert!(text.contains("Sections amended"));
        assert!(
            text.contains("SB 373"),
            "the bill is what a reader looks for"
        );
        assert!(!text.contains("without a new effective date"));
    }

    #[test]
    fn a_correction_is_not_reported_as_an_amendment() {
        // Text moved with no new effective date. Calling that an amendment
        // would say the Legislature acted when it did not.
        let text = markdown(
            &plan(bundle(), 0),
            &changes(Severity::Minor, &[], &["56341."]),
            None,
        );
        assert!(text.contains("Text changed without a new effective date"));
        assert!(!text.contains("## Sections amended"));
        assert!(
            text.contains("change in how this program reads"),
            "a reader change looks identical to an upstream correction, and the \
             report must not let someone read it as the Legislature acting"
        );
    }

    #[test]
    fn the_federal_join_is_surfaced_for_what_moved() {
        let text = markdown(
            &plan(bundle(), 0),
            &changes(Severity::Major, &["56341."], &["56341."]),
            None,
        );
        assert!(text.contains("Federal law these sections cite"));
        assert!(text.contains("34 CFR 300.321"));
    }

    #[test]
    fn the_report_always_states_what_the_derivation_could_not_settle() {
        let text = markdown(
            &plan(bundle(), 0),
            &changes(Severity::Major, &[], &[]),
            None,
        );
        assert!(text.contains("unresolved designator sequences"));
        assert!(text.contains("0.41%"));
        assert!(text.contains("ambiguous bearer"));
    }

    #[test]
    fn carried_sections_are_disclosed_not_hidden() {
        let text = markdown(
            &plan(bundle(), 399),
            &changes(Severity::Major, &[], &[]),
            None,
        );
        assert!(text.contains("399 sections were carried forward"));
    }

    #[test]
    fn genesis_says_so_rather_than_claiming_a_delta() {
        let mut genesis = changes(Severity::Major, &[], &["56341."]);
        genesis.genesis = true;
        genesis.added = vec!["56341.".into()];
        let text = markdown(&plan(bundle(), 0), &genesis, None);
        assert!(text.contains("no delta to show"));
        assert!(!text.contains("## Sections added"));
    }
}
