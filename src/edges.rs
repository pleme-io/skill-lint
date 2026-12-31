use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::check::links::body_of;
use crate::check::pointers::scan_pointers;
use crate::markdown::{self, Segment};
use crate::model::SkillMap;

const ENTRY: &str = "SKILL.md";
const MAP_ROOT: &str = "config.yaml";
const FIELD: &str = "  references:";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub skills: usize,
    pub missing: Vec<Edge>,
    pub alone: Vec<String>,
}

impl Report {
    #[must_use]
    pub fn is_ok(&self) -> bool { self.skills > 0 && self.missing.is_empty() && self.alone.is_empty() }

    #[must_use]
    pub fn messages(&self) -> Vec<String> {
        let mut by_skill: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for edge in &self.missing {
            by_skill.entry(&edge.from).or_default().push(&edge.to);
        }
        let missing = by_skill.into_iter().map(|(from, to)| {
            format!("{from}: its body names {}; the map has no such edge (`links --write` adds it)", to.join(", "))
        });
        let alone = self.alone.iter().map(|name| {
            format!("{name}: no skill names it and it names none; name the skill a reader comes from, or goes to next")
        });
        missing.chain(alone).collect()
    }
}

#[must_use]
pub fn named(content: &str, known: &BTreeSet<String>) -> BTreeSet<String> {
    let body = body_of(content);
    let scan = scan_pointers(body);
    let mut found: BTreeSet<String> = scan.refs.into_iter().filter(|name| known.contains(name)).collect();
    for (_, line) in markdown::prose_lines(body) {
        for segment in markdown::segments(line) {
            let Segment::Code(text) = segment else { continue };
            let name = text.strip_prefix('/').unwrap_or(text);
            if (name.len() < text.len() || name.contains('-')) && known.contains(name) {
                found.insert(name.to_owned());
            }
        }
        for name in line.split("[[").skip(1).filter_map(|rest| rest.split_once("]]")).map(|(name, _)| name) {
            if known.contains(name) {
                found.insert(name.to_owned());
            }
        }
    }
    found.retain(|name| !scan.waived.contains(name));
    found
}

pub fn scan(homes: &[PathBuf], map: &SkillMap) -> anyhow::Result<Report> {
    let known: BTreeSet<String> = map.skills.keys().cloned().collect();
    let mut report = Report::default();
    let mut joined: BTreeSet<&str> = BTreeSet::new();
    for (name, entry) in &map.skills {
        for to in entry.references.iter().filter(|to| *to != name && known.contains(*to)) {
            joined.extend([name.as_str(), to.as_str()]);
        }
    }
    let mut present = BTreeSet::new();
    for home in homes {
        let read = std::fs::read_dir(home).map_err(|e| anyhow::anyhow!("reading {}: {e}", home.display()))?;
        for dir in read {
            let dir = dir?.path();
            let file = dir.join(ENTRY);
            if !file.is_file() {
                continue;
            }
            report.skills += 1;
            let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let Some(entry) = map.skills.get(&name) else { continue };
            let content =
                std::fs::read_to_string(&file).map_err(|e| anyhow::anyhow!("reading {}: {e}", file.display()))?;
            for to in named(&content, &known) {
                if to != name && !entry.references.contains(&to) {
                    report.missing.push(Edge { from: name.clone(), to });
                }
            }
            present.insert(name);
        }
    }
    report.missing.sort();
    let linked: BTreeSet<&str> = report.missing.iter().flat_map(|e| [e.from.as_str(), e.to.as_str()]).collect();
    report.alone = present
        .into_iter()
        .filter(|name| !joined.contains(name.as_str()) && !linked.contains(name.as_str()))
        .collect();
    Ok(report)
}

#[must_use]
pub fn with_edges(text: &str, skill: &str, targets: &[&str]) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let head = lines.iter().position(|l| l.strip_suffix(':') == Some(skill))?;
    let end = lines[head + 1..]
        .iter()
        .position(|l| l.starts_with(|c: char| !c.is_whitespace() && c != '#'))
        .map_or(lines.len(), |n| head + 1 + n);
    let mut out: Vec<String> = lines.iter().map(ToString::to_string).collect();
    match (head + 1..end).find(|&n| lines[n].starts_with(FIELD)) {
        Some(at) => {
            let value = lines[at][FIELD.len()..].trim();
            if let Some(held) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                let held = held.trim();
                let all: Vec<&str> =
                    (!held.is_empty()).then_some(held).into_iter().chain(targets.iter().copied()).collect();
                out[at] = format!("{FIELD} [{}]", all.join(", "));
            } else if value.is_empty() {
                let items = lines[at + 1..end].iter().take_while(|l| l.trim_start().starts_with("- ")).count();
                let pad = lines.get(at + 1).map_or(4, |l| l.len() - l.trim_start().len());
                let new = targets.iter().map(|to| format!("{:pad$}- {to}", ""));
                out.splice(at + 1 + items..at + 1 + items, new);
            } else {
                return None;
            }
        }
        None => {
            let last = (head..end).rev().find(|&n| !lines[n].trim().is_empty())?;
            out.insert(last + 1, format!("{FIELD} [{}]", targets.join(", ")));
        }
    }
    Some(out.join("\n") + "\n")
}

pub fn write(map_dirs: &[PathBuf], missing: &[Edge]) -> anyhow::Result<Vec<Edge>> {
    let mut left: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for edge in missing {
        left.entry(&edge.from).or_default().push(&edge.to);
    }
    for dir in map_dirs {
        let read = std::fs::read_dir(dir).map_err(|e| anyhow::anyhow!("reading {}: {e}", dir.display()))?;
        for file in read {
            let file = file?.path();
            if file.extension().is_none_or(|e| e != "yaml") || file.file_name().is_some_and(|n| n == MAP_ROOT) {
                continue;
            }
            write_file(&file, &mut left)?;
        }
    }
    Ok(left
        .into_iter()
        .flat_map(|(from, to)| to.into_iter().map(move |to| Edge { from: from.to_owned(), to: to.to_owned() }))
        .collect())
}

fn write_file(file: &Path, left: &mut BTreeMap<&str, Vec<&str>>) -> anyhow::Result<()> {
    let before = std::fs::read_to_string(file)?;
    let mut text = before.clone();
    let mut done = Vec::new();
    for (skill, targets) in left.iter() {
        if let Some(next) = with_edges(&text, skill, targets) {
            text = next;
            done.push(*skill);
        }
    }
    if done.is_empty() {
        return Ok(());
    }
    let parse = |text: &str| -> anyhow::Result<BTreeMap<String, crate::model::SkillEntry>> {
        serde_yaml_ng::from_str(text).map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))
    };
    let mut wanted = parse(&before)?;
    for skill in &done {
        if let Some(entry) = wanted.get_mut(*skill) {
            entry.references.extend(left[skill].iter().map(ToString::to_string));
        }
    }
    anyhow::ensure!(parse(&text)? == wanted, "{}: the edit would change more than the edges", file.display());
    std::fs::write(file, text)?;
    for skill in done {
        left.remove(skill);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "\
one:
  description: One
  domain: d
  repo: r
  references: [two-b]

two-b:
  description: Two
  domain: d
  repo: r
  references: []

three:
  description: Three
  domain: d
  repo: r
  references:
    - one
  concerns: [x]

four:
  description: Four
  domain: d
  repo: r
";

    fn map() -> SkillMap { SkillMap { skills: serde_yaml_ng::from_str(MAP).unwrap(), ..SkillMap::default() } }

    fn known() -> BTreeSet<String> { map().skills.into_keys().collect() }

    fn names(body: &str) -> Vec<String> { named(body, &known()).into_iter().collect() }

    fn homes(bodies: &[(&str, &str)]) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        for (name, body) in bodies {
            std::fs::create_dir_all(home.path().join(name)).unwrap();
            std::fs::write(home.path().join(name).join(ENTRY), body).unwrap();
        }
        home
    }

    fn found(bodies: &[(&str, &str)]) -> Report {
        let home = homes(bodies);
        scan(&[home.path().to_path_buf()], &map()).unwrap()
    }

    #[test]
    fn every_way_a_body_names_a_skill_is_read() {
        assert_eq!(names("go to `two-b`."), ["two-b"]);
        assert_eq!(names("run /two-b first"), ["two-b"]);
        assert_eq!(names("run `/three` first"), ["three"]);
        assert_eq!(names("see [[one]] and [[three]]"), ["one", "three"]);
    }

    #[test]
    fn a_common_word_a_command_and_a_template_name_nothing() {
        assert!(names("`one` word, one way").is_empty());
        assert!(names("`cargo run two-b`").is_empty());
        assert!(names("```\n`two-b`\n```").is_empty());
        assert!(names("---\ndescription: `two-b`\n---\n\ntext").is_empty());
        assert!(names("`two-b`\npending-skill-pointer: /two-b — a crate").is_empty());
    }

    #[test]
    fn a_name_without_an_edge_and_a_skill_alone_are_both_red() {
        let report = found(&[("one", "`two-b`"), ("two-b", "`two-b` and `/three`"), ("four", "alone")]);
        assert_eq!(report.missing, [Edge { from: "two-b".into(), to: "three".into() }]);
        assert_eq!(report.alone, ["four"]);
        assert!(!report.is_ok());
        let messages = report.messages().join("\n");
        assert!(messages.contains("two-b: its body names three") && messages.contains("four: no skill names it"), "{messages}");
    }

    #[test]
    fn a_name_in_a_body_ends_the_solitude_of_both() {
        assert!(found(&[("one", "`/four`"), ("four", "x")]).alone.is_empty());
    }

    #[test]
    fn a_home_with_no_skill_is_a_failure() {
        assert!(!found(&[]).is_ok());
        assert!(found(&[("one", "`two-b`")]).is_ok());
    }

    #[test]
    fn the_map_gains_the_edges_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("d.yaml");
        std::fs::write(&file, MAP).unwrap();
        let edge = |from: &str, to: &str| Edge { from: from.into(), to: to.into() };
        let wanted =
            [edge("four", "one"), edge("four", "three"), edge("one", "three"), edge("three", "two-b"), edge("two-b", "one")];
        let left = write(&[dir.path().to_path_buf()], &[&wanted[..], &[edge("gone", "one")]].concat()).unwrap();
        assert_eq!(left, [edge("gone", "one")]);
        let text = std::fs::read_to_string(&file).unwrap();
        let got: BTreeMap<String, crate::model::SkillEntry> = serde_yaml_ng::from_str(&text).unwrap();
        assert_eq!(got["one"].references, ["two-b", "three"]);
        assert_eq!(got["two-b"].references, ["one"]);
        assert_eq!(got["three"].references, ["one", "two-b"]);
        assert_eq!(got["three"].concerns, ["x"]);
        assert_eq!(got["four"].references, ["one", "three"]);
        assert_eq!(text.lines().count(), MAP.lines().count() + 2);
    }

    #[test]
    fn a_list_this_writer_cannot_read_is_left_and_named() {
        let dir = tempfile::tempdir().unwrap();
        let odd = "one:\n  description: One\n  domain: d\n  repo: r\n  references: [two-b,\n    three]\n";
        std::fs::write(dir.path().join("d.yaml"), odd).unwrap();
        let edge = Edge { from: "one".into(), to: "four".into() };
        assert_eq!(write(&[dir.path().to_path_buf()], std::slice::from_ref(&edge)).unwrap(), [edge]);
        assert_eq!(std::fs::read_to_string(dir.path().join("d.yaml")).unwrap(), odd);
    }
}
