//! `docs/` index linting — the discovery-hole seal.
//!
//! A docs index that claims to list every page is load-bearing the way a
//! library catalogue is: a reader (human or agent) trusts it to answer "what
//! exists". The pleme-io org docs index says so about itself — *"adding a doc
//! without adding a row here is a silent discovery hole"* — and then nothing
//! checked it, which is the same story as [`crate::claudemd`]: a contract
//! stated in prose regrows exactly the way it grew the first time.
//!
//! # What is checked, and against what
//!
//! The subject is the **flat set of `*.md` pages directly inside a docs
//! directory**. A page is indexed when the index file links it by bare name or
//! `./name`. Three failures, all structural (objective right answer, machine
//! checks, human fixes without asserting anything new about the world):
//!
//! - a page with no row (**missing**) — the silent discovery hole itself;
//! - a row naming a `.md` that is not a page (**orphan**) — a rename or
//!   deletion that left the catalogue lying;
//! - two rows for one page (**duplicate**) — the catalogue disagreeing with
//!   itself about what exists.
//!
//! Links that point elsewhere — parents (`../sibling/…`), subdirectories,
//! URLs, anchors — are not this corpus's subject and are ignored in both
//! directions: gating them here would fail correct rows, the
//! collateral-scope refusal ([`crate::error`]'s standing shape).
//!
//! # Coverage is part of the gate
//!
//! A docs directory with zero `*.md` pages fails, never passes — the same
//! vacuous-pass rule as [`crate::claudemd::DocDiscoveryChecker`]. A check wired
//! into a corpus it did not actually read is green for the worst reason.
//!
//! # No baseline
//!
//! Unlike [`crate::claudemd`] there is no adoptable debt: every failure is a
//! one-line fix (add, fix or drop a row), so the gate ships red-on-red and the
//! fix is the same act as the discovery. A baseline for this class would be an
//! amnesty with no ratchet to earn it.

use std::collections::BTreeMap;
use std::path::Path;

use crate::error::{CheckKind, LintError};
use crate::markdown::{Fences, LineKind};

/// One link in the index file that names a page-shaped target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexRow {
    /// The page name the link resolves to (`abelha.md`).
    pub target: String,
    /// 1-based line number, so a finding is navigable.
    pub line: usize,
}

/// Everything one run yields.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct DocsIndexReport {
    /// Pages found in the docs directory, sorted — the coverage output.
    pub pages: Vec<String>,
    /// Page-shaped links found in the index, in document order.
    pub rows: Vec<IndexRow>,
    /// Everything that failed.
    pub errors: Vec<LintError>,
}

impl DocsIndexReport {
    /// Returns `true` when nothing failed.
    #[must_use]
    pub fn is_ok(&self) -> bool { self.errors.is_empty() }
}

/// List the flat page set: `*.md` files directly inside `dir`, sorted, with
/// the index file itself excluded.
///
/// A catalogue does not catalogue itself: the index file routinely lives
/// inside the docs directory, and counting it as an unindexed page would fail
/// a correct corpus on a self-referential technicality — a refusal scoped
/// past its fault.
///
/// # Errors
///
/// Returns an error if the directory cannot be read. A directory that is not
/// there is a hard error, never an empty set — "cannot read the corpus" and
/// "the corpus is empty" are different facts, and confusing them is how a
/// typo'd path becomes a vacuous green.
pub fn pages_in(dir: &Path, index_file: &Path) -> anyhow::Result<Vec<String>> {
    let index_name = index_file.file_name().map(|n| n.to_string_lossy().into_owned());
    let mut pages = Vec::new();
    for entry in std::fs::read_dir(dir)
        .map_err(|e| anyhow::anyhow!("reading docs dir {}: {e}", dir.display()))?
    {
        let entry = entry.map_err(|e| anyhow::anyhow!("listing {}: {e}", dir.display()))?;
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|ext| ext == "md") {
            if let Some(name) = path.file_name() {
                let name = name.to_string_lossy().into_owned();
                if index_name.as_deref() == Some(name.as_str()) {
                    continue;
                }
                pages.push(name);
            }
        }
    }
    pages.sort();
    Ok(pages)
}

/// Is a link target this corpus's subject?
///
/// Bare `name.md` and `./name.md` are; `../x.md`, `sub/x.md`, URLs, anchors and
/// anything without a `.md` suffix are not — they point outside the flat page
/// set or at no page at all, and a gate over them would be scoped past its
/// fault.
#[must_use]
pub fn page_target(link: &str) -> Option<String> {
    if link.contains("://") || link.starts_with('#') || link.starts_with('/') {
        return None;
    }
    let target = link.strip_prefix("./").unwrap_or(link);
    if !target.ends_with(".md") || target.contains('/') || target.is_empty() {
        return None;
    }
    Some(target.to_owned())
}

/// Scan the index file for page-shaped rows.
///
/// Fenced code blocks are tracked so a link shown INSIDE a fence — an example
/// row in the documentation OF the index — cannot invent coverage.
#[must_use]
pub fn scan_rows(index_content: &str) -> Vec<IndexRow> {
    let mut fences = Fences::new();
    let mut rows = Vec::new();
    for (index, line) in index_content.lines().enumerate() {
        if fences.classify(line) != LineKind::Prose {
            continue;
        }
        for target in link_targets(line) {
            if let Some(page) = page_target(&target) {
                rows.push(IndexRow { target: page, line: index + 1 });
            }
        }
    }
    rows
}

/// Every `](…)` target in one line of prose.
fn link_targets(line: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find("](") {
        let after = &rest[open + 2..];
        if let Some(close) = after.find(')') {
            targets.push(after[..close].to_owned());
            rest = &after[close + 1..];
        } else {
            break;
        }
    }
    targets
}

/// Lint one corpus.
#[must_use]
pub fn check(pages: &[String], rows: &[IndexRow], origin: &str) -> DocsIndexReport {
    let mut errors = Vec::new();

    // Coverage first: the vacuous-pass rule.
    if pages.is_empty() {
        errors.push(LintError::NoDocsScanned {
            kind: CheckKind::DocsIndex,
            searched: origin.to_owned(),
        });
        return DocsIndexReport { pages: pages.to_vec(), rows: rows.to_vec(), errors };
    }

    let page_set: std::collections::BTreeSet<&str> =
        pages.iter().map(String::as_str).collect();

    let mut by_page: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for row in rows {
        by_page.entry(row.target.as_str()).or_default().push(row.line);
    }

    for page in &page_set {
        if !by_page.contains_key(*page) {
            errors.push(LintError::DocsIndexMissingRow {
                kind: CheckKind::DocsIndex,
                page: (*page).to_owned(),
            });
        }
    }
    for (target, lines) in &by_page {
        if !page_set.contains(*target) {
            errors.push(LintError::DocsIndexOrphanRow {
                kind: CheckKind::DocsIndex,
                target: (*target).to_owned(),
                line: lines[0],
            });
        } else if lines.len() > 1 {
            errors.push(LintError::DocsIndexDuplicateRow {
                kind: CheckKind::DocsIndex,
                page: (*target).to_owned(),
                lines: lines.clone(),
            });
        }
    }

    DocsIndexReport { pages: pages.to_vec(), rows: rows.to_vec(), errors }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(content: &str) -> Vec<IndexRow> {
        scan_rows(content)
    }

    // ───────────────────────── the gate, both directions ────────────────────

    /// RED. The hole the check exists for: a page with no row.
    #[test]
    fn a_page_with_no_row_fails() {
        let report = check(&["abelha.md".into()], &[], "<mock>");
        assert!(!report.is_ok(), "unindexed page passed");
        assert!(report.errors[0].to_string().contains("abelha.md"), "{}", report.errors[0]);
    }

    /// GREEN. A corpus where every page has exactly one row passes.
    #[test]
    fn an_indexed_corpus_passes() {
        let content = "# Docs\n\n- [a](./a.md) — one\n- [b](b.md) — two\n";
        let report = check(
            &["a.md".into(), "b.md".into()],
            &rows(content),
            "<mock>",
        );
        assert!(report.is_ok(), "indexed corpus failed: {:?}", report.errors);
    }

    #[test]
    fn an_orphan_row_fails() {
        let content = "- [a](./a.md) — one\n- [ghost](./ghost.md) — gone\n";
        let report = check(&["a.md".into()], &rows(content), "<mock>");
        let errs: Vec<String> = report.errors.iter().map(|e| e.to_string()).collect();
        assert!(errs.iter().any(|e| e.contains("ghost.md")), "{errs:?}");
    }

    #[test]
    fn a_duplicate_row_fails() {
        let content = "- [a](./a.md) — one\n- [a again](a.md) — twice\n";
        let report = check(&["a.md".into()], &rows(content), "<mock>");
        assert!(
            report.errors.iter().any(|e| e.to_string().contains("twice") || e.to_string().contains("a.md")),
            "{:?}",
            report.errors
        );
    }

    // ───────────────────────── coverage is part of the gate ─────────────────

    /// A corpus with zero pages is an error, never a pass.
    #[test]
    fn zero_pages_is_an_error_never_a_pass() {
        let report = check(&[], &rows("- [a](./a.md)\n"), "<mock>");
        assert!(!report.is_ok(), "zero-page corpus passed");
        assert!(matches!(report.errors[0], LintError::NoDocsScanned { .. }));
    }

    // ───────────────────────── scoping ──────────────────────────────────────

    /// Links out of the flat corpus are not subjects: gating them would fail
    /// correct rows.
    #[test]
    fn links_outside_the_corpus_are_ignored() {
        let content = "- [a](./a.md) — one\n\
                       - [up](../sibling/GUIDE.md) — up\n\
                       - [sub](./sub/x.md) — down\n\
                       - [web](https://x.test/a.md) — out\n\
                       - [anchor](#a-md) — here\n";
        assert_eq!(rows(content).len(), 1, "scoping leaked");
        let report = check(&["a.md".into()], &rows(content), "<mock>");
        assert!(report.is_ok(), "{:?}", report.errors);
    }

    /// A link shown inside a fence is an example, not coverage.
    #[test]
    fn a_fenced_link_is_an_example_not_a_row() {
        let content = "# Docs\n\n- [a](./a.md) — one\n\n```markdown\n- [b](./b.md) — example\n```\n";
        assert_eq!(rows(content).len(), 1);
        let report = check(&["a.md".into(), "b.md".into()], &rows(content), "<mock>");
        assert!(!report.is_ok(), "a fenced example counted as coverage");
    }

    #[test]
    fn page_target_shapes() {
        assert_eq!(page_target("a.md").as_deref(), Some("a.md"));
        assert_eq!(page_target("./a.md").as_deref(), Some("a.md"));
        assert_eq!(page_target("../x.md"), None);
        assert_eq!(page_target("sub/x.md"), None);
        assert_eq!(page_target("https://x.test/a.md"), None);
        assert_eq!(page_target("#anchor"), None);
        assert_eq!(page_target("README"), None);
    }

    // ───────────────────────── the catalogue itself ─────────────────────────

    /// The index file, when it lives inside the docs directory, is not a page:
    /// a catalogue does not catalogue itself, and counting it would fail a
    /// correct corpus on a self-referential technicality.
    #[test]
    fn the_index_file_is_not_a_page() {
        let dir = std::env::temp_dir().join(format!("skill-lint-docs-index-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("README.md"), "# Docs\n\n- [a](./a.md)\n").unwrap();
        std::fs::write(dir.join("a.md"), "# A\n").unwrap();

        let pages = pages_in(&dir, &dir.join("README.md")).unwrap();
        assert_eq!(pages, ["a.md"], "index file leaked into the page set");
        let report = check(&pages, &rows("# Docs\n\n- [a](./a.md)\n"), "<mock>");
        assert!(report.is_ok(), "{:?}", report.errors);

        std::fs::remove_dir_all(&dir).ok();
    }
}
