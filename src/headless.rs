use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::markdown::{Fences, LineKind};
use crate::model::{FactoryMeta, SkillFrontmatter, SkillMap};

pub const RULE_ROUTER: &str = "H1-router";
pub const RULE_INTERACTIVE: &str = "H2-interactive";
pub const RULE_TOOL: &str = "H3-tool";
pub const RULE_REFERENCE: &str = "H4-reference";
pub const RULE_EVALS: &str = "H5-evals";

pub const INDEX_VERSION: &str = "1";

const INTERACTIVE: &[&str] = &[
    "ask the user",
    "ask the operator",
    "confirm with the user",
    "confirm with the operator",
    "operator says go",
    "operator's go",
    "operator's explicit go",
    "owner's explicit go",
    "wait for the user",
    "wait for the operator",
    "prompt the user",
    "the user runs",
    "the user types",
    "the user picks",
    "askuserquestion",
    "interactively",
];

const ASK_CHANNEL: &[&str] = &[
    "ukagai",
    "an ask",
    "typed ask",
    "human ask",
    "human-ask",
    "waitingforoperator",
    "approval_class",
    "outward_write",
    "gate_red_past_ceiling",
    "go_before_apply",
];

const HARNESS_ONLY: &[&str] = &[
    "AskUserQuestion",
    "TodoWrite",
    "WebFetch",
    "WebSearch",
    "SendMessage",
    "TaskStop",
    "TaskOutput",
    "EnterWorktree",
    "NotebookEdit",
    "Workflow tool",
    "Agent tool",
    "Skill tool",
    "Task tool",
    "Monitor tool",
];

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct ToolMap {
    #[serde(default)]
    pub tools: BTreeMap<String, String>,
}

impl ToolMap {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|e| anyhow::anyhow!("reading tool map {}: {e}", path.display()))?;
        serde_yaml_ng::from_str(&text).map_err(|e| anyhow::anyhow!("parsing tool map {}: {e}", path.display()))
    }

    #[must_use]
    pub fn equivalent(&self, key: &str) -> Option<&str> {
        self.tools.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub skill: String,
    pub line: usize,
    pub rule: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct Tagged {
    pub name: String,
    pub dir: PathBuf,
    pub content: String,
    pub frontmatter: SkillFrontmatter,
    pub factory: FactoryMeta,
}

#[derive(Debug, Clone, Default)]
pub struct HeadlessReport {
    pub homes: Vec<String>,
    pub scanned: usize,
    pub tagged: Vec<Tagged>,
    pub findings: Vec<Finding>,
    pub errors: Vec<String>,
}

impl HeadlessReport {
    #[must_use]
    pub fn is_ok(&self) -> bool { self.findings.is_empty() && self.errors.is_empty() }
}

fn body_with_offset(content: &str) -> (usize, &str) {
    let Some(rest) = content.strip_prefix("---") else { return (0, content) };
    match rest.find("\n---") {
        Some(end) => {
            let after = &rest[end + 4..];
            let skipped = content[..content.len() - after.len()].lines().count();
            (skipped, after.split_once('\n').map_or("", |(_, b)| b))
        }
        None => (0, content),
    }
}

fn word_at(line: &str, at: usize, len: usize) -> bool {
    let before = line[..at].chars().next_back();
    let after = line[at + len..].chars().next();
    let edge = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
    edge(before) && edge(after)
}

fn find_words(line: &str, word: &str) -> bool {
    let mut from = 0;
    while let Some(i) = line[from..].find(word) {
        let at = from + i;
        if word_at(line, at, word.len()) {
            return true;
        }
        from = at + word.len();
    }
    false
}

#[must_use]
pub fn tool_mentions(line: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for name in HARNESS_ONLY {
        if find_words(line, name) {
            out.insert((*name).to_string());
        }
    }
    let mut from = 0;
    while let Some(i) = line[from..].find("mcp__") {
        let at = from + i;
        let end = line[at..].find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')).map_or(line.len(), |e| at + e);
        out.insert(line[at..end].to_string());
        from = end;
    }
    let mut from = 0;
    while let Some(i) = line[from..].find(" MCP") {
        let at = from + i;
        if word_at(line, at + 1, 3) {
            let head = line[..at].trim_end_matches(['`', '*']);
            let start = head.rfind(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_')).map_or(0, |s| s + 1);
            let word = &head[start..];
            if !word.is_empty() && !word.eq_ignore_ascii_case("the") && !word.eq_ignore_ascii_case("an") && !word.eq_ignore_ascii_case("a") {
                out.insert(format!("{word} MCP"));
            }
        }
        from = at + 4;
    }
    let mut parts = line.split('`');
    parts.next();
    while let Some(code) = parts.next() {
        let slash = code.strip_prefix('/').is_some_and(|rest| {
            !rest.is_empty()
                && rest.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                && rest.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        });
        if slash {
            out.insert(code.to_string());
        }
        parts.next();
    }
    out.into_iter().collect()
}

#[must_use]
pub fn interactive_step(line: &str) -> Option<&'static str> {
    let lower = line.to_ascii_lowercase();
    let hit = INTERACTIVE.iter().find(|p| lower.contains(*p))?;
    if ASK_CHANNEL.iter().any(|m| lower.contains(m)) { None } else { Some(hit) }
}

fn reference_mentions(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = line[from..].find("references/") {
        let at = from + i;
        let end = line[at..]
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '/' | '-' | '_' | '.')))
            .map_or(line.len(), |e| at + e);
        let path = line[at..end].trim_end_matches('.');
        if path.ends_with(".md") {
            out.push(path.to_string());
        }
        from = end;
    }
    out
}

#[must_use]
pub fn lint_one(skill: &Tagged, tools: &ToolMap) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut push = |line: usize, rule: &'static str, detail: String| out.push(Finding { skill: skill.name.clone(), line, rule, detail });
    let fm = &skill.frontmatter;
    let keywords = fm.metadata.as_ref().map_or(0, |m| m.domain_keywords.len());
    if fm.description.as_deref().is_none_or(|d| d.trim().is_empty()) {
        push(1, RULE_ROUTER, "no description: the router indexes skills by description".into());
    }
    if keywords == 0 && skill.factory.routes.is_empty() {
        push(1, RULE_ROUTER, "no domain_keywords and no factory.routes: an envelope has nothing to match".into());
    }
    if skill.factory.evals.is_empty() {
        push(1, RULE_EVALS, "factory.evals is empty: name at least one task this skill must carry headless".into());
    }
    let (offset, body) = body_with_offset(&skill.content);
    let mut fences = Fences::new();
    for (index, line) in body.lines().enumerate() {
        if fences.classify(line) != LineKind::Prose {
            continue;
        }
        let at = offset + index + 1;
        if let Some(hit) = interactive_step(line) {
            push(at, RULE_INTERACTIVE, format!("'{hit}' with no human-ask channel on the line (name the ukagai ask and its reason)"));
        }
        for tool in tool_mentions(line) {
            if tools.equivalent(&tool).is_none() {
                push(at, RULE_TOOL, format!("'{tool}' is a harness-only tool with no row in the factory tool map"));
            }
        }
        for path in reference_mentions(line) {
            if !skill.dir.join(&path).is_file() {
                push(at, RULE_REFERENCE, format!("'{path}' does not exist beside SKILL.md"));
            }
        }
    }
    out
}

pub fn collect(homes: &[PathBuf]) -> anyhow::Result<(Vec<String>, usize, Vec<Tagged>, Vec<String>)> {
    let mut scanned_homes = Vec::new();
    let mut scanned = 0usize;
    let mut tagged: BTreeMap<String, Tagged> = BTreeMap::new();
    let mut errors = Vec::new();
    for home in homes {
        scanned_homes.push(home.display().to_string());
        let read = std::fs::read_dir(home).map_err(|e| anyhow::anyhow!("reading {}: {e}", home.display()))?;
        let mut dirs: Vec<PathBuf> = read.filter_map(Result::ok).map(|e| e.path()).collect();
        dirs.sort();
        for dir in dirs {
            let path = dir.join("SKILL.md");
            if !path.is_file() {
                continue;
            }
            scanned += 1;
            let content = std::fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("reading {}: {e}", path.display()))?;
            let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let frontmatter = match SkillFrontmatter::parse(&content) {
                Ok(fm) => fm,
                Err(e) => {
                    errors.push(format!("{name}: frontmatter does not parse: {e}"));
                    continue;
                }
            };
            let Some(factory) = frontmatter.metadata.as_ref().and_then(|m| m.factory.clone()) else { continue };
            if tagged.contains_key(&name) {
                errors.push(format!("{name}: tagged factory in two homes; one skill name, one source"));
                continue;
            }
            tagged.insert(name.clone(), Tagged { name, dir, content, frontmatter, factory });
        }
    }
    Ok((scanned_homes, scanned, tagged.into_values().collect(), errors))
}

pub fn lint(homes: &[PathBuf], tools: &ToolMap, min_tagged: usize) -> anyhow::Result<HeadlessReport> {
    let (homes, scanned, tagged, mut errors) = collect(homes)?;
    if tagged.len() < min_tagged {
        errors.push(format!(
            "{} skill(s) tagged metadata.factory across {} home(s), {min_tagged} required: a vacuous pass is a failure",
            tagged.len(),
            homes.len()
        ));
    }
    let findings = tagged.iter().flat_map(|t| lint_one(t, tools)).collect();
    Ok(HeadlessReport { homes, scanned, tagged, findings, errors })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IndexFile {
    pub path: String,
    pub bytes: usize,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IndexSkill {
    pub name: String,
    pub description: String,
    pub keywords: Vec<String>,
    pub routes: Vec<String>,
    pub evals: Vec<String>,
    pub references: Vec<String>,
    pub body: IndexFile,
    pub files: Vec<IndexFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Index {
    pub kuden: String,
    pub set: String,
    pub skills: Vec<IndexSkill>,
    pub tools: BTreeMap<String, String>,
}

pub fn load_map_dirs(dirs: &[PathBuf]) -> anyhow::Result<SkillMap> {
    let mut map = SkillMap::default();
    for dir in dirs {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|e| anyhow::anyhow!("reading map dir {}: {e}", dir.display()))?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "yaml") && p.file_name().is_some_and(|n| n != "config.yaml"))
            .collect();
        files.sort();
        for file in files {
            let text = std::fs::read_to_string(&file)?;
            let entries: BTreeMap<String, crate::model::SkillEntry> =
                serde_yaml_ng::from_str(&text).map_err(|e| anyhow::anyhow!("parsing {}: {e}", file.display()))?;
            map.skills.extend(entries);
        }
    }
    Ok(map)
}

fn title_of(text: &str, fallback: &str) -> String {
    let (_, body) = body_with_offset(text);
    body.lines()
        .find_map(|l| l.strip_prefix('#').map(|h| h.trim_start_matches('#').trim().to_string()))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

fn copy_file(from: &Path, root: &Path, rel: &str) -> anyhow::Result<IndexFile> {
    let text = std::fs::read_to_string(from).map_err(|e| anyhow::anyhow!("reading {}: {e}", from.display()))?;
    let to = root.join(rel);
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&to, &text).map_err(|e| anyhow::anyhow!("writing {}: {e}", to.display()))?;
    Ok(IndexFile { path: rel.to_string(), bytes: text.len(), title: title_of(&text, rel) })
}

pub fn export(report: &HeadlessReport, tools: &ToolMap, map: Option<&SkillMap>, set: &str, out: &Path) -> anyhow::Result<Index> {
    anyhow::ensure!(report.is_ok(), "the headless lint is red ({} finding(s), {} error(s)): nothing is exported", report.findings.len(), report.errors.len());
    let names: BTreeSet<&str> = report.tagged.iter().map(|t| t.name.as_str()).collect();
    let mut skills = Vec::new();
    for t in &report.tagged {
        let body = copy_file(&t.dir.join("SKILL.md"), out, &format!("{}/SKILL.md", t.name))?;
        let mut files = Vec::new();
        let refs = t.dir.join("references");
        if refs.is_dir() {
            let mut entries: Vec<PathBuf> = std::fs::read_dir(&refs)?.filter_map(Result::ok).map(|e| e.path()).collect();
            entries.sort();
            for p in entries.into_iter().filter(|p| p.extension().is_some_and(|e| e == "md")) {
                let file = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                files.push(copy_file(&p, out, &format!("{}/references/{file}", t.name))?);
            }
        }
        let references = map
            .and_then(|m| m.skills.get(&t.name))
            .map(|e| e.references.iter().filter(|r| names.contains(r.as_str())).cloned().collect())
            .unwrap_or_default();
        let meta = t.frontmatter.metadata.clone().unwrap_or_default();
        skills.push(IndexSkill {
            name: t.name.clone(),
            description: t.frontmatter.description.clone().unwrap_or_default(),
            keywords: meta.domain_keywords,
            routes: t.factory.routes.clone(),
            evals: t.factory.evals.clone(),
            references,
            body,
            files,
        });
    }
    let index = Index { kuden: INDEX_VERSION.into(), set: set.into(), skills, tools: tools.tools.clone() };
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("index.json"), serde_json::to_string_pretty(&index)? + "\n")?;
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(dir: &Path, name: &str, content: &str) {
        std::fs::create_dir_all(dir.join(name)).unwrap();
        std::fs::write(dir.join(name).join("SKILL.md"), content).unwrap();
    }

    const CLEAN: &str = "---\nname: a\ndescription: \"Do a\"\nmetadata:\n  domain_keywords: [a]\n  factory:\n    routes: [gate:x]\n    evals: [\"do a\"]\n---\n# a\n\nRead the grafana MCP `query_prometheus` series.\n";

    fn map() -> ToolMap {
        ToolMap { tools: BTreeMap::from([("grafana MCP".into(), "the metrics reader".into())]) }
    }

    #[test]
    fn a_clean_tagged_skill_passes_and_untagged_skills_are_ignored() {
        let home = tempfile::TempDir::new().unwrap();
        skill(home.path(), "a", CLEAN);
        skill(home.path(), "b", "---\nname: b\ndescription: b\n---\nask the user, then use AskUserQuestion\n");
        let r = lint(&[home.path().to_path_buf()], &map(), 1).unwrap();
        assert_eq!(r.scanned, 2);
        assert_eq!(r.tagged.len(), 1);
        assert!(r.is_ok(), "{:?} {:?}", r.findings, r.errors);
    }

    #[test]
    fn a_planted_interactive_step_is_red_and_an_ask_channel_clears_it() {
        let home = tempfile::TempDir::new().unwrap();
        skill(home.path(), "a", &format!("{CLEAN}\nThen ask the operator for a go.\n"));
        let r = lint(&[home.path().to_path_buf()], &map(), 1).unwrap();
        assert_eq!(r.findings.iter().map(|f| (f.rule, f.line)).collect::<Vec<_>>(), [(RULE_INTERACTIVE, 14)]);
        assert!(interactive_step("ask the operator through an ask (ukagai)").is_none());
    }

    #[test]
    fn a_planted_unmapped_tool_is_red() {
        let home = tempfile::TempDir::new().unwrap();
        skill(home.path(), "a", &format!("{CLEAN}\nRead pods with the engenho MCP, run `/contextualizify`, call `mcp__x__y`.\n"));
        let r = lint(&[home.path().to_path_buf()], &map(), 1).unwrap();
        let tools: Vec<_> = r.findings.iter().filter(|f| f.rule == RULE_TOOL).map(|f| f.detail.clone()).collect();
        assert_eq!(tools.len(), 3, "{tools:?}");
    }

    #[test]
    fn fenced_lines_are_examples_not_steps() {
        let home = tempfile::TempDir::new().unwrap();
        skill(home.path(), "a", &format!("{CLEAN}\n```\nask the user\n```\n"));
        assert!(lint(&[home.path().to_path_buf()], &map(), 1).unwrap().is_ok());
    }

    #[test]
    fn missing_router_evals_and_reference_are_each_red() {
        let home = tempfile::TempDir::new().unwrap();
        skill(home.path(), "a", "---\nname: a\nmetadata:\n  factory: {}\n---\nSee `references/gone.md`.\n");
        let r = lint(&[home.path().to_path_buf()], &ToolMap::default(), 1).unwrap();
        let rules: BTreeSet<_> = r.findings.iter().map(|f| f.rule).collect();
        assert_eq!(rules, BTreeSet::from([RULE_ROUTER, RULE_EVALS, RULE_REFERENCE]));
    }

    #[test]
    fn zero_tagged_is_a_failure_when_one_is_required() {
        let home = tempfile::TempDir::new().unwrap();
        skill(home.path(), "b", "---\nname: b\ndescription: b\n---\n");
        assert!(!lint(&[home.path().to_path_buf()], &ToolMap::default(), 1).unwrap().is_ok());
        assert!(lint(&[home.path().to_path_buf()], &ToolMap::default(), 0).unwrap().is_ok());
    }

    #[test]
    fn export_writes_the_set_and_an_index_and_refuses_when_red() {
        let home = tempfile::TempDir::new().unwrap();
        skill(home.path(), "a", CLEAN);
        std::fs::create_dir_all(home.path().join("a/references")).unwrap();
        std::fs::write(home.path().join("a/references/deep.md"), "# Deep\nmore\n").unwrap();
        let out = tempfile::TempDir::new().unwrap();
        let r = lint(&[home.path().to_path_buf()], &map(), 1).unwrap();
        let index = export(&r, &map(), None, "factory", out.path()).unwrap();
        assert_eq!(index.skills[0].files[0].title, "Deep");
        assert_eq!(index.skills[0].body.title, "a");
        assert!(out.path().join("a/references/deep.md").is_file());
        let back: Index = serde_json::from_str(&std::fs::read_to_string(out.path().join("index.json")).unwrap()).unwrap();
        assert_eq!(back, index);
        skill(home.path(), "a", &format!("{CLEAN}\nask the user\n"));
        let red = lint(&[home.path().to_path_buf()], &map(), 1).unwrap();
        assert!(export(&red, &map(), None, "factory", tempfile::TempDir::new().unwrap().path()).is_err());
    }
}
