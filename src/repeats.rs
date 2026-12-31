use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::markdown::{Fences, LineKind};

pub const DEFAULT_MIN_BYTES: usize = 140;

const ENTRY: &str = "SKILL.md";
const REFERENCES: &str = "references";
const KEPT_VERBATIM: &str = "archive";
const SHOWN: usize = 72;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub skill: String,
    pub file: PathBuf,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repeat {
    pub text: String,
    pub places: Vec<Place>,
}

impl Repeat {
    #[must_use]
    pub fn skills(&self) -> BTreeSet<&str> { self.places.iter().map(|p| p.skill.as_str()).collect() }

    #[must_use]
    pub fn message(&self) -> String {
        let start: String = self.text.chars().take(SHOWN).collect();
        let places: Vec<String> =
            self.places.iter().map(|p| format!("{}:{}", p.file.display(), p.line)).collect();
        format!(
            "{} bytes stand in {} skills: \"{start}…\"; keep them in the skill that owns the subject and name that skill in the others ({})",
            self.text.len(),
            self.skills().len(),
            places.join(", ")
        )
    }
}

#[derive(Debug, Clone)]
pub struct Report {
    pub skills: usize,
    pub repeats: Vec<Repeat>,
}

impl Report {
    #[must_use]
    pub fn is_ok(&self) -> bool { self.skills > 0 && self.repeats.is_empty() }
}

#[must_use]
pub fn paragraphs(content: &str) -> Vec<(usize, String)> {
    let mut fences = Fences::new();
    let mut out = Vec::new();
    let mut open: Option<(usize, Vec<&str>)> = None;
    let mut front = content.starts_with("---\n");
    for (index, line) in content.lines().enumerate() {
        if front {
            front = index == 0 || line != "---";
            continue;
        }
        let prose = fences.classify(line) == LineKind::Prose && !line.trim().is_empty();
        if prose {
            open.get_or_insert((index + 1, Vec::new())).1.extend(line.split_whitespace());
        } else if let Some((start, words)) = open.take() {
            out.push((start, words.join(" ")));
        }
    }
    if let Some((start, words)) = open {
        out.push((start, words.join(" ")));
    }
    out
}

fn entries(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let read = std::fs::read_dir(dir).map_err(|e| anyhow::anyhow!("reading {}: {e}", dir.display()))?;
    let mut paths = read.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>, _>>()?;
    paths.sort();
    Ok(paths)
}

fn pages(dir: &Path, found: &mut Vec<PathBuf>) -> anyhow::Result<()> {
    for path in entries(dir)? {
        if path.is_dir() {
            if path.file_name().is_none_or(|n| n != KEPT_VERBATIM) {
                pages(&path, found)?;
            }
        } else if path.extension().is_some_and(|e| e == "md") {
            found.push(path);
        }
    }
    Ok(())
}

pub fn scan(homes: &[PathBuf], min_bytes: usize) -> anyhow::Result<Report> {
    let mut skills = BTreeSet::new();
    let mut held: BTreeMap<String, Vec<Place>> = BTreeMap::new();
    for home in homes {
        for dir in entries(home)? {
            let entry = dir.join(ENTRY);
            if !entry.is_file() {
                continue;
            }
            let skill = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let mut files = vec![entry];
            let references = dir.join(REFERENCES);
            if references.is_dir() {
                pages(&references, &mut files)?;
            }
            for file in files {
                let content = std::fs::read_to_string(&file)
                    .map_err(|e| anyhow::anyhow!("reading {}: {e}", file.display()))?;
                for (line, text) in paragraphs(&content) {
                    if text.len() >= min_bytes {
                        held.entry(text).or_default().push(Place { skill: skill.clone(), file: file.clone(), line });
                    }
                }
            }
            skills.insert(skill);
        }
    }
    let mut repeats: Vec<Repeat> = held
        .into_iter()
        .map(|(text, places)| Repeat { text, places })
        .filter(|r| r.skills().len() > 1)
        .collect();
    repeats.sort_by_key(|r| std::cmp::Reverse(r.text.len() * (r.skills().len() - 1)));
    Ok(Report { skills: skills.len(), repeats })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: &str = "Every image is built through the one factory, so an image built outside of it is a red gate, and a missing capability is added to the factory first.";

    fn home(files: &[(&str, &str)]) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let file = home.path().join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        home
    }

    fn found(files: &[(&str, &str)]) -> Report {
        let home = home(files);
        scan(&[home.path().to_path_buf()], DEFAULT_MIN_BYTES).unwrap()
    }

    #[test]
    fn a_paragraph_in_two_skills_is_named_with_both_places() {
        let wrapped = RULE.replace(", ", ",\n");
        let report = found(&[
            ("a/SKILL.md", &format!("---\nname: a\n---\n\n{RULE}\n")),
            ("b/SKILL.md", "---\nname: b\n---\n\nshort\n"),
            ("b/references/more.md", &format!("# more\n\n{wrapped}\n")),
        ]);
        assert!(!report.is_ok());
        assert_eq!(report.repeats.len(), 1);
        let lines: Vec<_> = report.repeats[0].places.iter().map(|p| (p.skill.as_str(), p.line)).collect();
        assert_eq!(lines, [("a", 5), ("b", 3)]);
        let message = report.repeats[0].message();
        assert!(message.contains("a/SKILL.md:5") && message.contains("b/references/more.md:3"), "{message}");
    }

    #[test]
    fn one_skill_may_say_it_twice_and_short_text_is_free() {
        let twice = format!("{RULE}\n\nthen\n\n{RULE}\n");
        assert!(found(&[("a/SKILL.md", &twice), ("b/SKILL.md", "Use `a`.\n")]).is_ok());
        assert!(found(&[("a/SKILL.md", "Use `c`.\n"), ("b/SKILL.md", "Use `c`.\n")]).is_ok());
    }

    #[test]
    fn templates_front_matter_and_archives_are_not_prose() {
        let fence = format!("```\n{RULE}\n```\n");
        let front = format!("---\ndescription: {RULE}\n---\n\ntext\n");
        assert!(found(&[("a/SKILL.md", &fence), ("b/SKILL.md", &fence)]).is_ok());
        assert!(found(&[("a/SKILL.md", &front), ("b/SKILL.md", &front)]).is_ok());
        assert!(found(&[("a/SKILL.md", RULE), ("b/SKILL.md", "x\n"), ("b/references/archive/old.md", RULE)]).is_ok());
    }

    #[test]
    fn a_length_at_the_line_counts_and_one_below_does_not() {
        let at = "x".repeat(DEFAULT_MIN_BYTES);
        let below = "x".repeat(DEFAULT_MIN_BYTES - 1);
        assert_eq!(found(&[("a/SKILL.md", &at), ("b/SKILL.md", &at)]).repeats.len(), 1);
        assert!(found(&[("a/SKILL.md", &below), ("b/SKILL.md", &below)]).is_ok());
    }

    #[test]
    fn a_home_with_no_skill_is_a_failure() { assert!(!found(&[("notes/README.md", RULE)]).is_ok()); }
}
