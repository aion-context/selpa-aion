//! Comparing derived obligations between two versions of the same law.
//!
//! This is what a legislative analysis does not give you. An analysis
//! describes intent; a district needs to know which of *its* duties moved.
//! A bill scatters — AB 438 (Stats. 2024, Ch. 901) rewrote three separate
//! sections of Part 30 — so the unit of change a reader cares about is the
//! bill, and the unit they act on is the obligation.
//!
//! Atoms are matched by citation, because a citation is what a person can
//! look up. That is deliberately conservative: a paragraph that moved from
//! `(a)(3)` to `(a)(4)` reads as one removal and one addition rather than a
//! silent edit, which is the safer error when the output is a compliance
//! to-do list.

use serde::{Deserialize, Serialize};

use crate::obligations::{Atom, Bearer, Force};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub citation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub force_from: Option<Force>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub force_to: Option<Force>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bearer_from: Option<Bearer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bearer_to: Option<Bearer>,
    pub text_changed: bool,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Delta {
    pub added: Vec<Atom>,
    pub removed: Vec<Atom>,
    pub changed: Vec<Changed>,
    /// Obligations that appear only after, counted by who now bears them.
    pub added_by_bearer: std::collections::BTreeMap<String, usize>,
    pub removed_by_bearer: std::collections::BTreeMap<String, usize>,
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }

    /// Net change in binding duties — the number a district actually feels.
    pub fn binding_shift(&self) -> i64 {
        let binding = |atoms: &[Atom]| -> i64 {
            i64::try_from(atoms.iter().filter(|a| a.force.binding()).count()).unwrap_or(i64::MAX)
        };
        binding(&self.added) - binding(&self.removed)
    }
}

pub fn compare(before: &[Atom], after: &[Atom]) -> Delta {
    let mut delta = Delta::default();
    let index = |atoms: &[Atom]| -> std::collections::BTreeMap<String, Atom> {
        atoms
            .iter()
            .map(|atom| (atom.citation.clone(), atom.clone()))
            .collect()
    };
    let old = index(before);
    let new = index(after);

    for (citation, atom) in &new {
        match old.get(citation) {
            None => {
                *delta
                    .added_by_bearer
                    .entry(atom.bearer.label().to_string())
                    .or_insert(0) += 1;
                delta.added.push(atom.clone());
            }
            Some(previous) => {
                let force_moved = previous.force != atom.force;
                let bearer_moved = previous.bearer != atom.bearer;
                let text_moved = previous.text != atom.text;
                if force_moved || bearer_moved || text_moved {
                    delta.changed.push(Changed {
                        citation: citation.clone(),
                        force_from: force_moved.then_some(previous.force),
                        force_to: force_moved.then_some(atom.force),
                        bearer_from: bearer_moved.then_some(previous.bearer),
                        bearer_to: bearer_moved.then_some(atom.bearer),
                        text_changed: text_moved,
                        before: previous.text.clone(),
                        after: atom.text.clone(),
                    });
                }
            }
        }
    }
    for (citation, atom) in &old {
        if !new.contains_key(citation) {
            *delta
                .removed_by_bearer
                .entry(atom.bearer.label().to_string())
                .or_insert(0) += 1;
            delta.removed.push(atom.clone());
        }
    }
    delta
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atom(citation: &str, force: Force, bearer: Bearer, text: &str) -> Atom {
        Atom {
            citation: citation.into(),
            section: "56345.".into(),
            force,
            bearer,
            subject: "The local educational agency".into(),
            conditioned: false,
            inherited: false,
            bearer_ambiguous: false,
            federal_refs: Vec::new(),
            text: text.into(),
        }
    }

    #[test]
    fn a_new_obligation_is_reported_with_who_now_bears_it() {
        let before = vec![atom("§ 56345(a)", Force::Must, Bearer::LocalAgency, "one")];
        let after = vec![
            atom("§ 56345(a)", Force::Must, Bearer::LocalAgency, "one"),
            atom("§ 56345(b)", Force::Must, Bearer::IepTeam, "two"),
        ];
        let delta = compare(&before, &after);
        assert_eq!(delta.added.len(), 1);
        assert_eq!(delta.added_by_bearer["IEP team"], 1);
        assert_eq!(delta.binding_shift(), 1);
    }

    #[test]
    fn a_force_change_is_the_headline_not_a_text_edit() {
        // `may` becoming `shall` is the whole point of most amendments.
        let before = vec![atom("§ 56345(a)", Force::May, Bearer::LocalAgency, "same")];
        let after = vec![atom("§ 56345(a)", Force::Must, Bearer::LocalAgency, "same")];
        let delta = compare(&before, &after);
        assert_eq!(delta.changed.len(), 1);
        assert_eq!(delta.changed[0].force_from, Some(Force::May));
        assert_eq!(delta.changed[0].force_to, Some(Force::Must));
        assert!(!delta.changed[0].text_changed);
    }

    #[test]
    fn a_duty_moving_to_a_different_actor_is_reported() {
        let before = vec![atom("§ 56345(a)", Force::Must, Bearer::LocalAgency, "same")];
        let after = vec![atom("§ 56345(a)", Force::Must, Bearer::Selpa, "same")];
        let delta = compare(&before, &after);
        assert_eq!(delta.changed[0].bearer_from, Some(Bearer::LocalAgency));
        assert_eq!(delta.changed[0].bearer_to, Some(Bearer::Selpa));
    }

    #[test]
    fn a_renumbered_paragraph_reads_as_a_removal_and_an_addition() {
        // Conservative on purpose: when the output is a compliance to-do list,
        // showing both is safer than guessing they are the same duty.
        let before = vec![atom(
            "§ 56345(a)(3)",
            Force::Must,
            Bearer::LocalAgency,
            "same",
        )];
        let after = vec![atom(
            "§ 56345(a)(4)",
            Force::Must,
            Bearer::LocalAgency,
            "same",
        )];
        let delta = compare(&before, &after);
        assert_eq!(delta.added.len(), 1);
        assert_eq!(delta.removed.len(), 1);
        assert_eq!(delta.binding_shift(), 0, "net zero, and both are shown");
    }

    #[test]
    fn an_unchanged_law_produces_an_empty_delta() {
        let same = vec![atom("§ 56345(a)", Force::Must, Bearer::LocalAgency, "one")];
        assert!(compare(&same, &same).is_empty());
    }

    #[test]
    fn repeal_shows_as_removed_duties_with_the_actor_that_loses_them() {
        let before = vec![
            atom("§ 56345(a)", Force::Must, Bearer::LocalAgency, "one"),
            atom("§ 56345(b)", Force::Must, Bearer::Parent, "two"),
        ];
        let delta = compare(&before, &[]);
        assert_eq!(delta.removed.len(), 2);
        assert_eq!(delta.removed_by_bearer["parent or guardian"], 1);
        assert_eq!(delta.binding_shift(), -2);
    }
}
