use std::path::PathBuf;
use std::process;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use skill_lint::check::{self, CheckConfig};
use skill_lint::claudemd::ClaudeMdConfig;

#[derive(Parser)]
#[command(name = "skill-lint", about = "Validate Claude Code skill maps")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Report the skill-listing budget — the agent-reachable `/context`.
    ///
    /// `/context`'s Skills row is authoritative but interactive: it has no
    /// print-mode rendering (`claude -p "/context"` returns "Execution
    /// error"), so no agent, script or CI job can read it. This recomputes the
    /// same accounting from the frontmatter the platform reads.
    ///
    /// It does NOT guess which descriptions get dropped on overflow — that
    /// ordering is by invocation frequency, which is not on disk.
    Budget {
        /// Skill home(s). Repeat for each. The live listing is the UNION of
        /// every deployed home, so a single repo is a partial picture.
        #[arg(long)]
        skills_dir: Vec<PathBuf>,

        /// Discover `*/skills` homes under this workspace root instead.
        #[arg(long)]
        discover_under: Option<PathBuf>,

        /// Context window in tokens; the budget is a fraction of it.
        #[arg(long, default_value_t = 1_000_000)]
        window_tokens: usize,

        /// Budget as a fraction of the window (`skillListingBudgetFraction`).
        #[arg(long, default_value_t = skill_lint::budget::DEFAULT_BUDGET_FRACTION)]
        budget_fraction: f64,

        /// Exact character budget, overriding the window/fraction derivation
        /// (`SLASH_COMMAND_TOOL_CHAR_BUDGET`).
        #[arg(long)]
        budget_chars: Option<usize>,

        /// Per-entry cap (`skillListingMaxDescChars`).
        #[arg(long, default_value_t = skill_lint::budget::DEFAULT_MAX_DESC_CHARS)]
        max_desc_chars: usize,

        /// Ceiling on a whole `SKILL.md` in bytes, frontmatter included: an
        /// invoked skill loads the entire file. Off when absent.
        #[arg(long)]
        max_body_bytes: Option<usize>,

        /// Show this many largest entries.
        #[arg(long, default_value_t = 20)]
        top: usize,

        /// Exit non-zero when the listing is over budget, any entry is past
        /// `--max-desc-chars`, any `SKILL.md` is past `--max-body-bytes`, or
        /// any `SKILL.md` is unreadable, unparseable or description-less, for
        /// use as a gate. Without it the run is a report and exits 0 either way.
        #[arg(long)]
        strict: bool,
    },

    /// Run checks: sync, frontmatter, map integrity, version.
    Check {
        /// Path to the skills directory (contains skill subdirs).
        #[arg(long, default_value = ".")]
        skills_dir: PathBuf,

        /// Path to skill-map.d/ directory. Defaults to {skills_dir}/skill-map.d,
        /// then {skills_dir}/../skill-map.d, then falls back to skill-map.yaml.
        #[arg(long)]
        map_dir: Option<PathBuf>,

        /// Skip version check.
        #[arg(long)]
        skip_version: bool,

        /// Skip sync check.
        #[arg(long)]
        skip_sync: bool,

        /// Skip frontmatter check.
        #[arg(long)]
        skip_frontmatter: bool,

        /// Skip map integrity check.
        #[arg(long)]
        skip_map_integrity: bool,

        /// Skip link/path resolution — do the paths skill bodies point at exist?
        ///
        /// For the case where the answer is knowably unavailable (linting a
        /// corpus away from the repositories it points into), NOT for living
        /// with dead pointers: a single legitimately-absent target is declared
        /// with a `pending-path: <path> — <reason>` line in the skill body.
        #[arg(long)]
        skip_path_resolution: bool,

        /// A skill that MUST declare a `<!-- tier-ledger -->`. Repeat for each.
        ///
        /// Every declared ledger is validated unconditionally; this additionally
        /// makes its ABSENCE a failure, so a skill whose doctrine promises a
        /// tier-honest ledger cannot go green by deleting the table.
        ///
        /// There is no `--skip-skill-pointers` or `--skip-tier-ledger`: both
        /// resolve against data that travels with the corpus, so neither can be
        /// knowably-unavailable the way a sibling repo can. Living with a single
        /// finding is a scoped `pending-skill-pointer:` line, not a flag.
        #[arg(long = "require-tier-ledger")]
        require_tier_ledger: Vec<String>,

        /// Flag skills not verified within this many days as stale.
        #[arg(long)]
        max_age_days: Option<u32>,

        /// Per-entry skill-listing character cap. Descriptions longer than this
        /// are truncated by the platform and the remainder — including any
        /// trigger phrases in it — is silently discarded. Defaults to the
        /// platform default for `skillListingMaxDescChars`.
        #[arg(long, default_value_t = 1536)]
        max_desc_chars: usize,
    },

    /// Lint CLAUDE.md files — the anti-regrowth seal.
    ///
    /// A CLAUDE.md is loaded whole into every session, so its size taxes every
    /// task in the repository. Its index section states its own contract —
    /// "each line: rule + skill + long-form doc" — and then grows past it,
    /// because nothing was checking. This checks it.
    ///
    /// Baseline-debt shaped: known violations are recorded with the size they
    /// had when recorded, and only a NEW violation or a baselined item that
    /// GREW fails the run.
    Claudemd {
        /// A CLAUDE.md to lint. Repeat for each file.
        ///
        /// Which files were scanned is an OUTPUT of every run: a linter wired
        /// into one repository of seven is green because it never looked at the
        /// other six, and a run over zero files exits non-zero rather than
        /// reporting a vacuous pass.
        #[arg(long = "file")]
        files: Vec<PathBuf>,

        /// Folded-byte ceiling for one index entry.
        #[arg(long, default_value_t = skill_lint::claudemd::DEFAULT_MAX_ENTRY_BYTES)]
        max_entry_bytes: usize,

        /// Raw-byte ceiling for a whole file.
        #[arg(long, default_value_t = skill_lint::claudemd::DEFAULT_MAX_FILE_BYTES)]
        max_file_bytes: usize,

        /// Heading substring identifying the index section whose entries are
        /// measured. Bullets elsewhere in the file are prose, not entries.
        #[arg(long, default_value = skill_lint::claudemd::DEFAULT_INDEX_HEADING)]
        index_heading: String,

        /// Baseline of known debt. Without one, every existing violation fails.
        #[arg(long)]
        baseline: Option<PathBuf>,

        /// Write the current violations to this path as a baseline, then exit
        /// 0. This is what makes the gate adoptable on a file that is already
        /// in violation; it is not a way to clear a finding you just caused.
        #[arg(long)]
        write_baseline: Option<PathBuf>,

        /// Show this many largest entries.
        #[arg(long, default_value_t = 10)]
        top: usize,
    },

    /// Lint a docs index — the discovery-hole seal.
    ///
    /// An index that claims to list every page is a catalogue readers trust.
    /// This fails a page with no row (the silent discovery hole), a row naming
    /// a page that does not exist (a rename that left the index lying), and a
    /// page indexed twice. Links outside the flat docs directory — parents,
    /// subdirectories, URLs — are not this corpus's subject.
    ///
    /// Not baseline-debt shaped: every failure is a one-line fix, so the gate
    /// ships red-on-red and the fix is the discovery.
    DocsIndex {
        /// The directory of pages. Every `*.md` directly inside it is a page.
        #[arg(long)]
        docs_dir: PathBuf,

        /// The index file that claims to list them (e.g. `docs/README.md`).
        #[arg(long)]
        index_file: PathBuf,
    },

    /// Lint the metadata contract over authored documents — rung 3's
    /// machine until substrate's `checks.metadata` wires it.
    ///
    /// Every authored artifact carries YAML frontmatter — `version`,
    /// `updated`, `kind`, optional `source` — and every rendering carries
    /// none (a generated file's lock is its metadata). Baseline-debt shaped
    /// exactly like `claudemd`: a baselined file passes untouched, a new
    /// file without frontmatter fails, the baseline only shrinks.
    Metadata {
        /// A document to lint. Repeat for each file. Zero files is an error,
        /// never a pass.
        #[arg(long = "file")]
        files: Vec<PathBuf>,

        /// Baseline of known debt (files recorded without frontmatter).
        #[arg(long)]
        baseline: Option<PathBuf>,

        /// Write the current debt to this path as a baseline, then exit 0.
        #[arg(long)]
        write_baseline: Option<PathBuf>,
    },

    /// Refuse a Bash command that pipes a verification into a discarding
    /// filter — the lie-verdict lock.
    ///
    /// A pipeline's exit code is the LAST stage's, so `nix flake check |
    /// tail` reports the filter's 0 whatever the check said — and a
    /// backgrounded task's notification wears that 0 as a verdict (two red
    /// builds reported green on 2026-12-29). Runs as a PreToolUse hook on
    /// `Bash`: reads the hook event on stdin, exits 2 with the reason to
    /// block the call, 0 to allow. Fails open — unreadable input is allowed,
    /// because a guard that wedges on garbage is worse than one that misses.
    PipeGuard,

    #[command(about = "Lint every skill tagged metadata.factory for a headless reader: router, no interactive-only step without an ask, mapped tools, references, evals")]
    Headless {
        #[arg(long)]
        skills_dir: Vec<PathBuf>,
        #[arg(long)]
        tool_map: Option<PathBuf>,
        #[arg(long, default_value_t = 1)]
        min_tagged: usize,
        #[arg(long)]
        json: bool,
    },

    #[command(about = "Export the factory-tagged skill set (SKILL.md, references, index.json) to a directory; refuses when the headless lint is red")]
    Export {
        #[arg(long)]
        skills_dir: Vec<PathBuf>,
        #[arg(long)]
        tool_map: Option<PathBuf>,
        #[arg(long)]
        map_dir: Vec<PathBuf>,
        #[arg(long, default_value = "factory")]
        set: String,
        #[arg(long, default_value_t = 1)]
        min_tagged: usize,
        #[arg(long)]
        out: PathBuf,
    },

    /// Flag procedure kept in skill prose: shell fences past the glue allowance
    /// and long numbered step lists. Ratcheted: only new or grown debt fails.
    Procedure {
        #[arg(long)]
        skills_dir: Vec<PathBuf>,

        #[arg(long, default_value_t = skill_lint::procedure::DEFAULT_MAX_SHELL_LINES)]
        max_shell_lines: usize,

        #[arg(long, default_value_t = skill_lint::procedure::DEFAULT_MAX_STEPS)]
        max_steps: usize,

        /// Soft line on a whole `SKILL.md` in bytes: a body past it holds only
        /// at or under its baseline row; a new or grown one fails. Off when absent.
        #[arg(long)]
        soft_body_bytes: Option<usize>,

        #[arg(long)]
        baseline: Option<PathBuf>,

        /// Re-render every row, new debt included; a raise, so review the diff.
        #[arg(long, conflicts_with = "tighten")]
        write_baseline: Option<PathBuf>,

        /// Bank shrinks of `--baseline` into this path: rows only go down or
        /// drop, and new or grown debt is never recorded.
        #[arg(long, requires = "baseline")]
        tighten: Option<PathBuf>,
    },

    /// Refuse a paragraph that stands in more than one skill: it lives in the
    /// skill that owns the subject, and the others name that skill.
    Repeats {
        #[arg(long, required = true)]
        skills_dir: Vec<PathBuf>,

        #[arg(long, default_value_t = skill_lint::repeats::DEFAULT_MIN_BYTES)]
        min_bytes: usize,
    },

    /// Compare the skills each body names with the edges of the skill map, and
    /// refuse a skill that nothing links to and that links to nothing.
    Links {
        #[arg(long, required = true)]
        skills_dir: Vec<PathBuf>,

        #[arg(long, required = true)]
        map_dir: Vec<PathBuf>,

        /// Add the missing edges to the map files.
        #[arg(long)]
        write: bool,
    },

    /// Lint GitHub Actions workflows for inline shell — the no-shell seal.
    ///
    /// The fleet PRIME DIRECTIVE allows ~3 lines of inline glue and no more. The
    /// shape that evades it is a block-form `run:`, because that does not look
    /// like a shell script — it looks like YAML with a long string in it.
    ///
    /// Flow form (`run: cargo build`) is never a violation: a one-line
    /// invocation of a typed tool is the target shape. Comments are not counted:
    /// explaining WHY at the call site is house style and must not be taxed.
    ///
    /// Baseline-debt shaped, exactly like `claudemd`: known shell is recorded at
    /// its measured line count, and only a NEW block or a baselined block that
    /// GREW fails the run.
    Workflows {
        /// A workflow YAML to lint. Repeat for each file.
        ///
        /// Which files were scanned is an OUTPUT of every run, and a run over
        /// zero files exits non-zero rather than reporting a vacuous pass.
        #[arg(long = "file")]
        files: Vec<PathBuf>,

        /// Non-blank, non-comment lines a block-form `run:` may hold.
        #[arg(long, default_value_t = skill_lint::workflows::DEFAULT_MAX_RUN_LINES)]
        max_run_lines: usize,

        /// Baseline of known debt. Without one, every existing violation fails.
        #[arg(long)]
        baseline: Option<PathBuf>,

        /// Write the current violations to this path as a baseline, then exit 0.
        /// This is what makes the gate adoptable on a corpus already in
        /// violation; it is not a way to clear a finding you just caused.
        #[arg(long)]
        write_baseline: Option<PathBuf>,

        /// Show this many longest steps.
        #[arg(long, default_value_t = 10)]
        top: usize,
    },

    /// Measure the CLAUDE.md load chain of a session — every file Claude Code
    /// reads before the first token of work, imports included.
    ///
    /// `claudemd` measures one file; nothing measured the sum, so it regrew in
    /// silence. For each `--dir` this resolves the load set in order — the
    /// global file, then `CLAUDE.md`, `.claude/CLAUDE.md` and `CLAUDE.local.md`
    /// from `--home` down to the directory, then every `@path` they import —
    /// and reports each file and the total.
    ///
    /// A dangling `@path` fails the run: Claude Code skips it without a word.
    /// So does an import past the 5-hop limit, and a session that loads zero
    /// files (a vacuous pass). Cycles are reported, not failed.
    Chain {
        /// A session directory. Repeat for each; each is its own session with
        /// its own total.
        #[arg(long = "dir", required_unless_present = "sessions_under")]
        dirs: Vec<PathBuf>,

        /// Every directory under this root holding a `CLAUDE.md`,
        /// `.claude/CLAUDE.md` or `CLAUDE.local.md` is a session, and so is the
        /// root. Repeatable.
        /// Hidden, `target*`, `result*` and `node_modules` directories are not walked.
        #[arg(long = "sessions-under")]
        sessions_under: Vec<PathBuf>,

        /// The ledger: `session: <key> <bytes>` per session, `file: <key>
        /// <bytes>` per file over --max-file-bytes, `why: <key> = <receipt>` per
        /// raised row. Growth, an unrecorded scope and a shrink past
        /// --bank-headroom left unbanked fail; rows for scopes gone are advisory.
        #[arg(long)]
        baseline: Option<PathBuf>,

        /// Write the tightened ledger here: rows only go down, new scopes are
        /// recorded, paid debt and gone scopes are dropped.
        #[arg(long)]
        write_baseline: Option<PathBuf>,

        /// The previous ledger: any row raised against it must carry a `why:`.
        #[arg(long)]
        previous: Option<PathBuf>,

        /// Scopes deliberately not measured: `skip-context-budget: <key> <reason>`.
        #[arg(long)]
        waivers: Option<PathBuf>,

        /// Bytes a row may sit above its measurement before the unbanked shrink
        /// fails the run.
        #[arg(long, default_value_t = skill_lint::chain_ledger::DEFAULT_BANK_HEADROOM)]
        bank_headroom: usize,

        /// `$HOME`: the top of the walk and the base of `~/` imports.
        /// Defaults to the `HOME` environment variable.
        #[arg(long)]
        home: Option<PathBuf>,

        /// The global file loaded first in every session. Defaults to
        /// `<home>/.claude/CLAUDE.md`.
        #[arg(long)]
        global: Option<PathBuf>,

        /// Fail when one session's total exceeds this many bytes. Without it the
        /// total is reported, not gated.
        #[arg(long)]
        max_bytes: Option<usize>,

        /// Fail when any one loaded file exceeds this many bytes.
        #[arg(long)]
        max_file_bytes: Option<usize>,

        /// Print the report as JSON on stdout instead of text.
        #[arg(long)]
        json: bool,
    },

    /// Skill usage: record each invocation from a Claude Code hook, then report
    /// which skills are used, which are not, and the order the listing budget
    /// drops them in.
    ///
    /// `budget` cannot say which descriptions the platform drops on overflow,
    /// because that order is by invocation frequency and frequency was not on
    /// disk. `record` puts it on disk; `report` reads it back.
    Usage {
        #[command(subcommand)]
        action: UsageAction,
    },

    /// Diagnose why a skill did not fire: a ranked list of reasons, each with
    /// its evidence and the exact fix command.
    ///
    /// Checks deployment and staleness, frontmatter, the listing budget and
    /// drop order, shadowing, map integrity, the body cap, invocation flags
    /// and, given a prompt (`--prompt-file` or piped stdin), a lexical match
    /// against every deployed skill. The prompt is read and never stored;
    /// only its terms, secret-looking tokens removed, appear in the output.
    #[command(name = "why-not")]
    WhyNot(WhyNotArgs),
}

#[derive(clap::Args)]
struct PathArgs {
    /// Deployed skills home. Defaults to `$HOME/.claude/skills`.
    #[arg(long)]
    skills_dir: Option<PathBuf>,

    /// Workspace root holding the skill repos. Defaults to `$HOME/code/github/pleme-io`.
    #[arg(long)]
    workspace_root: Option<PathBuf>,

    /// Skill source home; repeat. Defaults to `<workspace-root>/*/skills`.
    #[arg(long)]
    source_dir: Vec<PathBuf>,

    /// Skill map dir; repeat. Defaults to `<workspace-root>/*/skill-map.d`.
    #[arg(long)]
    map_dir: Vec<PathBuf>,

    /// Plugin root searched for same-named skills; repeat. Defaults to `$HOME/.claude/plugins`.
    #[arg(long)]
    plugin_dir: Vec<PathBuf>,

    /// Source tree scanned for a reader of `domain_keywords`; repeat.
    #[arg(long)]
    router_root: Vec<PathBuf>,

    /// Project-scope skills home. Defaults to `<cwd>/.claude/skills`.
    #[arg(long)]
    project_skills_dir: Option<PathBuf>,

    /// The usage log. Same default as `usage record`.
    #[arg(long)]
    log: Option<PathBuf>,

    /// Context window in tokens; the listing budget is a fraction of it.
    #[arg(long, default_value_t = 1_000_000)]
    window_tokens: usize,

    /// Exact listing budget in characters, overriding `--window-tokens`.
    #[arg(long)]
    budget_chars: Option<usize>,

    /// Per-entry cap (`skillListingMaxDescChars`).
    #[arg(long, default_value_t = skill_lint::budget::DEFAULT_MAX_DESC_CHARS)]
    max_desc_chars: usize,

    /// Evaluate at this RFC 3339 instant instead of now.
    #[arg(long, hide = true)]
    now: Option<String>,

    /// Print JSON on stdout instead of text.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
struct WhyNotArgs {
    /// The skill that did not fire.
    #[arg(long)]
    skill: String,

    /// A file holding the prompt that should have fired it. Without it, stdin
    /// is read when stdin is not a terminal.
    #[arg(long)]
    prompt_file: Option<PathBuf>,

    #[command(flatten)]
    paths: PathArgs,
}

#[derive(clap::Args)]
struct MissesArgs {
    /// Window: `<N>` days, `<N>h`, `<N>d`, `<N>w`, or `all`.
    #[arg(long, default_value = "30d")]
    window: String,

    #[command(flatten)]
    paths: PathArgs,
}

#[derive(Subcommand)]
enum UsageAction {
    /// Read ONE hook event (JSON) on stdin and append a line to the usage log
    /// when it is a skill invocation.
    ///
    /// Wire it as a `PreToolUse` hook with matcher `Skill` and as a
    /// `UserPromptSubmit` hook. It never fails and never prints: a hook's exit
    /// status and stdout reach the session, so every error — malformed input,
    /// an unwritable log, a flag this binary does not know — ends in exit 0
    /// with nothing written.
    Record {
        /// Deployed skills, for validating a typed `/<name>`. Defaults to
        /// `$HOME/.claude/skills`.
        #[arg(long)]
        skills_dir: Option<PathBuf>,

        /// The log. Defaults to `$XDG_STATE_HOME/skill-lint/usage.jsonl`, else
        /// `$HOME/.local/state/skill-lint/usage.jsonl`.
        #[arg(long)]
        log: Option<PathBuf>,

        /// Do not append the per-prompt candidate line (top-3 skill names and
        /// scores, never the prompt) that `usage misses` reads.
        #[arg(long)]
        no_prompts: bool,
    },

    /// Prompts where a strong skill candidate existed and no skill fired,
    /// grouped by skill, with a miss rate and the dominant reason class.
    ///
    /// Reads only the per-prompt candidate lines `usage record` appends (ids,
    /// skill names, scores): the log holds no prompt text.
    Misses(MissesArgs),

    /// Counts per skill, deployed skills unused in the window, and the drop
    /// order the listing budget implies (least used first).
    Report(UsageReportArgs),

    #[command(
        about = "Per MCP server: calls, distinct tools used and last use in the window, then configured servers \
                 unused in it, most tool names first"
    )]
    McpReport(McpReportArgs),
}

#[derive(clap::Args)]
struct McpReportArgs {
    #[arg(long, default_value = skill_lint::usage::DEFAULT_SINCE, help = "Window: <N>h, <N>d, <N>w, or all")]
    since: String,

    #[arg(long, help = "The log. Same default as `record`")]
    log: Option<PathBuf>,

    #[arg(
        long,
        help = "A file with a top-level mcpServers map; repeat to union several. Defaults to $HOME/.claude.json, \
                the user scope every session loads"
    )]
    config: Vec<PathBuf>,

    #[arg(
        long,
        help = "A file listing tool names (mcp__<server>__<tool>, whitespace or JSON array); prices each server by \
                its tool count"
    )]
    tools: Option<PathBuf>,

    #[arg(long, hide = true)]
    now: Option<String>,

    #[arg(long, help = "Print the report as JSON on stdout instead of text")]
    json: bool,
}

#[derive(clap::Args)]
struct UsageReportArgs {
    /// Window: `<N>h`, `<N>d`, `<N>w`, or `all`.
    #[arg(long, default_value = skill_lint::usage::DEFAULT_SINCE)]
    since: String,

    /// Deployed skills to join against. Defaults to `$HOME/.claude/skills`.
    #[arg(long)]
    skills_dir: Option<PathBuf>,

    /// The log. Same default as `record`.
    #[arg(long)]
    log: Option<PathBuf>,

    /// Context window in tokens; the listing budget is a fraction of it.
    #[arg(long, default_value_t = 1_000_000)]
    window_tokens: usize,

    /// Exact listing budget in characters, overriding `--window-tokens`.
    #[arg(long)]
    budget_chars: Option<usize>,

    /// Per-entry cap (`skillListingMaxDescChars`).
    #[arg(long, default_value_t = skill_lint::budget::DEFAULT_MAX_DESC_CHARS)]
    max_desc_chars: usize,

    /// Evaluate the window at this RFC 3339 instant instead of now.
    #[arg(long, hide = true)]
    now: Option<String>,

    /// Print the report as JSON on stdout instead of text.
    #[arg(long)]
    json: bool,
}

/// Most a hook event may be. A larger one is not parsed, which records nothing.
const MAX_EVENT_BYTES: u64 = 8 << 20;

fn main() -> Result<()> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.get(1).is_some_and(|a| a == "usage") && args.get(2).is_some_and(|a| a == "record") {
        run_usage_record(args);
    }

    let cli = Cli::parse();

    match cli.command {
        Command::Budget {
            skills_dir,
            discover_under,
            window_tokens,
            budget_fraction,
            budget_chars,
            max_desc_chars,
            max_body_bytes,
            top,
            strict,
        } => run_budget(BudgetArgs {
            skills_dir,
            discover_under,
            window_tokens,
            budget_fraction,
            budget_chars,
            max_desc_chars,
            max_body_bytes,
            top,
            strict,
        }),

        Command::Check {
            skills_dir,
            skip_version,
            skip_sync,
            skip_frontmatter,
            skip_map_integrity,
            skip_path_resolution,
            require_tier_ledger,
            map_dir,
            max_age_days,
            max_desc_chars,
        } => {
            let config = CheckConfig {
                version: !skip_version,
                sync: !skip_sync,
                frontmatter: !skip_frontmatter,
                map_integrity: !skip_map_integrity,
                duplicate_concerns: !skip_map_integrity,
                path_resolution: !skip_path_resolution,
                max_age_days,
                today: None,
                max_desc_chars,
                require_tier_ledger: require_tier_ledger.into_iter().collect(),
            };

            let source = check::FsSource {
                skills_dir: &skills_dir,
                map_dir_override: map_dir.as_deref(),
            };
            let report = check::check_all(&source, &config)
                .with_context(|| format!("checking {}", skills_dir.display()))?;

            if report.is_ok() {
                eprintln!("skill-lint: all checks passed ({} skills)", report.skills_checked);
            } else {
                eprintln!("skill-lint: {} error(s):", report.errors.len());
                for err in &report.errors {
                    eprintln!("  - {err}");
                }
                process::exit(1);
            }

            Ok(())
        }

        Command::Claudemd {
            files,
            max_entry_bytes,
            max_file_bytes,
            index_heading,
            baseline,
            write_baseline,
            top,
        } => run_claudemd(
            &files,
            &ClaudeMdConfig { max_entry_bytes, max_file_bytes, index_heading },
            baseline.as_deref(),
            write_baseline.as_deref(),
            top,
        ),

        Command::Headless { skills_dir, tool_map, min_tagged, json } => {
            run_headless(&skills_dir, tool_map.as_deref(), min_tagged, json)
        }

        Command::DocsIndex { docs_dir, index_file } => {
            run_docs_index(&docs_dir, &index_file)
        }

        Command::Metadata { files, baseline, write_baseline } => {
            run_metadata(&files, baseline.as_deref(), write_baseline.as_deref())
        }

        Command::PipeGuard => run_pipe_guard(),

        Command::Export { skills_dir, tool_map, map_dir, set, min_tagged, out } => {
            run_export(&skills_dir, tool_map.as_deref(), &map_dir, &set, min_tagged, &out)
        }

        Command::Repeats { skills_dir, min_bytes } => run_repeats(&skills_dir, min_bytes),
        Command::Links { skills_dir, map_dir, write } => run_links(&skills_dir, &map_dir, write),
        Command::Procedure { skills_dir, max_shell_lines, max_steps, soft_body_bytes, baseline, write_baseline, tighten } => run_procedure(
            &skills_dir,
            skill_lint::procedure::ProcedureConfig { max_shell_lines, max_steps, soft_body_bytes },
            baseline.as_deref(),
            write_baseline.as_deref(),
            tighten.as_deref(),
        ),

        Command::Workflows { files, max_run_lines, baseline, write_baseline, top } => {
            run_workflows(&files, max_run_lines, baseline.as_deref(), write_baseline.as_deref(), top)
        }

        Command::Chain {
            dirs,
            sessions_under,
            baseline,
            write_baseline,
            previous,
            waivers,
            bank_headroom,
            home,
            global,
            max_bytes,
            max_file_bytes,
            json,
        } => {
            let ledger = LedgerArgs { baseline, write_baseline, previous, waivers, bank_headroom };
            run_chain(&dirs, &sessions_under, &ledger, home, global, max_bytes, max_file_bytes, json)
        }

        Command::Usage { action: UsageAction::Report(args) } => run_usage_report(&args),

        Command::Usage { action: UsageAction::McpReport(args) } => run_mcp_report(&args),

        Command::Usage { action: UsageAction::Misses(args) } => run_misses(&args),

        Command::WhyNot(args) => run_why_not(&args),

        // Dispatched before `Cli::parse`, so clap can never exit 2 on its behalf.
        Command::Usage { action: UsageAction::Record { .. } } => Ok(()),
    }
}

/// The `usage record` hook. Never returns, always exits 0, prints nothing.
///
/// It is dispatched before `Cli::parse` because clap exits 2 on a bad argument,
/// and exit 2 from a `PreToolUse` hook BLOCKS the tool call (from a
/// `UserPromptSubmit` hook it erases the prompt). A module that passed a flag an
/// older binary lacks would otherwise block every Skill call in every session.
/// A panic is caught and silenced for the same reason.
fn run_usage_record(args: Vec<std::ffi::OsString>) -> ! {
    use std::io::Read as _;
    use skill_lint::usage::{self, RecordEnv};

    std::panic::set_hook(Box::new(|_| {}));
    let _ = std::panic::catch_unwind(move || {
        let cli = match Cli::try_parse_from(&args) {
            Ok(cli) => cli,
            Err(e) => {
                // `--help` is a person at a terminal, never a hook.
                if matches!(e.kind(), clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion) {
                    let _ = e.print();
                }
                return;
            }
        };
        let Command::Usage { action: UsageAction::Record { skills_dir, log, no_prompts } } = cli.command else { return };
        let prompts = !no_prompts;
        let home = std::env::var_os("HOME");
        let Some(log) = log.or_else(|| usage::default_log_path(std::env::var_os("XDG_STATE_HOME"), home.clone()))
        else {
            return;
        };
        let skills_dir = skills_dir.or_else(|| usage::default_skills_dir(home));

        let mut input = Vec::new();
        if std::io::stdin().lock().take(MAX_EVENT_BYTES).read_to_end(&mut input).is_err() {
            return;
        }
        let env = RecordEnv { skills_dir: skills_dir.as_deref(), now: usage::now_secs(), nonce: usage::nonce() };
        if prompts {
            if let Some(line) = usage::prompt_line(&input, &env) {
                let _ = usage::append(&log, &line);
            }
        }
        if let Some(line) = usage::record(&input, &env) {
            let _ = usage::append(&log, &line);
        }
    });
    process::exit(0)
}

fn resolve_paths(a: &PathArgs) -> Result<(skill_lint::whynot::Paths, PathBuf, i64, usize)> {
    use skill_lint::whynot::{Overrides, Paths};

    let home = std::env::var_os("HOME").map(PathBuf::from);
    let cwd = std::env::current_dir().ok();
    let paths = Paths::resolve(
        Overrides {
            deployed: a.skills_dir.clone(),
            workspace_root: a.workspace_root.clone(),
            source_homes: a.source_dir.clone(),
            map_dirs: a.map_dir.clone(),
            plugin_roots: a.plugin_dir.clone(),
            router_roots: a.router_root.clone(),
            project_skills: a.project_skills_dir.clone(),
        },
        home.as_deref(),
        cwd.as_deref(),
    )?;
    let log = report_log(a.log.as_deref(), home.map(Into::into))?;
    let now = report_now(a.now.as_deref())?;
    let budget = a
        .budget_chars
        .unwrap_or_else(|| skill_lint::budget::budget_from_window(a.window_tokens, skill_lint::budget::DEFAULT_BUDGET_FRACTION));
    Ok((paths, log, now, budget))
}

fn read_prompt(file: Option<&std::path::Path>) -> Result<Option<String>> {
    use std::io::{IsTerminal as _, Read as _};

    let cap = skill_lint::route::MAX_PROMPT_BYTES as u64;
    let mut buf = Vec::new();
    match file {
        Some(f) => {
            std::fs::File::open(f).with_context(|| format!("opening {}", f.display()))?.take(cap).read_to_end(&mut buf)?;
        }
        None if !std::io::stdin().is_terminal() => {
            std::io::stdin().lock().take(cap).read_to_end(&mut buf)?;
        }
        None => return Ok(None),
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    Ok((!text.trim().is_empty()).then_some(text))
}

fn run_why_not(args: &WhyNotArgs) -> Result<()> {
    use skill_lint::whynot;

    let (paths, log, now, budget) = resolve_paths(&args.paths)?;
    let prompt = read_prompt(args.prompt_file.as_deref())?;
    let input = paths.input(&args.skill, &log, now, budget, args.paths.max_desc_chars, prompt.as_deref());
    let diagnosis = whynot::diagnose(&input)?;
    if args.paths.json {
        println!("{}", serde_json::to_string_pretty(&diagnosis).context("rendering JSON")?);
    } else {
        print!("{}", whynot::render(&diagnosis));
    }
    Ok(())
}

fn run_misses(args: &MissesArgs) -> Result<()> {
    use skill_lint::misses::{self, MissInput};
    use skill_lint::usage::Window;
    use skill_lint::whynot::{self, Severity};

    let label = if args.window.bytes().all(|b| b.is_ascii_digit()) && !args.window.is_empty() { format!("{}d", args.window) } else { args.window.clone() };
    let window: Window = label.parse().map_err(anyhow::Error::msg)?;
    let (paths, log, now, budget) = resolve_paths(&args.paths)?;
    let max_desc = args.paths.max_desc_chars;
    let mut classify = |skill: &str| -> Option<String> {
        let input = paths.input(skill, &log, now, budget, max_desc, None);
        let (reasons, _, _) = whynot::structural(&input).ok()?;
        reasons
            .iter()
            .find(|r| r.severity != Severity::Advisory && !matches!(r.class, whynot::Class::MapIntegrity))
            .map(|r| r.class.as_str().to_owned())
    };
    let report = misses::misses(&MissInput { log: &log, now, window, window_label: &label }, &mut classify)?;
    if args.paths.json {
        println!("{}", serde_json::to_string_pretty(&report).context("rendering JSON")?);
    } else {
        print!("{}", misses::render(&report));
    }
    Ok(())
}

/// The `usage report` subcommand.
fn run_usage_report(args: &UsageReportArgs) -> Result<()> {
    use skill_lint::usage::{self, ReportInput, Window};

    let window: Window = args.since.parse().map_err(anyhow::Error::msg)?;
    let now = report_now(args.now.as_deref())?;
    let home = std::env::var_os("HOME");
    let log = report_log(args.log.as_deref(), home.clone())?;
    let skills_dir = match &args.skills_dir {
        Some(dir) => dir.clone(),
        None => usage::default_skills_dir(home).context("HOME is unset; pass --skills-dir")?,
    };
    let budget_chars = args.budget_chars.unwrap_or_else(|| {
        skill_lint::budget::budget_from_window(args.window_tokens, skill_lint::budget::DEFAULT_BUDGET_FRACTION)
    });

    let report = usage::report(&ReportInput {
        log: &log,
        skills_dir: &skills_dir,
        now,
        window,
        window_label: &args.since,
        budget_chars,
        max_desc_chars: args.max_desc_chars,
    })?;

    if args.json {
        println!("{}", serde_json::to_string_pretty(&report).context("rendering JSON")?);
    } else {
        print_usage_report(&report);
    }
    Ok(())
}

fn report_now(now: Option<&str>) -> Result<i64> {
    match now {
        Some(ts) => skill_lint::usage::parse_rfc3339(ts).with_context(|| format!("--now '{ts}' is not RFC 3339")),
        None => Ok(skill_lint::usage::now_secs()),
    }
}

fn report_log(log: Option<&std::path::Path>, home: Option<std::ffi::OsString>) -> Result<PathBuf> {
    match log {
        Some(log) => Ok(log.to_path_buf()),
        None => skill_lint::usage::default_log_path(std::env::var_os("XDG_STATE_HOME"), home)
            .context("neither XDG_STATE_HOME nor HOME is set; pass --log"),
    }
}

fn run_mcp_report(args: &McpReportArgs) -> Result<()> {
    use skill_lint::mcp::{self, McpReportInput};
    use skill_lint::usage::Window;

    let window: Window = args.since.parse().map_err(anyhow::Error::msg)?;
    let now = report_now(args.now.as_deref())?;
    let home = std::env::var_os("HOME");
    let log = report_log(args.log.as_deref(), home.clone())?;
    let configs = if args.config.is_empty() {
        let path = mcp::default_config_path(home).context("HOME is unset; pass --config")?;
        vec![mcp::read_config(&path, false)?]
    } else {
        args.config.iter().map(|p| mcp::read_config(p, true)).collect::<Result<Vec<_>>>()?
    };
    let tools = args.tools.as_deref().map(mcp::read_tools).transpose()?;

    let report = mcp::report(McpReportInput { log: &log, now, window, window_label: &args.since, configs, tools })?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report).context("rendering JSON")?);
    } else {
        print_mcp_report(&report);
    }
    Ok(())
}

fn print_mcp_report(r: &skill_lint::mcp::McpReport) {
    let absent = if r.log_present { "" } else { "  (absent: nothing recorded yet)" };
    println!("usage log: {}{absent}", r.log);
    match &r.since {
        Some(since) => println!("window:    {} (since {since}, until {})", r.window, r.now),
        None => println!("window:    all (until {})", r.now),
    }
    println!(
        "events:    {} MCP call(s) in window; {} line(s) read, {} skill, {} malformed",
        r.events_in_window, r.lines_read, r.skill_lines, r.malformed_lines
    );
    for c in &r.configs {
        let state = if c.present { format!("{} server(s)", c.servers.len()) } else { "absent".to_owned() };
        println!("config:    {} ({state})", c.path);
    }
    println!("configured: {} distinct server(s)", r.configured);
    match &r.tools_file {
        Some(t) => println!("tools:     {} ({} tool name(s) across {} server(s))", t.path, t.tools, t.servers),
        None => println!("tools:     no --tools list given; servers are not priced by tool count"),
    }

    let count = |n: Option<usize>| n.map_or_else(|| "?".to_owned(), |n| n.to_string());
    println!("\nused in window ({}):", r.used.len());
    if !r.used.is_empty() {
        println!("  {:>5}  {:>7}  {:<20}  server", "calls", "tools", "last used");
    }
    for u in &r.used {
        let mark = match &u.config_name {
            None => "   (not configured)".to_owned(),
            Some(name) if *name != u.server => format!("   (configured as {name})"),
            Some(_) => String::new(),
        };
        let tools = format!("{}/{}", u.distinct_tools, count(u.tool_count));
        println!("  {:>5}  {:>7}  {:<20}  {}{mark}", u.calls, tools, u.last_used, u.server);
    }

    println!(
        "\nconfigured but unused in window ({}, {} tool name(s) priced) — retire candidates, most tools first:",
        r.unused.len(),
        r.unused_tool_names
    );
    if !r.unused.is_empty() {
        println!("  {:>5}  {:<20}  server", "tools", "last seen");
    }
    for u in &r.unused {
        let seen = u.last_seen.as_deref().unwrap_or("never");
        let mark = if u.config_name == u.server { String::new() } else { format!("   (configured as {})", u.config_name) };
        println!("  {:>5}  {:<20}  {}{mark}", count(u.tool_count), seen, u.server);
    }
}

fn print_usage_report(r: &skill_lint::usage::UsageReport) {
    let absent = if r.log_present { "" } else { "  (absent: nothing recorded yet)" };
    println!("usage log: {}{absent}", r.log);
    match &r.since {
        Some(since) => println!("window:    {} (since {since}, until {})", r.window, r.now),
        None => println!("window:    all (until {})", r.now),
    }
    println!(
        "events:    {} in window; {} line(s) read, {} malformed",
        r.events_in_window, r.lines_read, r.malformed_lines
    );
    println!("deployed:  {} skill(s) under {}", r.deployed, r.skills_dir);

    println!("\nused in window ({}):", r.used.len());
    if !r.used.is_empty() {
        println!("  {:>5} {:>5} {:>5}  {:<20}  skill", "total", "slash", "tool", "last used");
    }
    for u in &r.used {
        let mark = if u.deployed { "" } else { "   (not deployed)" };
        println!("  {:>5} {:>5} {:>5}  {:<20}  {}{mark}", u.total, u.slash, u.tool, u.last_used, u.skill);
    }

    println!("\ndeployed but unused in window ({}) — retire/merge candidates:", r.unused.len());
    for u in &r.unused {
        let seen = u.last_seen.as_deref().map_or_else(|| "never seen".to_owned(), |s| format!("last seen {s}"));
        println!("  {:<40} {seen}", u.skill);
    }

    let verdict = if r.drops_needed == 0 {
        format!("within the {}-char budget", r.budget_chars)
    } else {
        format!(
            "OVER the {}-char budget by {}: the first {} below go first",
            r.budget_chars,
            r.listing_chars.saturating_sub(r.budget_chars),
            r.drops_needed
        )
    };
    println!("\ndrop order, least used first — listing {} chars, {verdict}:", r.listing_chars);
    println!("  {:>5}  {:<20}  {:>7}  {:>10}  skill", "uses", "last seen", "listing", "cumulative");
    for (i, d) in r.drop_order.iter().enumerate() {
        println!(
            "  {:>5}  {:<20}  {:>7}  {:>10}  {}",
            d.uses,
            d.last_seen.as_deref().unwrap_or("never"),
            d.listing_chars,
            d.cumulative_chars,
            d.skill
        );
        if r.drops_needed > 0 && i + 1 == r.drops_needed {
            println!("  ── the listing fits once everything above this line is dropped ──");
        }
    }
}

/// The `docs-index` subcommand.
///
/// Every subcommand body lives in its own `run_*` function and `main` only
/// dispatches.
fn run_docs_index(docs_dir: &std::path::Path, index_file: &std::path::Path) -> Result<()> {
    let pages = skill_lint::docs_index::pages_in(docs_dir, index_file)?;
    let index_content = std::fs::read_to_string(index_file)
        .with_context(|| format!("reading index {}", index_file.display()))?;
    let rows = skill_lint::docs_index::scan_rows(&index_content);

    let report = skill_lint::docs_index::check(&pages, &rows, &docs_dir.display().to_string());

    // Coverage first: what was scanned is stated before any verdict, so a
    // green run over the wrong directory is visible rather than merely green.
    println!("scanned {} page(s) in {}:", pages.len(), docs_dir.display());
    println!("index {} holds {} page-shaped row(s)", index_file.display(), rows.len());

    if report.is_ok() {
        eprintln!(
            "skill-lint docs-index: all checks passed ({} page(s), {} row(s))",
            pages.len(),
            rows.len()
        );
    } else {
        eprintln!("\nskill-lint docs-index: {} error(s):", report.errors.len());
        for err in &report.errors {
            eprintln!("  - {err}");
        }
        process::exit(1);
    }

    Ok(())
}

/// The `pipe-guard` subcommand: the PreToolUse hook body.
///
/// Reads one hook event on stdin; exit 2 blocks the Bash call with the
/// reason on stderr, exit 0 allows it. Fails open on any unreadable input.
fn run_pipe_guard() -> Result<()> {
    use std::io::Read;
    let mut input = Vec::new();
    if std::io::stdin().lock().take(MAX_EVENT_BYTES).read_to_end(&mut input).is_err() {
        return Ok(());
    }
    let command: Option<String> = serde_json::from_slice::<serde_json::Value>(&input)
        .ok()
        .and_then(|event| {
            event
                .get("tool_input")
                .and_then(|tool| tool.get("command"))
                .and_then(|command| command.as_str())
                .map(str::to_string)
        });
    if let Some(why) = command.as_deref().and_then(skill_lint::pipe_guard::refusal) {
        eprintln!("{why}");
        process::exit(2);
    }
    Ok(())
}

/// The `metadata` subcommand.
///
/// Every subcommand body lives in its own `run_*` function and `main` only
/// dispatches. Coverage is part of the gate: zero files is an error, and
/// which files were scanned is an output.
fn run_metadata(
    files: &[PathBuf],
    baseline: Option<&std::path::Path>,
    write_baseline: Option<&std::path::Path>,
) -> Result<()> {
    use skill_lint::metadata::{Baseline, doc_key};

    if files.is_empty() {
        eprintln!("skill-lint metadata: no files given — a run that lints zero documents is a vacuous pass, not a success. Pass --file once per document.");
        process::exit(1);
    }
    let known = match baseline {
        Some(path) => Baseline::load(path)?,
        None => Baseline::default(),
    };

    let mut errors = Vec::new();
    let mut debt = Vec::new();
    println!("scanned {} file(s):", files.len());
    for file in files {
        let text = std::fs::read_to_string(file)
            .with_context(|| format!("reading {}", file.display()))?;
        let key = doc_key(file);
        let found = skill_lint::metadata::frontmatter(&text);
        match &found {
            Some(Ok(fm)) => println!("  {key:<44} v{}  {}  {}", fm.version, fm.updated, fm.kind),
            Some(Err(faults)) => {
                println!("  {key:<44} INVALID ({} fault(s))", faults.len());
                errors.extend(skill_lint::metadata::check(&text, &key, &known));
            }
            None => {
                println!("  {key:<44} (no frontmatter)");
                if !known.files.contains_key(&key) {
                    errors.extend(skill_lint::metadata::check(&text, &key, &known));
                }
                debt.push(key);
            }
        }
    }

    if let Some(path) = write_baseline {
        let text = Baseline::render(&debt);
        std::fs::write(path, &text)
            .with_context(|| format!("writing baseline {}", path.display()))?;
        println!(
            "\nwrote baseline {} ({} file(s) without frontmatter)",
            path.display(),
            debt.len()
        );
        return Ok(());
    }

    if errors.is_empty() {
        eprintln!(
            "skill-lint metadata: all checks passed ({} file(s), {}/{} frontmattered)",
            files.len(),
            files.len() - debt.len(),
            files.len()
        );
    } else {
        eprintln!("\nskill-lint metadata: {} error(s):", errors.len());
        for err in &errors {
            eprintln!("  - {err}");
        }
        process::exit(1);
    }

    Ok(())
}

/// The `claudemd` subcommand.
///
/// Every subcommand body lives in its own `run_*` function and `main` only
/// dispatches. Inline arms are what held `main` over `clippy::too_many_lines`
/// (202 lines at worst); with this one moved out it is under the limit.
fn run_claudemd(
    files: &[PathBuf],
    config: &ClaudeMdConfig,
    baseline: Option<&std::path::Path>,
    write_baseline: Option<&std::path::Path>,
    top: usize,
) -> Result<()> {
    use skill_lint::claudemd::{Baseline, FsDocSource};

    let known = match baseline {
        Some(path) => Baseline::load(path)?,
        None => Baseline::default(),
    };

    let source = FsDocSource { paths: files };
    let report = skill_lint::claudemd::lint_all(&source, config, known)
        .context("linting CLAUDE.md files")?;

    // Coverage is part of the gate: what was scanned is stated before
    // any verdict, so a green run over the wrong file set is visible
    // rather than merely green.
    println!("scanned {} file(s):", report.scans.len());
    for scan in &report.scans {
        match &scan.section {
            Some(section) => println!(
                "  {:<40} {:>8} B   index {:?}: {} entries",
                scan.key,
                scan.bytes,
                section.heading.trim(),
                section.entries.len()
            ),
            None => println!(
                "  {:<40} {:>8} B   no index section matching {:?}",
                scan.key, scan.bytes, config.index_heading
            ),
        }
    }

    let entries = report.entry_count();
    println!(
        "\nindex entries: {entries} across {} file(s) — {} over the {} B ceiling",
        report.scans.len(),
        report.over_ceiling(),
        config.max_entry_bytes
    );
    if let Some(median) = report.median_entry_bytes() {
        let largest = report.entries_by_size();
        println!(
            "  median {median} B, max {} B, total {} B",
            largest.first().map_or(0, |e| e.bytes),
            largest.iter().map(|e| e.bytes).sum::<usize>()
        );
        println!("  largest {top}:");
        for entry in largest.iter().take(top) {
            let over = entry.bytes.saturating_sub(config.max_entry_bytes);
            println!("    {:>6} B  (+{:>5})  {}", entry.bytes, over, entry.key);
        }
    }

    let census = report.census();
    println!("\ndirective census (a load signal, not a verdict):");
    println!("  skip-* waivers      {:>5}   {}", census.skip_total(), top_names(&census.skips));
    println!("  pending-* markers   {:>5}   {}", census.pending_total(), top_names(census.pendings()));
    println!(
        "  imperative lines    {:>5}   {}",
        census.imperative_lines,
        top_names(&census.imperatives)
    );
    println!("  \" never \" in prose  {:>5}", census.never_lowercase);

    if let Some(path) = write_baseline {
        let text = Baseline::render(&report.scans, config);
        std::fs::write(path, &text)
            .with_context(|| format!("writing baseline {}", path.display()))?;
        println!(
            "\nwrote baseline {} ({} recorded item(s))",
            path.display(),
            text.lines().filter(|l| !l.starts_with('#')).count()
        );
        return Ok(());
    }

    if report.is_ok() {
        eprintln!(
            "skill-lint claudemd: all checks passed ({} file(s), {entries} index entries)",
            report.scans.len()
        );
    } else {
        eprintln!("\nskill-lint claudemd: {} error(s):", report.errors.len());
        for err in &report.errors {
            eprintln!("  - {err}");
        }
        process::exit(1);
    }

    Ok(())
}

/// Arguments of the `budget` subcommand, bundled so the arm in `main` stays a
/// dispatch rather than a body.
struct BudgetArgs {
    skills_dir: Vec<PathBuf>,
    discover_under: Option<PathBuf>,
    window_tokens: usize,
    budget_fraction: f64,
    budget_chars: Option<usize>,
    max_desc_chars: usize,
    max_body_bytes: Option<usize>,
    top: usize,
    strict: bool,
}

/// The `budget` subcommand.
///
/// Its own function so `main` stays a dispatch; see [`run_claudemd`].
fn run_budget(args: BudgetArgs) -> Result<()> {
    let BudgetArgs {
        skills_dir,
        discover_under,
        window_tokens,
        budget_fraction,
        budget_chars,
        max_desc_chars,
        max_body_bytes,
        top,
        strict,
    } = args;

    let homes = if let Some(root) = discover_under.as_deref() {
        skill_lint::budget::discover_homes(root)
    } else if skills_dir.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        skills_dir
    };

    let budget = budget_chars
        .unwrap_or_else(|| skill_lint::budget::budget_from_window(window_tokens, budget_fraction));

    let report = skill_lint::budget::compute(&homes, budget, max_desc_chars)
        .context("computing skill-listing budget")?;

    println!("homes scanned ({}):", report.homes.len());
    for h in &report.homes {
        println!("  {h}");
    }
    println!("\nskills:            {}", report.entries.len());
    println!("listed:            {}", report.entries.iter().filter(|e| e.listed()).count());
    println!("listing chars:     {}", report.total_listing_chars);
    println!("budget chars:      {}  (estimated from a {window_tokens}-token window at {budget_fraction}; chars/token is approximate)", report.budget_chars);

    if report.over_budget() {
        println!(
            "OVER BUDGET by {} chars ({:.1}x)",
            report.overage_chars(),
            report.ratio()
        );
        println!(
            "  On overflow the platform drops descriptions starting with the skills you\n  \
             invoke LEAST. This tool cannot know that order — invocation counts are not on\n  \
             disk — so it does not guess which entries go. Run /context for the real\n  \
             post-budget size."
        );
    } else {
        println!("within budget ({} chars to spare)", report.budget_chars - report.total_listing_chars);
    }

    let truncated = report.truncated();
    if truncated.is_empty() {
        println!("\nper-entry cap ({}): all entries fit", report.max_desc_chars);
    } else {
        println!(
            "\nper-entry cap ({}): {} entries OVER, discarding {} chars outright",
            report.max_desc_chars,
            truncated.len(),
            report.total_truncated_chars()
        );
        for e in &truncated {
            println!("  {:6} over  {}", e.truncated_chars, e.name);
        }
    }

    println!("\nlargest {top}:");
    for e in report.entries.iter().take(top) {
        println!("  {:6}  {}", e.listing_chars, e.name);
    }

    if let Some(cap) = max_body_bytes {
        print_body_cap(&report, cap);
    }

    if report.findings.is_empty() {
        println!("\nevery SKILL.md parsed with a description");
    } else {
        println!(
            "\nunreadable or description-less SKILL.md: {} (not counted as authored)",
            report.findings.len()
        );
        for finding in &report.findings {
            println!("  {finding}");
        }
    }

    if strict {
        let failures = strict_failures(&report, max_body_bytes);
        if !failures.is_empty() {
            eprintln!("\nskill-lint budget --strict: {} failure(s):", failures.len());
            for failure in &failures {
                eprintln!("  - {failure}");
            }
            process::exit(1);
        }
        let body = max_body_bytes.map(|cap| format!(", every SKILL.md under {cap} bytes")).unwrap_or_default();
        eprintln!(
            "skill-lint budget --strict: within budget, every entry under the per-entry cap, every SKILL.md parsed{body}"
        );
    }
    Ok(())
}

/// Why a `--strict` budget run fails, one line per reason.
///
/// Two independent ways to lose text, so two conditions. Over the TOTAL, the
/// platform drops whole descriptions; past the PER-ENTRY cap, it cuts one
/// description mid-sentence, trigger phrases included. A strict gate that saw
/// only the first passed a corpus whose truncation report it had just printed.
///
/// A third: a `SKILL.md` the scan could not read, parse, or find a description
/// in. Skipped, it vanishes from both totals above, so the gate would pass a
/// corpus it never read — every finding is therefore a failure here.
fn strict_failures(report: &skill_lint::budget::BudgetReport, max_body_bytes: Option<usize>) -> Vec<String> {
    let mut failures = Vec::new();
    if report.over_budget() {
        failures.push(format!(
            "listing is {} chars, over the {}-char listing budget by {}",
            report.total_listing_chars,
            report.budget_chars,
            report.overage_chars()
        ));
    }
    for entry in report.truncated() {
        failures.push(format!(
            "'{}' description is {} chars, past the {}-char per-entry cap by {} — the platform discards the rest",
            entry.name, entry.desc_chars, report.max_desc_chars, entry.truncated_chars
        ));
    }
    if let Some(cap) = max_body_bytes {
        for entry in report.over_body_cap(cap) {
            failures.push(format!(
                "'{}' SKILL.md is {} bytes, past the {cap}-byte body cap by {} — loaded whole on every invocation",
                entry.name,
                entry.body_bytes,
                entry.body_bytes - cap
            ));
        }
    }
    failures.extend(report.findings.iter().map(ToString::to_string));
    failures
}

fn print_body_cap(report: &skill_lint::budget::BudgetReport, cap: usize) {
    let over = report.over_body_cap(cap);
    if over.is_empty() {
        match report.largest_body() {
            Some(largest) => println!(
                "\nSKILL.md body cap ({cap} bytes): all {} fit, largest {} bytes ({})",
                report.entries.len(),
                largest.body_bytes,
                largest.name
            ),
            None => println!("\nSKILL.md body cap ({cap} bytes): no skills scanned"),
        }
        return;
    }
    println!(
        "\nSKILL.md body cap ({cap} bytes): {} OVER, {} bytes past the cap in total",
        over.len(),
        over.iter().map(|e| e.body_bytes - cap).sum::<usize>()
    );
    for e in &over {
        println!("  {:7} bytes  {}  (+{})", e.body_bytes, e.name, e.body_bytes - cap);
    }
}

fn headless_report(
    homes: &[PathBuf],
    tool_map: Option<&std::path::Path>,
    min_tagged: usize,
) -> Result<(skill_lint::headless::ToolMap, skill_lint::headless::HeadlessReport)> {
    let tools = match tool_map {
        Some(path) => skill_lint::headless::ToolMap::load(path)?,
        None => skill_lint::headless::ToolMap::default(),
    };
    let report = skill_lint::headless::lint(homes, &tools, min_tagged).context("scanning skills")?;
    Ok((tools, report))
}

fn print_headless(report: &skill_lint::headless::HeadlessReport) {
    println!(
        "scanned {} skill(s) in {} home(s): {} tagged factory ({}), {} finding(s)",
        report.scanned,
        report.homes.len(),
        report.tagged.len(),
        report.tagged.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", "),
        report.findings.len()
    );
    for f in &report.findings {
        eprintln!("  - {} line {} [{}] {}", f.skill, f.line, f.rule, f.detail);
    }
    for e in &report.errors {
        eprintln!("  - {e}");
    }
}

fn run_headless(homes: &[PathBuf], tool_map: Option<&std::path::Path>, min_tagged: usize, json: bool) -> Result<()> {
    let (_, report) = headless_report(homes, tool_map, min_tagged)?;
    if json {
        println!(
            "{}",
            serde_json::json!({
                "scanned": report.scanned,
                "tagged": report.tagged.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
                "findings": report.findings,
                "errors": report.errors,
            })
        );
    } else {
        print_headless(&report);
    }
    if !report.is_ok() {
        process::exit(1);
    }
    Ok(())
}

fn run_export(
    homes: &[PathBuf],
    tool_map: Option<&std::path::Path>,
    map_dirs: &[PathBuf],
    set: &str,
    min_tagged: usize,
    out: &std::path::Path,
) -> Result<()> {
    let (tools, report) = headless_report(homes, tool_map, min_tagged)?;
    print_headless(&report);
    if !report.is_ok() {
        process::exit(1);
    }
    let map = if map_dirs.is_empty() { None } else { Some(skill_lint::headless::load_map_dirs(map_dirs)?) };
    let index = skill_lint::headless::export(&report, &tools, map.as_ref(), set, out)?;
    println!("exported {} skill(s) to {}", index.skills.len(), out.display());
    Ok(())
}

fn run_repeats(homes: &[PathBuf], min_bytes: usize) -> Result<()> {
    let report = skill_lint::repeats::scan(homes, min_bytes).context("scanning skills")?;
    if report.is_ok() {
        eprintln!("skill-lint repeats: all checks passed ({} skills)", report.skills);
        return Ok(());
    }
    if report.skills == 0 {
        eprintln!("skill-lint repeats: no SKILL.md found under {} home(s): a vacuous pass is a failure", homes.len());
    } else {
        eprintln!("skill-lint repeats: {} error(s):", report.repeats.len());
        for repeat in &report.repeats {
            eprintln!("  - {}", repeat.message());
        }
    }
    process::exit(1);
}

fn run_links(homes: &[PathBuf], map_dirs: &[PathBuf], write: bool) -> Result<()> {
    let scan = || -> Result<skill_lint::edges::Report> {
        skill_lint::edges::scan(homes, &skill_lint::headless::load_map_dirs(map_dirs)?).context("reading the links")
    };
    let mut report = scan()?;
    if write && !report.missing.is_empty() {
        let left = skill_lint::edges::write(map_dirs, &report.missing)?;
        eprintln!("skill-lint links: {} edge(s) added to the map", report.missing.len() - left.len());
        report = scan()?;
    }
    if report.is_ok() {
        eprintln!("skill-lint links: all checks passed ({} skills)", report.skills);
        return Ok(());
    }
    if report.skills == 0 {
        eprintln!("skill-lint links: no SKILL.md found under {} home(s): a vacuous pass is a failure", homes.len());
    } else {
        let messages = report.messages();
        eprintln!("skill-lint links: {} error(s), {} missing edge(s):", messages.len(), report.missing.len());
        for message in messages {
            eprintln!("  - {message}");
        }
    }
    process::exit(1);
}

fn run_procedure(
    homes: &[PathBuf],
    config: skill_lint::procedure::ProcedureConfig,
    baseline: Option<&std::path::Path>,
    write_baseline: Option<&std::path::Path>,
    tighten: Option<&std::path::Path>,
) -> Result<()> {
    use skill_lint::procedure::Baseline;

    let known = match baseline {
        Some(path) => Baseline::load(path)?,
        None => Baseline::default(),
    };
    let report = skill_lint::procedure::lint(homes, &config, &known).context("scanning skills")?;
    let shell = report.scans.iter().filter(|s| s.shell_over(&config) > 0).count();
    let steps = report.scans.iter().filter(|s| s.steps_over(&config) > 0).count();
    println!(
        "scanned {} skill(s) in {} home(s): {shell} with shell fences over {} lines, {steps} with step runs over {}",
        report.scans.len(),
        report.homes.len(),
        config.max_shell_lines,
        config.max_steps
    );
    if let Some(line) = config.soft_body_bytes {
        let body = report.scans.iter().filter(|s| s.body_over(&config) > 0).count();
        println!("{body} SKILL.md bod(ies) over the {line}-byte soft line");
    }

    if let Some(path) = write_baseline {
        let text = Baseline::render(&report.scans, &config);
        std::fs::write(path, &text).with_context(|| format!("writing baseline {}", path.display()))?;
        println!("wrote baseline {}", path.display());
        return Ok(());
    }

    if let Some(path) = tighten {
        let text = known.tighten(&report.scans, &config);
        std::fs::write(path, &text).with_context(|| format!("writing baseline {}", path.display()))?;
        println!("tightened baseline {}", path.display());
        return Ok(());
    }

    if report.is_ok() {
        eprintln!("skill-lint procedure: all checks passed ({} skills)", report.scans.len());
    } else {
        eprintln!("skill-lint procedure: {} error(s):", report.errors.len());
        for err in &report.errors {
            eprintln!("  - {err}");
        }
        process::exit(1);
    }
    Ok(())
}

/// The `workflows` subcommand.
///
/// Its own function so `main` stays a dispatch; see [`run_claudemd`].
fn run_workflows(
    files: &[PathBuf],
    max_run_lines: usize,
    baseline: Option<&std::path::Path>,
    write_baseline: Option<&std::path::Path>,
    top: usize,
) -> Result<()> {
    use skill_lint::workflows::{Baseline, FsWorkflowSource, WorkflowConfig};

    let config = WorkflowConfig { max_run_lines };
    let known = match baseline {
        Some(path) => Baseline::load(path)?,
        None => Baseline::default(),
    };

    let source = FsWorkflowSource { paths: files };
    let report =
        skill_lint::workflows::lint_all(&source, &config, known).context("linting workflows")?;

    // Coverage before verdict, for the same reason claudemd does it: a green run
    // over the wrong file set should be visible, not merely green.
    println!("scanned {} workflow(s):", report.scans.len());
    for scan in &report.scans {
        let over = scan.runs.iter().filter(|r| r.shell_lines > config.max_run_lines).count();
        println!(
            "  {:<44} {:>3} block run(s), {:>3} over  |  {:>3} flow run(s)",
            scan.key,
            scan.runs.len(),
            over,
            scan.flow_runs
        );
    }

    println!(
        "\nblock-form run: steps {:>5}   ({} over the {}-line glue allowance)",
        report.block_runs(),
        report.over_limit(),
        config.max_run_lines
    );
    println!(
        "flow-form run: steps  {:>5}   (the target shape — never a finding)",
        report.flow_runs()
    );
    println!(
        "inline shell lines    {:>5}   (comments and blanks excluded)",
        report.total_shell_lines()
    );

    let longest = report.runs_by_size();
    if !longest.is_empty() {
        println!("\nlongest {top}:");
        for run in longest.iter().take(top) {
            let over = run.shell_lines.saturating_sub(config.max_run_lines);
            println!(
                "  {:>4} lines  (+{:>4})  {}{}  {}:{}",
                run.shell_lines,
                over,
                run.style,
                if run.body_lines > run.shell_lines { "*" } else { " " },
                run.key,
                run.line
            );
        }
        println!("  (`*` marks a step whose body also carries comments, which are not counted)");
    }

    if let Some(path) = write_baseline {
        let text = Baseline::render(&report.scans, &config);
        std::fs::write(path, &text)
            .with_context(|| format!("writing baseline {}", path.display()))?;
        println!(
            "\nwrote baseline {} ({} recorded step(s))",
            path.display(),
            text.lines().filter(|l| !l.starts_with('#')).count()
        );
        return Ok(());
    }

    if report.is_ok() {
        eprintln!(
            "skill-lint workflows: all checks passed ({} workflow(s), {} block run(s))",
            report.scans.len(),
            report.block_runs()
        );
    } else {
        eprintln!("\nskill-lint workflows: {} error(s):", report.errors.len());
        for err in &report.errors {
            eprintln!("  - {err}");
        }
        process::exit(1);
    }

    Ok(())
}

struct LedgerArgs {
    baseline: Option<PathBuf>,
    write_baseline: Option<PathBuf>,
    previous: Option<PathBuf>,
    waivers: Option<PathBuf>,
    bank_headroom: usize,
}

impl LedgerArgs {
    const fn active(&self) -> bool { self.baseline.is_some() || self.write_baseline.is_some() }
}

fn read_ledger(path: Option<&std::path::Path>) -> Result<(skill_lint::chain_ledger::Ledger, Vec<skill_lint::LintError>)> {
    match path {
        Some(path) => {
            let text = std::fs::read_to_string(path).with_context(|| format!("reading ledger {}", path.display()))?;
            Ok(skill_lint::chain_ledger::Ledger::parse(&text))
        }
        None => Ok((skill_lint::chain_ledger::Ledger::default(), Vec::new())),
    }
}

fn chain_session_dirs(dirs: &[PathBuf], roots: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let dir = std::fs::canonicalize(dir).with_context(|| format!("resolving --dir {}", dir.display()))?;
        if seen.insert(dir.clone()) {
            out.push(dir);
        }
    }
    for root in roots {
        let root =
            std::fs::canonicalize(root).with_context(|| format!("resolving --sessions-under {}", root.display()))?;
        for dir in skill_lint::sessions::sessions_under(&root) {
            if seen.insert(dir.clone()) {
                out.push(dir);
            }
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn run_chain(
    dirs: &[PathBuf],
    roots: &[PathBuf],
    ledger_args: &LedgerArgs,
    home: Option<PathBuf>,
    global: Option<PathBuf>,
    max_bytes: Option<usize>,
    max_file_bytes: Option<usize>,
    json: bool,
) -> Result<()> {
    use skill_lint::chain::{self, ChainConfig, ChainReport, Origin, RealFs, tilde};
    use skill_lint::chain_ledger::{self, Measured, Scope};
    use skill_lint::sessions::Waivers;

    let home = match home {
        Some(home) => home,
        None => PathBuf::from(std::env::var_os("HOME").context("HOME is unset; pass --home")?),
    };
    let home = std::fs::canonicalize(&home).with_context(|| format!("resolving --home {}", home.display()))?;
    let global = global.unwrap_or_else(|| home.join(".claude/CLAUDE.md"));
    let ledger_mode = ledger_args.active();
    let file_cap = max_file_bytes;
    let config = ChainConfig {
        home,
        global,
        max_bytes,
        max_file_bytes: if ledger_mode { None } else { max_file_bytes },
    };

    let mut refusals = Vec::new();
    let waivers = match &ledger_args.waivers {
        Some(path) => {
            let text = std::fs::read_to_string(path).with_context(|| format!("reading waivers {}", path.display()))?;
            let (waivers, errors) = Waivers::parse(&text);
            refusals.extend(errors);
            waivers
        }
        None => Waivers::default(),
    };

    let mut waived = Vec::new();
    let mut sessions = Vec::new();
    for dir in chain_session_dirs(dirs, roots)? {
        let key = tilde(&dir, &config.home);
        match waivers.covering(&key) {
            Some(entry) => waived.push((key, entry.reason.clone())),
            None => sessions.push(chain::resolve(&dir, &RealFs, &config)),
        }
    }
    let report = ChainReport { sessions };

    if ledger_mode {
        let (old, errors) = read_ledger(ledger_args.baseline.as_deref())?;
        refusals.extend(errors);
        let mut measured = Measured::default();
        for session in &report.sessions {
            measured.sessions.insert(tilde(&session.dir, &config.home), session.total_bytes());
            for file in &session.files {
                let key = tilde(&file.path, &config.home);
                if file_cap.is_some_and(|cap| file.bytes > cap) || old.recorded(Scope::File, &key).is_some() {
                    measured.files.insert(key, file.bytes);
                }
            }
        }
        if let Some(path) = &ledger_args.previous {
            let (previous, errors) = read_ledger(Some(path))?;
            refusals.extend(errors);
            refusals.extend(chain_ledger::raised_without_why(&previous, &old));
        }
        let ledger = match &ledger_args.write_baseline {
            Some(path) => {
                let tightened = chain_ledger::tighten(&old, &measured, file_cap);
                std::fs::write(path, tightened.render())
                    .with_context(|| format!("writing ledger {}", path.display()))?;
                eprintln!("wrote ledger {} ({} row(s))", path.display(), tightened.len());
                tightened
            }
            None => old,
        };
        let judged = chain_ledger::judge(&ledger, &measured, ledger_args.bank_headroom);

        if json {
            let mut value: serde_json::Value =
                serde_json::from_str(&report.to_json(&config).context("rendering JSON")?).context("re-reading JSON")?;
            value["ledger"] = serde_json::json!({
                "headroom": ledger_args.bank_headroom,
                "rows": judged.rows,
                "orphans": judged.orphans,
                "waived": waived.iter().map(|(k, r)| serde_json::json!({"key": k, "reason": r})).collect::<Vec<_>>(),
            });
            println!("{}", serde_json::to_string_pretty(&value).context("rendering JSON")?);
        } else {
            for row in &judged.rows {
                let recorded = match row.judgement {
                    chain_ledger::Judgement::Shrunk { recorded, .. }
                    | chain_ledger::Judgement::Unbanked { recorded, .. }
                    | chain_ledger::Judgement::Grew { recorded, .. } => format!("{recorded}"),
                    chain_ledger::Judgement::Held => format!("{}", row.bytes),
                    chain_ledger::Judgement::Unrecorded => "-".to_owned(),
                };
                println!("{:<10} {:<7} {:>8} B  ledger {:>8}  {}", row.judgement.tag(), row.scope, row.bytes, recorded, row.key);
            }
            for orphan in &judged.orphans {
                println!(
                    "orphan     {:<7} ledger {} B  {}  (no such scope now; --write-baseline drops it)",
                    orphan.scope, orphan.recorded, orphan.key
                );
            }
            for (key, reason) in &waived {
                println!("waived     session  {key}  ({reason})");
            }
            let shrunk: usize = judged
                .rows
                .iter()
                .filter_map(|r| match r.judgement {
                    chain_ledger::Judgement::Shrunk { freed, .. } => Some(freed),
                    _ => None,
                })
                .sum();
            println!(
                "{} session(s), {} file row(s), {} orphan(s), {} waived, {shrunk} B shrunk within the {} B headroom",
                measured.sessions.len(),
                measured.files.len(),
                judged.orphans.len(),
                waived.len(),
                ledger_args.bank_headroom
            );
        }

        let errors: Vec<&skill_lint::LintError> =
            refusals.iter().chain(report.errors()).chain(judged.errors.iter()).collect();
        if errors.is_empty() {
            eprintln!("skill-lint chain: all checks passed ({} session(s) against the ledger)", report.sessions.len());
            return Ok(());
        }
        eprintln!("skill-lint chain: {} error(s):", errors.len());
        for err in errors {
            eprintln!("  - {err}");
        }
        process::exit(1);
    }

    if json {
        println!("{}", report.to_json(&config).context("rendering JSON")?);
    } else {
        let show = |path: &std::path::Path| tilde(path, &config.home);
        for session in &report.sessions {
            println!(
                "session {} — {} file(s), {} B",
                show(&session.dir),
                session.files.len(),
                session.total_bytes()
            );
            for file in &session.files {
                let (label, by) = match &file.origin {
                    Origin::Global => ("global", String::new()),
                    Origin::Chain => ("chain", String::new()),
                    Origin::Import { by, line } => ("import", format!("   <- {}:{line}", show(by))),
                };
                println!(
                    "  {:>8} B  {label:<6}  {}{}{by}",
                    file.bytes,
                    "  ".repeat(file.depth),
                    show(&file.path)
                );
            }
            match config.max_bytes {
                Some(cap) => println!("  total {} B of a {cap} B ceiling", session.total_bytes()),
                None => println!("  total {} B (no --max-bytes: reported, not gated)", session.total_bytes()),
            }
            for cycle in &session.cycles {
                println!(
                    "  cycle: {}:{} imports {}, already being loaded above it (a no-op, not a failure)",
                    show(&cycle.file),
                    cycle.line,
                    show(&cycle.target)
                );
            }
            println!();
        }
    }

    let files: usize = report.sessions.iter().map(|s| s.files.len()).sum();
    if report.is_ok() && refusals.is_empty() {
        eprintln!(
            "skill-lint chain: all checks passed ({} session(s), {files} file load(s))",
            report.sessions.len()
        );
    } else {
        let errors: Vec<_> = refusals.iter().chain(report.errors()).collect();
        eprintln!("skill-lint chain: {} error(s):", errors.len());
        for err in errors {
            eprintln!("  - {err}");
        }
        process::exit(1);
    }

    Ok(())
}

/// Render the busiest few names of a census bucket, largest first.
///
/// A bare total says the load exists; the names say where it is.
fn top_names(counts: &std::collections::BTreeMap<String, usize>) -> String {
    if counts.is_empty() {
        return String::new();
    }
    let mut pairs: Vec<(&String, &usize)> = counts.iter().collect();
    pairs.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let shown: Vec<String> =
        pairs.iter().take(6).map(|(name, count)| format!("{name} {count}")).collect();
    let suffix = if pairs.len() > 6 { format!(", +{} more", pairs.len() - 6) } else { String::new() };
    format!("({}{suffix})", shown.join(", "))
}
