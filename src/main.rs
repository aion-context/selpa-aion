use std::io::Write as _;

use anyhow::Result;
use clap::{Parser, Subcommand};

use selpa_aion::leginfo::{self, caml, tables, Archive};
use selpa_aion::plan::{Corpus, Read};
use selpa_aion::{chain, delta as delta_mod, obligations, plan, report};

#[derive(Parser)]
#[command(
    name = "selpa-aion",
    about = "What binds a California SELPA: IDEA and Education Code Part 30",
    version
)]
struct Cli {
    /// Which biennium archive to read.
    #[arg(long, default_value = "2025", global = true)]
    biennium: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// What the archive is, and what reading it costs.
    Status,
    /// Ed Code Part 30 sections and when each last took effect.
    Ledger {
        /// Only sections effective on or after this date.
        #[arg(long)]
        since: Option<String>,
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
    /// One section, as paragraphs.
    Section { number: String },
    /// Create a signing identity and pin its public half in the registry.
    Keygen {
        #[arg(long, default_value_t = 1)]
        key: u64,
        #[arg(long, default_value_t = 1)]
        author: u64,
        #[arg(long, default_value = ".keys")]
        keystore: std::path::PathBuf,
        #[arg(long, default_value = "registry.json")]
        registry: std::path::PathBuf,
        #[arg(long)]
        print_secret: bool,
    },
    /// Print the seed of the key the registry pins, on stdout only.
    Secret {
        #[arg(long, default_value_t = 1)]
        key: u64,
        #[arg(long, default_value_t = 1)]
        author: u64,
        #[arg(long, default_value = ".keys")]
        keystore: std::path::PathBuf,
        #[arg(long, default_value = "registry.json")]
        registry: std::path::PathBuf,
    },
    /// What would change. Read-only; writes nothing.
    Plan {
        #[arg(long, default_value = "selpa.aion")]
        chain: std::path::PathBuf,
        #[arg(long)]
        from_dir: Option<std::path::PathBuf>,
        #[arg(long)]
        full: bool,
    },
    /// Read Part 30, derive, sign a new chain version, and verify it.
    Sync {
        #[arg(long, default_value = "selpa.aion")]
        chain: std::path::PathBuf,
        #[arg(long, default_value = "registry.json")]
        registry: std::path::PathBuf,
        #[arg(long, default_value = "data")]
        data: std::path::PathBuf,
        #[arg(long)]
        from_dir: Option<std::path::PathBuf>,
        #[arg(long, default_value_t = 1)]
        author: u64,
        #[arg(long, default_value_t = 1)]
        key: u64,
        #[arg(long, default_value = ".keys")]
        keystore: std::path::PathBuf,
        #[arg(long, env = "AION_SIGNING_KEY", hide_env_values = true)]
        signing_key: Option<String>,
        #[arg(long)]
        report: Option<std::path::PathBuf>,
        #[arg(long)]
        outputs: Option<std::path::PathBuf>,
        /// Sign a version even when nothing moved.
        #[arg(long)]
        force: bool,
        /// Re-read every section instead of only those whose ledger row moved.
        #[arg(long)]
        full: bool,
    },
    /// Check the chain, and that `data/` matches what was signed.
    Verify {
        #[arg(long, default_value = "selpa.aion")]
        chain: std::path::PathBuf,
        #[arg(long, default_value = "registry.json")]
        registry: std::path::PathBuf,
        #[arg(long, default_value = "data")]
        data: std::path::PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// What a change did to the obligations, between two captured corpora.
    ///
    /// This is bill-impact analysis: a legislative analysis describes intent,
    /// while a district needs to know which of its duties moved.
    Delta {
        #[arg(long)]
        before: std::path::PathBuf,
        #[arg(long)]
        after: std::path::PathBuf,
        /// Only this section, e.g. `56345`.
        #[arg(long)]
        section: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// The federal law Part 30 cites, read out of the signed chain.
    ///
    /// This is the join to `aion-doe`: each entry names a CFR or U.S. Code
    /// section that the California statute points at in its own text.
    Federal {
        /// One section, e.g. `56341`. Omit for all of them.
        section: Option<String>,
        #[arg(long, default_value = "selpa.aion")]
        chain: std::path::PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Download Part 30 to a directory, for offline work.
    Capture {
        #[arg(long, default_value = "snapshots")]
        out: std::path::PathBuf,
    },
    /// Derive obligations across every captured section.
    Sweep {
        #[arg(long, default_value = "snapshots")]
        from_dir: std::path::PathBuf,
        #[arg(long, default_value_t = 12)]
        show: usize,
        /// Report the subject phrases no bearer pattern matched, which is how
        /// the vocabulary gets extended without guessing at it.
        #[arg(long)]
        unclassified: bool,
        /// Show only atoms bound to an actor whose name contains this.
        #[arg(long)]
        bearer: Option<String>,
    },
}

/// Archive sizes are around 2^30, far inside f64's exact range.
/// Sizes are around 2^30, inside f64's exact range; the dispatch is one arm
/// per subcommand rather than logic worth splitting up.
#[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
fn main() -> Result<()> {
    let cli = Cli::parse();

    // Sweep reads what capture wrote; it never opens the archive.
    if let Command::Sweep {
        from_dir,
        show,
        unclassified,
        bearer,
    } = &cli.command
    {
        return sweep(from_dir, *show, *unclassified, bearer.as_deref());
    }

    // These never open the archive either.
    match &cli.command {
        Command::Keygen {
            key,
            author,
            keystore,
            registry,
            print_secret,
        } => {
            let seed = chain::keygen(*key, *author, Some(keystore), registry)?;
            eprintln!(
                "key {key} generated for author {author}; public half pinned in {}",
                registry.display()
            );
            if *print_secret {
                println!("{seed}");
            }
            return Ok(());
        }
        Command::Secret {
            key,
            author,
            keystore,
            registry,
        } => {
            println!(
                "{}",
                chain::reveal_secret(*key, *author, Some(keystore.clone()), registry)?
            );
            return Ok(());
        }
        Command::Verify {
            chain: path,
            registry,
            data,
            json,
        } => return verify(path, registry, data, *json),
        Command::Federal {
            section,
            chain: path,
            json,
        } => return federal(path, section.as_deref(), *json),
        Command::Delta {
            before,
            after,
            section,
            json,
        } => return delta(before, after, section.as_deref(), *json),
        _ => {}
    }

    // Everything below reads the archive, so it is opened once here — after
    // the commands that do not need it have already returned.
    let archive = match &cli.command {
        Command::Status
        | Command::Ledger { .. }
        | Command::Section { .. }
        | Command::Capture { .. } => Some(Archive::open(&cli.biennium)?),
        _ => None,
    };

    match cli.command {
        // Every command that does not read the archive returned above.
        Command::Keygen { .. }
        | Command::Secret { .. }
        | Command::Verify { .. }
        | Command::Federal { .. }
        | Command::Delta { .. }
        | Command::Sweep { .. } => unreachable!("handled above"),
        Command::Plan {
            chain: path,
            from_dir,
            full,
        } => {
            let corpus = corpus_for(from_dir, &cli.biennium)?;
            let previous = chain::previous_bundle(&path)?;
            let built = plan::build(&corpus, &cli.biennium, previous.as_ref(), read_mode(full))?;
            let changes = plan::compare(&built.bundle, previous.as_ref())?;
            println!("{}", report::headline(&changes, &built.bundle));
            println!();
            println!("{}", report::markdown(&built, &changes, previous.as_ref()));
            if changes.is_empty() {
                println!("Nothing moved. A sync would commit nothing.");
            }
        }
        Command::Sync {
            chain: path,
            registry,
            data,
            from_dir,
            author,
            key,
            keystore,
            signing_key,
            report: report_path,
            outputs,
            force,
            full,
        } => {
            let corpus = corpus_for(from_dir, &cli.biennium)?;
            let previous = chain::previous_bundle(&path)?;
            let built = plan::build(&corpus, &cli.biennium, previous.as_ref(), read_mode(full))?;
            let changes = plan::compare(&built.bundle, previous.as_ref())?;
            let text = report::markdown(&built, &changes, previous.as_ref());
            if let Some(report_path) = &report_path {
                if let Some(parent) = report_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent)?;
                    }
                }
                std::fs::write(report_path, &text)?;
            }
            let digest = built.bundle.digest()?;
            let message = report::headline(&changes, &built.bundle);
            let emit = |committed: bool| -> Result<()> {
                let Some(path) = &outputs else { return Ok(()) };
                let mut file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)?;
                writeln!(file, "committed={committed}")?;
                writeln!(file, "severity={}", changes.severity)?;
                writeln!(file, "bundle_sha256={digest}")?;
                writeln!(file, "headline<<AION_EOF\n{message}\nAION_EOF")?;
                Ok(())
            };
            if changes.is_empty() && !force {
                emit(false)?;
                println!("nothing moved in Part 30 \u{2014} no commit");
                return Ok(());
            }
            plan::write_data(&built, &data)?;
            let registry_keys = chain::load_registry(&registry)?;
            let signer = chain::Signer {
                author,
                key,
                keystore_dir: Some(keystore),
                secret_hex: signing_key,
            };
            let version = chain::commit(&path, &built.bundle, &message, &signer, &registry_keys)?;
            let mismatches = chain::data_matches(&built.bundle, &data)?;
            anyhow::ensure!(
                mismatches.is_empty(),
                "the signed payload and {} disagree: {}",
                data.display(),
                mismatches.join("; ")
            );
            emit(true)?;
            println!("{message}");
            println!(
                "signed version {version} of {} \u{2014} bundle {}",
                path.display(),
                &digest[..16]
            );
        }
        Command::Capture { out } => {
            let archive = archive.as_ref().expect("opened above");
            let part = archive.part(leginfo::EDC, leginfo::SPECIAL_EDUCATION)?;
            std::fs::create_dir_all(out.join("text"))?;
            std::fs::write(
                out.join("sections.json"),
                serde_json::to_vec_pretty(&part.values().cloned().collect::<Vec<_>>())?,
            )?;
            let total = part.len();
            let mut bytes = 0u64;
            for (index, section) in part.values().enumerate() {
                let raw = archive.raw_text(section)?;
                bytes += raw.len() as u64;
                std::fs::write(
                    out.join("text").join(format!("{}xml", section.number)),
                    &raw,
                )?;
                if index % 50 == 0 || index + 1 == total {
                    println!(
                        "  [{:>3}/{total}] {} \u{2014} {:.1} MB",
                        index + 1,
                        section.citation(),
                        mb(bytes)
                    );
                }
            }
            println!("captured {total} sections to {}", out.display());
        }
        Command::Status => {
            let archive = archive.as_ref().expect("opened above");
            let identity = archive.identity();
            let (cost, total) = archive.section_table_cost();
            println!("{}", archive.name);
            println!("  size          : {:.0} MB", mb(identity.len));
            println!(
                "  etag          : {}",
                identity.etag.clone().unwrap_or_else(|| "-".into())
            );
            println!(
                "  last modified : {}",
                identity.last_modified.clone().unwrap_or_else(|| "-".into())
            );
            println!("  members       : {}", archive.members());
            println!(
                "  section table : {:.1} MB \u{2014} {:.2}% of the archive",
                mb(cost),
                100.0 * cost as f64 / total as f64
            );
            let part = archive.part(leginfo::EDC, leginfo::SPECIAL_EDUCATION)?;
            println!(
                "  Ed Code Part 30 (special education): {} operative sections",
                part.len()
            );
        }
        Command::Ledger { since, limit } => {
            let archive = archive.as_ref().expect("opened above");
            let part = archive.part(leginfo::EDC, leginfo::SPECIAL_EDUCATION)?;
            let mut rows: Vec<_> = part
                .values()
                .filter(|s| since.as_ref().is_none_or(|d| &s.effective >= d))
                .collect();
            rows.sort_by(|a, b| {
                b.effective
                    .cmp(&a.effective)
                    .then(a.sort_key().cmp(&b.sort_key()))
            });
            println!(
                "Cal. Educ. Code Part 30 \u{2014} {} of {} sections{}",
                rows.len(),
                part.len(),
                since
                    .map(|d| format!(", effective on or after {d}"))
                    .unwrap_or_default()
            );
            for section in rows.iter().take(limit) {
                println!(
                    "  {}  {:<12} {}",
                    section.effective,
                    section.number.trim_end_matches('.'),
                    truncate(&section.history, 76)
                );
            }
            if rows.len() > limit {
                println!("  \u{2026} {} more", rows.len() - limit);
            }
        }
        Command::Section { number } => {
            let archive = archive.as_ref().expect("opened above");
            let part = archive.part(leginfo::EDC, leginfo::SPECIAL_EDUCATION)?;
            let key = if number.ends_with('.') {
                number.clone()
            } else {
                format!("{number}.")
            };
            let section = part.get(&key).ok_or_else(|| {
                anyhow::anyhow!(
                    "Cal. Educ. Code \u{a7} {number} is not an operative section of Part 30"
                )
            })?;
            let content = archive.text(section)?;
            println!("{}", section.citation());
            println!("  effective : {}", section.effective);
            println!("  history   : {}", section.history);
            println!(
                "  text cost : {} bytes fetched from a {:.0} MB archive",
                archive.text_cost(section),
                mb(archive.identity().len)
            );
            println!();
            for paragraph in &content.paragraphs {
                let depth = paragraph.path.len();
                println!(
                    "{}{:<14} {}",
                    "  ".repeat(depth),
                    designator(paragraph),
                    truncate(&paragraph.text, 96 - depth.min(6) * 2)
                );
            }
            for note in &content.irregularities {
                println!("  ! {note}");
            }
        }
    }
    Ok(())
}

/// The full designator path, never just the last token: `(d)(1)` filed as
/// `(1)` reads as belonging to whatever subdivision came before it.
/// The federal law each section cites, read from the signed payload rather
/// than re-derived — so what a consumer joins on is what was signed.
fn federal(path: &std::path::Path, section: Option<&str>, json: bool) -> Result<()> {
    let bundle = chain::previous_bundle(path)?
        .ok_or_else(|| anyhow::anyhow!("{} has no payload", path.display()))?;

    let wanted = section.map(|number| {
        if number.ends_with('.') {
            number.to_string()
        } else {
            format!("{number}.")
        }
    });
    let mut rows: Vec<(&String, &selpa_aion::bundle::SectionRecord)> = bundle
        .sections
        .iter()
        .filter(|(number, record)| {
            !record.federal_refs.is_empty()
                && wanted.as_ref().is_none_or(|target| *number == target)
        })
        .collect();
    rows.sort_by_key(|(number, _)| selpa_aion::bundle::sort_key(number));

    if let Some(target) = &wanted {
        anyhow::ensure!(
            bundle.sections.contains_key(target),
            "Cal. Educ. Code \u{a7} {} is not an operative section of Part 30",
            target.trim_end_matches('.')
        );
    }

    if json {
        let payload = serde_json::json!({
            "chain": path.display().to_string(),
            "bundle_sha256": bundle.digest()?,
            "latest_effective": bundle.latest_effective,
            "resolves_against": "https://github.com/aion-context/aion-doe",
            "sections": rows.iter().map(|(number, record)| serde_json::json!({
                "section": number.trim_end_matches('.'),
                "citation": record.citation,
                "effective": record.effective,
                "federal_refs": record.federal_refs,
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(());
    }

    println!(
        "{} section(s) of Ed Code Part 30 cite federal law, from signed bundle {}",
        rows.len(),
        &bundle.digest()?[..16]
    );
    println!(
        "resolve these against aion-doe: 34 CFR <part>.<section> \u{2192} data/part-<part>.json\n"
    );
    for (_, record) in &rows {
        println!(
            "  {:<34} {}",
            record.citation,
            record.federal_refs.join(", ")
        );
    }
    Ok(())
}

/// Derives obligations from one captured corpus.
fn derive(dir: &std::path::Path, only: Option<&str>) -> Result<Vec<obligations::Atom>> {
    let sections: Vec<tables::Section> =
        serde_json::from_slice(&std::fs::read(dir.join("sections.json"))?)?;
    let wanted = only.map(|number| {
        if number.ends_with('.') {
            number.to_string()
        } else {
            format!("{number}.")
        }
    });
    let mut atoms = Vec::new();
    for section in &sections {
        if wanted
            .as_ref()
            .is_some_and(|target| &section.number != target)
        {
            continue;
        }
        let path = dir.join("text").join(format!("{}xml", section.number));
        let Ok(raw) = std::fs::read(&path) else {
            continue;
        };
        let content = caml::parse(&raw, &section.citation())?;
        atoms.extend(obligations::extract(section, &content).0);
    }
    Ok(atoms)
}

#[allow(clippy::too_many_lines)]
fn delta(
    before_dir: &std::path::Path,
    after_dir: &std::path::Path,
    section: Option<&str>,
    json: bool,
) -> Result<()> {
    let before = derive(before_dir, section)?;
    let after = derive(after_dir, section)?;
    anyhow::ensure!(
        !before.is_empty() || !after.is_empty(),
        "neither corpus yielded an obligation; check the section number"
    );
    let delta = delta_mod::compare(&before, &after);

    if json {
        println!("{}", serde_json::to_string_pretty(&delta)?);
        return Ok(());
    }

    println!(
        "{} obligations before, {} after \u{2014} net {:+} binding",
        before.len(),
        after.len(),
        delta.binding_shift()
    );
    println!(
        "  {} added, {} removed, {} changed in place",
        delta.added.len(),
        delta.removed.len(),
        delta.changed.len()
    );
    if !delta.added_by_bearer.is_empty() {
        println!("  gained by : {:?}", delta.added_by_bearer);
    }
    if !delta.removed_by_bearer.is_empty() {
        println!("  lost by   : {:?}", delta.removed_by_bearer);
    }

    if !delta.changed.is_empty() {
        println!("\nChanged in place \u{2014} same citation, different duty:");
        for change in &delta.changed {
            let mut notes = Vec::new();
            if let (Some(from), Some(to)) = (change.force_from, change.force_to) {
                notes.push(format!("{} \u{2192} {}", from.label(), to.label()));
            }
            if let (Some(from), Some(to)) = (change.bearer_from, change.bearer_to) {
                notes.push(format!("{} \u{2192} {}", from.label(), to.label()));
            }
            if change.text_changed && notes.is_empty() {
                notes.push("text".to_string());
            }
            println!("  {:<34} {}", change.citation, notes.join("; "));
        }
    }

    let mut binding_added: Vec<&obligations::Atom> =
        delta.added.iter().filter(|a| a.force.binding()).collect();
    binding_added.sort_by(|a, b| a.citation.cmp(&b.citation));
    if !binding_added.is_empty() {
        println!("\nNew binding duties:");
        for atom in binding_added.iter().take(30) {
            println!(
                "  {:<34} {:<9} {:<28} {}",
                atom.citation,
                atom.force.label(),
                atom.bearer.label(),
                truncate(&atom.text, 62)
            );
        }
        if binding_added.len() > 30 {
            println!("  \u{2026} {} more", binding_added.len() - 30);
        }
    }
    Ok(())
}

fn corpus_for(from_dir: Option<std::path::PathBuf>, biennium: &str) -> Result<Corpus> {
    match from_dir {
        Some(dir) => Ok(Corpus::dir(dir)),
        None => Corpus::live(biennium),
    }
}

fn read_mode(full: bool) -> Read {
    if full {
        Read::Full
    } else {
        Read::Incremental
    }
}

fn verify(
    path: &std::path::Path,
    registry: &std::path::Path,
    data: &std::path::Path,
    json: bool,
) -> Result<()> {
    let registry_keys = chain::load_registry(registry)?;
    let verification = chain::verify(path, &registry_keys)?;
    let bundle = chain::previous_bundle(path)?
        .ok_or_else(|| anyhow::anyhow!("{} has no payload", path.display()))?;
    let mismatches = chain::data_matches(&bundle, data)?;

    if json {
        let verdict = serde_json::json!({
            "chain": path.display().to_string(),
            "valid": verification.is_valid && mismatches.is_empty(),
            "chain_valid": verification.is_valid,
            "data_matches": mismatches.is_empty(),
            "version": verification.version_count,
            "law": "Cal. Educ. Code Part 30",
            "latest_effective": bundle.latest_effective,
            "bundle_sha256": bundle.digest()?,
            "substance_sha256": bundle.substance_digest()?,
            "archive": bundle.archive.name,
            "sections": bundle.totals.sections,
            "paragraphs": bundle.totals.paragraphs,
            "atoms": bundle.totals.atoms,
            "binding": bundle.totals.binding,
            "unresolved": bundle.totals.unresolved,
            "unclassified_bearer": bundle.totals.unclassified_bearer,
            "bearer_ambiguous": bundle.totals.bearer_ambiguous,
            "citing_federal_law": bundle.totals.citing_federal_law,
            "errors": verification.errors,
            "mismatches": mismatches,
        });
        println!("{}", serde_json::to_string_pretty(&verdict)?);
        if verification.is_valid && mismatches.is_empty() {
            return Ok(());
        }
        std::process::exit(1);
    }

    anyhow::ensure!(
        verification.is_valid,
        "chain {} is not valid: {:?}",
        path.display(),
        verification.errors
    );
    anyhow::ensure!(
        mismatches.is_empty(),
        "{} does not match the signed payload: {}",
        data.display(),
        mismatches.join("; ")
    );
    println!(
        "{} verified \u{2014} chain version {}, Ed Code Part 30 as of {}, {} sections, \
         {} obligations, bundle {}",
        path.display(),
        verification.version_count,
        bundle.latest_effective,
        bundle.totals.sections,
        bundle.totals.atoms,
        &bundle.digest()?[..16]
    );
    Ok(())
}

#[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
fn sweep(
    from_dir: &std::path::Path,
    show: usize,
    unclassified: bool,
    bearer: Option<&str>,
) -> Result<()> {
    let sections: Vec<tables::Section> =
        serde_json::from_slice(&std::fs::read(from_dir.join("sections.json"))?)?;
    let mut all = Vec::new();
    let mut totals = obligations::Coverage::default();
    let mut unresolved = 0usize;
    let mut read = 0usize;

    for section in &sections {
        let path = from_dir.join("text").join(format!("{}xml", section.number));
        let Ok(raw) = std::fs::read(&path) else {
            continue;
        };
        read += 1;
        let content = caml::parse(&raw, &section.citation())?;
        unresolved += content.irregularities.len();
        let (atoms, coverage) = obligations::extract(section, &content);
        totals.paragraphs += coverage.paragraphs;
        totals.inherited += coverage.inherited;
        totals.definitions_skipped += coverage.definitions_skipped;
        totals.unclassified += coverage.unclassified;
        totals.bearer_ambiguous += coverage.bearer_ambiguous;
        totals.with_federal_refs += coverage.with_federal_refs;
        for (key, count) in coverage.by_force {
            *totals.by_force.entry(key).or_insert(0) += count;
        }
        for (key, count) in coverage.by_bearer {
            *totals.by_bearer.entry(key).or_insert(0) += count;
        }
        all.extend(atoms);
    }
    totals.atoms = all.len();
    let binding = all.iter().filter(|a| a.force.binding()).count();

    println!("Cal. Educ. Code Part 30 \u{2014} {read} sections read");
    println!("  paragraphs          : {}", totals.paragraphs);
    println!(
        "  unresolved sequences: {unresolved} ({:.2}%)",
        100.0 * unresolved as f64 / totals.paragraphs.max(1) as f64
    );
    println!(
        "  obligation atoms    : {} ({binding} binding, {} inherited, {} definitions skipped)",
        totals.atoms, totals.inherited, totals.definitions_skipped
    );
    println!(
        "  unclassified bearer : {} ({:.1}%)",
        totals.unclassified,
        100.0 * totals.unclassified as f64 / totals.atoms.max(1) as f64
    );
    println!(
        "  ambiguous bearer    : {} ({:.1}%) \u{2014} the subject named more than one actor",
        totals.bearer_ambiguous,
        100.0 * totals.bearer_ambiguous as f64 / totals.atoms.max(1) as f64
    );
    println!("  cite federal law    : {}", totals.with_federal_refs);
    println!("  force  : {:?}", totals.by_force);
    println!("  bearer : {:?}", totals.by_bearer);

    if unclassified {
        let mut heads: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for atom in all
            .iter()
            .filter(|a| a.bearer == obligations::Bearer::Unclassified)
        {
            let words: Vec<&str> = atom.subject.split_whitespace().collect();
            let head = words[words.len().saturating_sub(4)..]
                .join(" ")
                .to_lowercase();
            *heads
                .entry(if head.is_empty() {
                    "(empty)".into()
                } else {
                    head
                })
                .or_insert(0) += 1;
        }
        let mut ranked: Vec<(&String, &usize)> = heads.iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(a.1));
        println!();
        println!("  subject phrases no pattern matched:");
        for (head, count) in ranked.iter().take(30) {
            println!("    {count:>4}  {head}");
        }
        return Ok(());
    }

    if let Some(wanted) = bearer {
        let needle = wanted.to_lowercase();
        let matched: Vec<&obligations::Atom> = all
            .iter()
            .filter(|a| a.bearer.label().to_lowercase().contains(&needle))
            .collect();
        println!();
        println!("  {} atoms bound to `{wanted}`:", matched.len());
        for atom in matched.iter().take(show.max(20)) {
            println!(
                "    {:<32} {:<9} {}",
                atom.citation,
                atom.force.label(),
                truncate(&atom.subject, 70)
            );
        }
        return Ok(());
    }

    let joined: Vec<&obligations::Atom> =
        all.iter().filter(|a| !a.federal_refs.is_empty()).collect();
    println!();
    println!(
        "  {} atoms cite federal law in their own text \u{2014} the join to aion-doe:",
        joined.len()
    );
    for atom in joined.iter().take(show) {
        println!(
            "    {:<32} {:<9} {:<30} {}",
            atom.citation,
            atom.force.label(),
            atom.bearer.label(),
            atom.federal_refs.join(", ")
        );
    }
    Ok(())
}

fn designator(paragraph: &selpa_aion::leginfo::caml::Paragraph) -> String {
    if paragraph.path.is_empty() {
        return String::new();
    }
    if paragraph.continuation {
        return "\u{2937}".to_string();
    }
    format!("({})", paragraph.path.join(")("))
}

#[allow(clippy::cast_precision_loss)]
fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1_048_576.0
}

fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    format!("{}\u{2026}", text.chars().take(width).collect::<String>())
}
