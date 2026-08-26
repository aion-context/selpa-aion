use anyhow::Result;
use clap::{Parser, Subcommand};

use selpa_aion::leginfo::{self, caml, tables, Archive};
use selpa_aion::obligations;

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

    let archive = Archive::open(&cli.biennium)?;

    match cli.command {
        Command::Sweep { .. } => unreachable!("handled above"),
        Command::Capture { out } => {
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
