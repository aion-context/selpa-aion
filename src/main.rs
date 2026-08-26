use anyhow::Result;
use clap::{Parser, Subcommand};

use selpa_aion::leginfo::{self, Archive};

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
}

/// Archive sizes are around 2^30, far inside f64's exact range.
#[allow(clippy::cast_precision_loss)]
fn main() -> Result<()> {
    let cli = Cli::parse();
    let archive = Archive::open(&cli.biennium)?;

    match cli.command {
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
