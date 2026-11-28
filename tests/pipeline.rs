//! End-to-end pipeline tests against a synthetic corpus on disk. No network.

use std::path::PathBuf;

use selpa_aion::plan::{Corpus, Read};
use selpa_aion::severity::Severity;
use selpa_aion::{chain, plan};

/// A captured corpus, shaped exactly as `capture` writes one.
struct Upstream {
    root: PathBuf,
}

impl Upstream {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("selpa-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("text")).unwrap();
        Self { root }
    }

    /// `(number, effective, history, body)`.
    fn write(&self, sections: &[(&str, &str, &str, &str)]) {
        let rows: Vec<String> = sections
            .iter()
            .map(|(number, effective, history, _)| {
                format!(
                    r#"{{"id":"EDC{number}{effective}","law_code":"EDC","number":"{number}",
                        "effective":"{effective}","history":"{history}",
                        "lob":"L_{number}lob","active":true,"part":"30."}}"#
                )
            })
            .collect();
        std::fs::write(
            self.root.join("sections.json"),
            format!("[{}]", rows.join(",")),
        )
        .unwrap();
        for (number, _, _, body) in sections {
            std::fs::write(
                self.root.join("text").join(format!("{number}xml")),
                format!("<caml:Content>{body}</caml:Content>"),
            )
            .unwrap();
        }
    }

    fn corpus(&self) -> Corpus {
        Corpus::dir(self.root.clone())
    }
}

impl Drop for Upstream {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

struct Repo {
    root: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("selpa-repo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let repo = Self { root };
        chain::keygen(1, 1, Some(&repo.keystore()), &repo.registry()).unwrap();
        repo
    }

    fn chain(&self) -> PathBuf {
        self.root.join("selpa.aion")
    }
    fn registry(&self) -> PathBuf {
        self.root.join("registry.json")
    }
    fn keystore(&self) -> PathBuf {
        self.root.join(".keys")
    }
    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    fn sync(&self, corpus: &Corpus, read: Read) -> (Severity, bool) {
        let previous = chain::previous_bundle(&self.chain()).unwrap();
        let built = plan::build(corpus, "2025", previous.as_ref(), read).unwrap();
        let changes = plan::compare(&built.bundle, previous.as_ref()).unwrap();
        if changes.is_empty() {
            return (changes.severity, false);
        }
        plan::write_data(&built, &self.data()).unwrap();
        let registry = chain::load_registry(&self.registry()).unwrap();
        chain::commit(
            &self.chain(),
            &built.bundle,
            "test",
            &chain::Signer {
                author: 1,
                key: 1,
                keystore_dir: Some(self.keystore()),
                secret_hex: None,
            },
            &registry,
        )
        .unwrap();
        (changes.severity, true)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const IEP: &str = "<p>(a) Each meeting shall be conducted by an individualized education program team.</p>\
                   <p>(b) The individualized education program team shall include all of the following:</p>\
                   <p>(1) One or both of the parents.</p>";

fn quiet(name: &str) -> Upstream {
    let upstream = Upstream::new(name);
    upstream.write(&[
        (
            "56341.",
            "2007-10-10",
            "Amended by Stats. 2007, Ch. 454, Sec. 17.",
            IEP,
        ),
        (
            "56345.",
            "2020-01-01",
            "Amended by Stats. 2019, Ch. 1, Sec. 1.",
            "<p>(a) The local educational agency shall provide notice in accordance with \
             Section 300.503 of Title 34 of the Code of Federal Regulations.</p>",
        ),
    ]);
    upstream
}

#[test]
fn genesis_signs_the_part_and_verifies() {
    let upstream = quiet("genesis");
    let repo = Repo::new("genesis");
    let (severity, committed) = repo.sync(&upstream.corpus(), Read::Full);
    assert!(committed);
    assert_eq!(severity, Severity::Major, "genesis is never quiet");

    let registry = chain::load_registry(&repo.registry()).unwrap();
    assert!(chain::verify(&repo.chain(), &registry).unwrap().is_valid);

    let bundle = chain::previous_bundle(&repo.chain()).unwrap().unwrap();
    assert_eq!(bundle.totals.sections, 2);
    assert_eq!(bundle.latest_effective, "2020-01-01");
    let mismatches = chain::data_matches(&bundle, &repo.data()).unwrap();
    assert!(
        mismatches.is_empty(),
        "data/ differs from the signed bundle: {mismatches:?}"
    );
}

#[test]
fn a_rerun_against_the_same_corpus_commits_nothing() {
    let upstream = quiet("idempotent");
    let repo = Repo::new("idempotent");
    assert!(repo.sync(&upstream.corpus(), Read::Full).1);
    let after_genesis = std::fs::read(repo.chain()).unwrap();

    assert!(!repo.sync(&upstream.corpus(), Read::Incremental).1);
    assert_eq!(
        std::fs::read(repo.chain()).unwrap(),
        after_genesis,
        "a no-op run must not touch the artifact"
    );
}

#[test]
fn the_archive_being_rebuilt_is_not_a_change_to_the_law() {
    // This is the trap the whole design is shaped around: the archive is
    // rebuilt every morning whether or not a word of law moved. If its
    // identity reached the gate, the chain would sign a version daily and say
    // nothing at all.
    let upstream = quiet("rebuild");
    let repo = Repo::new("rebuild");
    assert!(repo.sync(&upstream.corpus(), Read::Full).1);
    let before = chain::previous_bundle(&repo.chain()).unwrap().unwrap();

    let rebuilt =
        plan::build(&upstream.corpus(), "2025", Some(&before), Read::Incremental).unwrap();
    let changes = plan::compare(&rebuilt.bundle, Some(&before)).unwrap();
    assert!(changes.is_empty(), "no section moved, so nothing is signed");
    assert_eq!(
        rebuilt.bundle.substance_digest().unwrap(),
        before.substance_digest().unwrap()
    );
}

#[test]
fn a_new_effective_date_is_an_amendment_and_names_its_bill() {
    let upstream = quiet("amended");
    let repo = Repo::new("amended");
    assert!(repo.sync(&upstream.corpus(), Read::Full).1);
    let before = chain::previous_bundle(&repo.chain()).unwrap().unwrap();

    upstream.write(&[
        (
            "56341.",
            "2007-10-10",
            "Amended by Stats. 2007, Ch. 454, Sec. 17.",
            IEP,
        ),
        (
            "56345.",
            "2026-01-01",
            "Amended by Stats. 2025, Ch. 579, Sec. 3.   (SB 373)",
            "<p>(a) The local educational agency shall provide written notice.</p>",
        ),
    ]);
    let built = plan::build(&upstream.corpus(), "2025", Some(&before), Read::Incremental).unwrap();
    let changes = plan::compare(&built.bundle, Some(&before)).unwrap();

    assert_eq!(changes.severity, Severity::Major);
    assert_eq!(changes.amended, vec!["56345."]);
    assert_eq!(changes.moved, vec!["56345."]);
    let report = selpa_aion::report::markdown(&built, &changes, Some(&before));
    assert!(
        report.contains("SB 373"),
        "the bill is what a reader looks for"
    );
    assert!(report.contains("Sections amended"));
}

#[test]
fn text_moving_without_an_effective_date_is_a_correction_not_an_amendment() {
    let upstream = quiet("correction");
    let repo = Repo::new("correction");
    assert!(repo.sync(&upstream.corpus(), Read::Full).1);
    let before = chain::previous_bundle(&repo.chain()).unwrap().unwrap();

    // Same date, different words.
    upstream.write(&[
        (
            "56341.",
            "2007-10-10",
            "Amended by Stats. 2007, Ch. 454, Sec. 17.",
            IEP,
        ),
        (
            "56345.",
            "2020-01-01",
            "Amended by Stats. 2019, Ch. 1, Sec. 1.",
            "<p>(a) The local educational agency shall provide prior written notice.</p>",
        ),
    ]);
    let built = plan::build(&upstream.corpus(), "2025", Some(&before), Read::Full).unwrap();
    let changes = plan::compare(&built.bundle, Some(&before)).unwrap();

    assert_eq!(changes.severity, Severity::Minor);
    assert!(changes.amended.is_empty(), "the Legislature did not act");
    assert_eq!(changes.moved, vec!["56345."]);
    let report = selpa_aion::report::markdown(&built, &changes, Some(&before));
    assert!(report.contains("Text changed without a new effective date"));
}

#[test]
fn an_incremental_run_carries_unmoved_sections_and_reads_only_what_moved() {
    let upstream = quiet("incremental");
    let repo = Repo::new("incremental");
    assert!(repo.sync(&upstream.corpus(), Read::Full).1);
    let before = chain::previous_bundle(&repo.chain()).unwrap().unwrap();

    upstream.write(&[
        (
            "56341.",
            "2007-10-10",
            "Amended by Stats. 2007, Ch. 454, Sec. 17.",
            IEP,
        ),
        (
            "56345.",
            "2026-01-01",
            "Amended by Stats. 2025, Ch. 579, Sec. 3.   (SB 373)",
            "<p>(a) The local educational agency shall provide written notice.</p>",
        ),
    ]);
    let built = plan::build(&upstream.corpus(), "2025", Some(&before), Read::Incremental).unwrap();

    let read: Vec<&str> = built.parsed.iter().map(|p| p.number.as_str()).collect();
    assert_eq!(read, vec!["56345."], "only the section that moved is read");
    assert_eq!(built.carried, vec!["56341."]);
    assert_eq!(
        built.bundle.sections["56341."], before.sections["56341."],
        "a carried record is the one that was signed, unchanged"
    );
}

#[test]
fn a_section_that_stops_being_operative_is_removed_from_data() {
    let upstream = quiet("removed");
    let repo = Repo::new("removed");
    assert!(repo.sync(&upstream.corpus(), Read::Full).1);
    assert!(repo.data().join("56345.json").exists());

    upstream.write(&[(
        "56341.",
        "2007-10-10",
        "Amended by Stats. 2007, Ch. 454, Sec. 17.",
        IEP,
    )]);
    let previous = chain::previous_bundle(&repo.chain()).unwrap();
    let built = plan::build(&upstream.corpus(), "2025", previous.as_ref(), Read::Full).unwrap();
    let changes = plan::compare(&built.bundle, previous.as_ref()).unwrap();
    assert_eq!(changes.removed, vec!["56345."]);
    assert_eq!(changes.severity, Severity::Major);

    plan::write_data(&built, &repo.data()).unwrap();
    assert!(
        !repo.data().join("56345.json").exists(),
        "the tree must not claim law that is no longer in force"
    );
}

#[test]
fn an_empty_section_table_is_never_read_as_a_repealed_part() {
    let upstream = Upstream::new("empty");
    upstream.write(&[]);
    assert!(plan::build(&upstream.corpus(), "2025", None, Read::Full).is_err());
}

#[test]
fn editing_data_after_signing_is_detected() {
    let upstream = quiet("tamper");
    let repo = Repo::new("tamper");
    assert!(repo.sync(&upstream.corpus(), Read::Full).1);
    let bundle = chain::previous_bundle(&repo.chain()).unwrap().unwrap();

    let target = repo.data().join("56341.json");
    let edited = std::fs::read_to_string(&target)
        .unwrap()
        .replace("shall", "may");
    std::fs::write(&target, edited).unwrap();

    let mismatches = chain::data_matches(&bundle, &repo.data()).unwrap();
    assert_eq!(mismatches.len(), 1);
    assert!(mismatches[0].contains("does not match the signed"));
}

#[test]
fn the_federal_join_is_carried_into_the_signed_payload() {
    let upstream = quiet("join");
    let repo = Repo::new("join");
    assert!(repo.sync(&upstream.corpus(), Read::Full).1);
    let bundle = chain::previous_bundle(&repo.chain()).unwrap().unwrap();
    assert_eq!(
        bundle.sections["56345."].federal_refs,
        vec!["34 CFR 300.503"],
        "the statute cites the federal rule, and the signature covers that"
    );
    assert_eq!(bundle.totals.citing_federal_law, 1);
}

#[test]
fn the_signed_bytes_do_not_depend_on_when_the_run_happened() {
    let upstream = quiet("determinism");
    let one = plan::build(&upstream.corpus(), "2025", None, Read::Full).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let two = plan::build(&upstream.corpus(), "2025", None, Read::Full).unwrap();
    assert_eq!(
        one.bundle.to_bytes().unwrap(),
        two.bundle.to_bytes().unwrap(),
        "a wall-clock value in the payload would destroy idempotency"
    );
}
