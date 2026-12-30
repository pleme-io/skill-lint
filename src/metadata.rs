//! `metadata` — the frontmatter contract, checked.
//!
//! The renderings standard (the spec-first doctrine, §The metadata
//! contract, 2026-12-29) gives every authored artifact one YAML frontmatter shape —
//! `version`, `updated`, `kind`, optional `source` — and gives renderings
//! none at all: a generated file's lock is its metadata. Until substrate's
//! `checks.metadata` lands, this subcommand is the machine that holds the
//! contract: it validates frontmatter shape, refuses a new file that carries
//! none, and ratchets known debt through a baseline exactly like `claudemd`
//! — a baselined file passes untouched, a new file without frontmatter
//! fails, and the baseline only shrinks.
//!
//! # What is validated
//!
//! | Field | Law | Refusal |
//! |---|---|---|
//! | `version` | integer or semver; the artifact's own | missing, or not one of those |
//! | `updated` | ISO `YYYY-MM-DD`; a human-verified read | missing or unparseable |
//! | `kind` | one of the closed set (Diátaxis four + `decision` + `receipt`) | missing or unknown |
//! | `source` | a path the file renders from | free-form; the check reads it, it does not resolve it |
//! | `generated` | forbidden: a rendering carries NO frontmatter | present at all |
//!
//! Unknown fields are refused by name: the contract is closed, so a typo
//! (`updaetd`) must not pass as documentation.

use std::collections::BTreeMap;
use std::path::Path;

use crate::error::{CheckKind, LintError};
use crate::ratchet::parse_lines;

/// The closed set of kinds. Diátaxis' four, plus `decision` (MADR shape) and
/// the house `receipt`.
pub const KINDS: &[&str] = &["how-to", "reference", "explanation", "tutorial", "decision", "receipt"];

/// One document's parsed frontmatter, or the reason it has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frontmatter {
    pub version: String,
    pub updated: String,
    pub kind: String,
    pub source: Option<String>,
}

/// Baseline debt: file keys with no frontmatter, recorded deliberately.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Baseline {
    pub files: BTreeMap<String, ()>,
}

impl Baseline {
    /// Parse `file: <key>` lines; the ratchet module's grammar.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut files = BTreeMap::new();
        for (kind, key, _size) in parse_lines(text) {
            if kind == "file" {
                files.insert(key, ());
            }
        }
        Self { files }
    }

    /// Load a baseline from disk. A missing baseline is an error, not an
    /// empty one — "cannot read the baseline" and "there is no debt" are
    /// different facts (the `claudemd` rule, verbatim).
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("reading baseline {}: {e}", path.display()))?;
        Ok(Self::parse(&text))
    }

    /// Render the current debt as a baseline file.
    #[must_use]
    pub fn render(keys: &[String]) -> String {
        let mut out = String::from(
            "# skill-lint metadata baseline — authored files recorded without frontmatter.\n\
             # A baselined file passes untouched; a new file without frontmatter fails;\n\
             # the baseline only shrinks. Regenerate with --write-baseline.\n",
        );
        for key in keys {
            // The ratchet grammar is `kind: key size`; metadata debt has no
            // size to ratchet, so the column is a constant — present because
            // one grammar beats two near-identical ones.
            out.push_str(&format!("file: {key} 0\n"));
        }
        out
    }
}

/// The report key of a path: last two components, like `claudemd`'s.
#[must_use]
pub fn doc_key(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    match path.parent().and_then(Path::file_name) {
        Some(parent) if !parent.is_empty() => {
            format!("{}/{name}", parent.to_string_lossy())
        }
        _ => name,
    }
}

/// Parse one document's frontmatter, if it has one.
///
/// `None` means no frontmatter block — a state the caller judges against the
/// baseline, not an error: the whole point of the ratchet is that absence is
/// debt, not garbage.
#[must_use]
pub fn frontmatter(text: &str) -> Option<Result<Frontmatter, Vec<String>>> {
    let rest = text.strip_prefix("---\n")?;
    let end = rest.find("\n---\n")?;
    let block = &rest[..end];
    let value: serde_yaml_ng::Value = match serde_yaml_ng::from_str(block) {
        Ok(v) => v,
        Err(e) => return Some(Err(vec![format!("frontmatter is not YAML: {e}")])),
    };
    let mut faults = Vec::new();
    // YAML types a bare `version: 2` as a number and a bare flag as a bool;
    // the contract speaks scalar, so every scalar form reads.
    let get = |k: &str| {
        value.get(k).and_then(|v| match v {
            serde_yaml_ng::Value::String(s) => Some(s.clone()),
            serde_yaml_ng::Value::Number(n) => Some(n.to_string()),
            serde_yaml_ng::Value::Bool(b) => Some(b.to_string()),
            _ => None,
        })
    };

    if value.get("generated").is_some() {
        faults.push("`generated` is forbidden: a rendering carries no frontmatter; its lock is its metadata".to_string());
    }
    let version = match get("version") {
        None => {
            faults.push("`version` is missing (integer or semver, the artifact's own)".to_string());
            None
        }
        Some(v) if valid_version(&v) => Some(v),
        Some(v) => {
            faults.push(format!("`version` `{v}` is neither an integer nor semver"));
            None
        }
    };
    let updated = match get("updated") {
        None => {
            faults.push("`updated` is missing (ISO date of the last human-verified read)".to_string());
            None
        }
        Some(d) if valid_date(&d) => Some(d),
        Some(d) => {
            faults.push(format!("`updated` `{d}` is not an ISO YYYY-MM-DD date"));
            None
        }
    };
    let kind = match get("kind") {
        None => {
            faults.push(format!("`kind` is missing (one of: {})", KINDS.join(", ")));
            None
        }
        Some(k) if KINDS.contains(&k.as_str()) => Some(k),
        Some(k) => {
            faults.push(format!("`kind` `{k}` is not one of: {}", KINDS.join(", ")));
            None
        }
    };
    let source = get("source");
    let known = ["version", "updated", "kind", "source", "generated"];
    if let Some(map) = value.as_mapping() {
        for (k, _) in map {
            if let Some(name) = k.as_str() {
                if !known.contains(&name) {
                    faults.push(format!("`{name}` is not a contract field — the contract is closed, and a typo must not pass as documentation"));
                }
            }
        }
    }
    if faults.is_empty() && version.is_some() && updated.is_some() && kind.is_some() {
        Some(Ok(Frontmatter { version: version?, updated: updated?, kind: kind?, source }))
    } else {
        Some(Err(faults))
    }
}

fn valid_version(v: &str) -> bool {
    v.chars().all(|c| c.is_ascii_digit()) || {
        let parts: Vec<&str> = v.split('.').collect();
        parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
    }
}

fn valid_date(d: &str) -> bool {
    let bytes = d.as_bytes();
    bytes.len() == 10
        && bytes[0..4].iter().all(|b| b.is_ascii_digit())
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(|b| b.is_ascii_digit())
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(|b| b.is_ascii_digit())
        && d[5..7].parse::<u8>().is_ok_and(|m| (1..=12).contains(&m))
        && d[8..10].parse::<u8>().is_ok_and(|d| (1..=31).contains(&d))
}

/// Check one document. `key` is its report/baseline key.
#[must_use]
pub fn check(text: &str, key: &str, baseline: &Baseline) -> Vec<LintError> {
    match frontmatter(text) {
        Some(Ok(_)) => Vec::new(),
        Some(Err(faults)) => faults
            .into_iter()
            .map(|f| LintError::MetadataInvalid { kind: CheckKind::Metadata, file: key.to_string(), fault: f })
            .collect(),
        None if baseline.files.contains_key(key) => Vec::new(),
        None => vec![LintError::MetadataMissing {
            kind: CheckKind::Metadata,
            file: key.to_string(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "---\nversion: 2\nupdated: 2026-12-29\nkind: reference\nsource: spec/shiyou/promises.b\n---\n\n# Doc\n";

    #[test]
    fn a_frontmattered_doc_passes() {
        assert!(check(GOOD, "docs/a.md", &Baseline::default()).is_empty());
    }

    /// RED: the contract's headline refusal — a new file with no frontmatter.
    #[test]
    fn a_new_file_without_frontmatter_fails() {
        let errs = check("# Doc\n", "docs/new.md", &Baseline::default());
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(errs[0].to_string().contains("no frontmatter"), "{}", errs[0]);
    }

    /// A baselined file passes untouched; the baseline only shrinks. The
    /// fixture is what `render` writes, so the round-trip is proven.
    #[test]
    fn a_baselined_file_passes() {
        let b = Baseline::parse(&Baseline::render(&["docs/old.md".to_string()]));
        assert!(check("# Old\n", "docs/old.md", &b).is_empty());
    }

    #[test]
    fn a_rendering_that_claims_generated_is_refused() {
        let errs = check("---\ngenerated: true\nversion: 1\nupdated: 2026-12-29\nkind: reference\n---\nx", "docs/g.md", &Baseline::default());
        assert!(errs.iter().any(|e| e.to_string().contains("rendering carries no frontmatter")), "{errs:?}");
    }

    /// A typo must not pass as documentation: the contract is closed.
    #[test]
    fn an_unknown_field_is_refused_by_name() {
        let errs = check("---\nversion: 1\nupdated: 2026-12-29\nkind: how-to\nupdaetd: x\n---\ny", "docs/t.md", &Baseline::default());
        assert!(errs.iter().any(|e| e.to_string().contains("`updaetd` is not a contract field")), "{errs:?}");
    }

    #[test]
    fn a_bad_kind_names_the_closed_set() {
        let errs = check("---\nversion: 1\nupdated: 2026-12-29\nkind: story\n---\ny", "docs/k.md", &Baseline::default());
        assert!(errs.iter().any(|e| e.to_string().contains("tutorial")), "{errs:?}");
    }

    #[test]
    fn a_bad_date_is_refused() {
        let errs = check("---\nversion: 1\nupdated: 29-12-2026\nkind: how-to\n---\ny", "docs/d.md", &Baseline::default());
        assert!(errs.iter().any(|e| e.to_string().contains("not an ISO")), "{errs:?}");
    }

    #[test]
    fn versions_take_integer_or_semver() {
        assert!(valid_version("3"));
        assert!(valid_version("1.2.0"));
        assert!(!valid_version("1.2"));
        assert!(!valid_version("v3"));
    }

    #[test]
    fn months_and_days_are_ranged() {
        assert!(valid_date("2026-12-29"));
        assert!(!valid_date("2026-13-01"));
        assert!(!valid_date("2026-12-32"));
    }
}
