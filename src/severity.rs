//! Change severity. Its job here is to keep a real amendment to the Education
//! Code from being buried under the archive's daily rebuild.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    #[default]
    None,
    /// The archive was rebuilt but nothing in Part 30 moved.
    Metadata,
    /// A section's derived figures moved without its text changing.
    Routine,
    /// A section's text changed with no new effective date behind it: a
    /// correction, or a republication.
    Minor,
    /// A section took effect, was added, or stopped being operative.
    Major,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Metadata => "metadata",
            Self::Routine => "routine",
            Self::Minor => "minor",
            Self::Major => "major",
        }
    }

    pub fn headline(self) -> &'static str {
        match self {
            Self::None => "no change",
            Self::Metadata => "archive rebuilt, no change to the law",
            Self::Routine => "routine movement",
            Self::Minor => "text changed without a new effective date",
            Self::Major => "EDUCATION CODE PART 30 CHANGED",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl FromStr for Severity {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "none" => Ok(Self::None),
            "metadata" => Ok(Self::Metadata),
            "routine" => Ok(Self::Routine),
            "minor" => Ok(Self::Minor),
            "major" => Ok(Self::Major),
            other => Err(format!("unknown severity `{other}`")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_lets_max_pick_the_loudest_source() {
        let observed = [Severity::Routine, Severity::Major, Severity::Metadata];
        assert_eq!(observed.into_iter().max(), Some(Severity::Major));
    }

    #[test]
    fn a_real_amendment_outranks_a_daily_rebuild() {
        assert!(Severity::Major > Severity::Routine);
        assert!(Severity::Minor > Severity::Metadata);
    }

    #[test]
    fn parses_from_cli_text() {
        assert_eq!("Major".parse::<Severity>().unwrap(), Severity::Major);
        assert!("loud".parse::<Severity>().is_err());
    }
}
