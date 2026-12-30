# Skill-Lint

> **★★★ CSE / Knowable Construction.** This repo operates under **Constructive Substrate Engineering**. The Compounding Directive (operational rules: solve once, load-bearing fixes only, idiom-first, models stay current, direction beats velocity) is in the org-level pleme-io/CLAUDE.md ★★★ section. Read it before non-trivial changes.

skill-lint — validate Claude Code skill maps

## The structural / freshness split

Checks fall in two families, and the split decides what may gate CI.

**Structural — always-on, gateable.** `discovery`, `version`, `sync`,
`frontmatter`, `map-integrity`, `listing-budget`, `path-resolution`. Each has an
objective right answer a machine checks and a human fixes without asserting
anything new about the world.

`claudemd-entry`, `claudemd-file` and `claudemd-chain` are structural too, but
they belong to the `claudemd` and `chain` subcommands rather than to `check` — they lint `CLAUDE.md` files, not
skills, and pretending a document is a skill directory would make the shared
context's field names lie.

**Freshness — opt-in (`--max-age-days`), advisory.** `staleness`, `references`.
Clearing one of these means a human actually re-read the skill. A bot bumping a
date to go green manufactures a false claim, which is worse than the stale one
it replaced — so a CI gate that forces that bump is a false-claim factory.

## `pending-path:` — the path-resolution waiver

`path-resolution` reads each `SKILL.md` body and resolves what it points at:
relative markdown links (`[text](./path)`, `[text](../path)`) against the
skill's own directory, and backticked `` `<repo>/<path>` `` against the root
holding sibling repositories — the latter only when that repository is present
locally, so an uncloned repo is silence, never a finding.

A target that is legitimately absent is *declared*, not silenced, with a line in
the skill body:

```
pending-path: sui/sui-store/src/postgres.rs — ships on the tiered-backend branch, unmerged
```

The waiver is scoped to the exact path it names; the trailing reason is for the
human reader. A waiver written inside a fenced code block is an example of a
waiver, not a waiver — fenced blocks are out of scope in both directions, so the
check never fires on the documentation OF a path.

`--skip-path-resolution` exists for the case where the answer is knowably
unavailable (linting a corpus away from the repositories it points into), not
for living with dead pointers.

## `claudemd` — the anti-regrowth seal

A `CLAUDE.md` is loaded whole into every session before the first token of work,
so its size is a standing tax on every task in the repository. The org file
reached 295,821 B; its `## ★★ Substrate primitive index` section alone reached
137,663 B — 46.5% of the file — while the section's OWN header declares the
contract every entry is meant to obey:

> Each line: **rule** + skill (if any) + long-form doc.

62 of 68 entries violated it. The contract was stated and never enforced, which
is the whole story: a sprint cut the file back, and without a gate it regrows
exactly as it grew the first time.

```
skill-lint claudemd --file docs/pleme-io-CLAUDE.md --baseline .claudemd-baseline
```

Three measurements, one verdict:

| What | Unit | Gated? |
|---|---|---|
| Each index-section entry | folded bytes, ceiling `--max-entry-bytes` (400) | yes |
| The whole file | raw bytes, ceiling `--max-file-bytes` (256 KiB) | yes |
| `skip-*` / `pending-*` / hard-imperative census | counts | **no** — a load signal |

**Folded, not raw, per entry.** Same normalization as
[`budget::fold`](src/budget.rs): runs of whitespace collapse to one space, so an
entry measures the same whether it was written on one line or hard-wrapped at 80
columns. Without folding the ceiling would be a rule about line-breaking. The
whole-FILE number is raw bytes, because that is literally what gets loaded.

**Bytes, not chars.** This corpus is dense with `★`, `—`, `§` and CJK; a char
count would systematically understate what an entry costs.

**The census is never a verdict.** There is no defensible threshold for "how
many waivers is too many", so the totals are printed and nothing else. A number
nobody prints is a number nobody watches.

**Coverage is part of the gate.** Which files were scanned is an OUTPUT of every
run, and a run over zero files exits non-zero — a linter wired into one
repository of seven is green because it never looked at the other six.

### The baseline is a ratchet, not an amnesty

The live file still carries ~63 over-ceiling entries. A gate that goes red on
every run is a gate that gets skipped, so known debt is recorded — **with the
size it had when recorded**:

```
skill-lint claudemd --file docs/pleme-io-CLAUDE.md --write-baseline .claudemd-baseline
```

```
file: docs/pleme-io-CLAUDE.md 282648
entry: docs/pleme-io-CLAUDE.md::OPERATING-THEORY 2893
```

Only two things fail: an over-ceiling item the baseline does not name, and a
baselined item that has **grown** past its recorded size. A pure allowlist would
let a baselined 1,400 B entry drift to 8,000 B in silence — which is precisely
the failure mode being sealed.

### The bullet-matching trap

Index entries are written `- **…` — **except** the ones written `- ★…`. A
scanner that matches only `- **` does not merely *miss* a star-prefixed entry: it
**welds** that entry's bytes onto the one above it, because an entry runs until
the next bullet the scanner recognizes. The original audit of the live file
reported an 8,434 B entry that did not exist — one real entry plus the 4,139 B
star-prefixed entry beneath it, fused by the matcher. A wrong number attributed
to a named entry is worse than silence, because it looks like a measurement.

The single live star-prefixed entry has since been normalized, so **the corpus
can no longer exercise this**. The fixtures in
`claudemd::tests::a_star_prefixed_entry_is_not_welded_onto_the_one_above_it` and
`claudemd_counts_a_star_prefixed_bullet_as_its_own_entry` are the only coverage
there is; deleting them silently removes the only thing standing between this
tool and the bug it was written to avoid repeating.

## `docs-index` — the discovery-hole seal

The org docs index calls an unlisted page *"a silent discovery hole"*: a
catalogue readers trust, stated in prose, never checked — the `claudemd`
story for discovery instead of size. Structural, so it is gateable:

```
skill-lint docs-index --docs-dir docs/pleme-io-docs --index-file docs/pleme-io-docs/README.md
```

- **Pages**: every `*.md` directly inside `--docs-dir`, except the index file
  itself — a catalogue does not catalogue itself, and counting it would fail a
  correct corpus on a self-referential technicality.
- **Rows**: markdown links to a bare or `./` page name, in prose (a fenced
  link is an example, not coverage). Links to parents, subdirectories, URLs
  and anchors are not this corpus's subject and are ignored in both
  directions — a refusal scoped to its fault.
- **Fails**: a page with no row (missing), a row naming a page that does not
  exist (orphan — a rename that left the index lying), a page indexed twice.
  Zero pages found is an error, never a pass.
- **Not baseline-debt shaped**: every failure is a one-line fix, so the gate
  ships red-on-red and the fix is the discovery.

## `procedure` — skills stay thin orchestration

A skill body is a token-cheap orchestration of typed program invocations
(operator, 2026-10-16); deterministic logic lives in blue, tatara-lisp or Rust.
`procedure` flags the two shapes that mean the logic stayed in prose:

```
skill-lint procedure --skills-dir <home>... --baseline <file>
```

- a shell-tagged fence (`bash`, `sh`, `shell`, `zsh`, `console`, …) with more
  than `--max-shell-lines` (3) non-blank, non-comment lines; an untagged fence
  is output, not shell;
- a run of more than `--max-steps` (7) top-level numbered items in prose.

Baselined with the shared ratchet (`shell: <skill> <lines>`,
`steps: <skill> <count>`): only a new or grown violation fails, and zero
skills scanned fails. The fleet baseline is `nix/parts/skill-procedure.baseline`,
run by the nix repo's `context-budget` check.

## `chain` — what one session actually loads

`claudemd` measures one file. Claude Code never loads one file: a session
started in directory `D` reads the global `~/.claude/CLAUDE.md`, every
`CLAUDE.md` from `$HOME` down to `D`, and every `@path` those files import,
recursively. Nothing measured that sum, so it regrew in silence — ~130k chars
for a session in `pleme-io/nix`, measured 2026-10-01.

```
skill-lint chain --dir ~/code/github/pleme-io/nix --dir ~ --max-bytes 150000
```

```
session ~/code/github/pleme-io/nix — 11 file(s), 133339 B
     33313 B  global  ~/.claude/CLAUDE.md
      2046 B  chain   ~/CLAUDE.md
       957 B  import    ~/code/github/pleme-io/nix/docs/knowledge/home/INDEX.md   <- ~/CLAUDE.md:58
      ...
     21204 B  chain   ~/code/github/pleme-io/nix/CLAUDE.md
     17498 B  import    ~/code/github/pleme-io/nix/docs/knowledge/nix/INDEX.md   <- ~/code/github/pleme-io/nix/CLAUDE.md:182
  total 133339 B of a 150000 B ceiling
```

**Load order.** `--global` (default `<home>/.claude/CLAUDE.md`), then, root-most
first, each directory's `CLAUDE.md`, `.claude/CLAUDE.md` and `CLAUDE.local.md`,
each file followed depth-first by what it imports. A file reached twice loads
once (keyed on its canonical path), so `~/.claude/CLAUDE.md` is not counted
again in a session started in `$HOME`.

**Imports.** `@path` at line start or after whitespace, in prose. `~/` resolves
against `--home`, an absolute path stands, anything else resolves against the
IMPORTING file's directory; `#fragment` is dropped. Inside a fence or an inline
code span it is an example, not an import.

**What fails.** A total over `--max-bytes`; a file over `--max-file-bytes`; an
import whose target is not a file (Claude Code skips it without a word, so a
dangling import looks exactly like a working one); an import past the 5-hop
limit (dropped the same way); a session that loads zero files (a vacuous
pass). Without the two ceilings the sizes are reported, not gated. A cycle is
reported and never fails: the second visit costs nothing.

**What it does not model.** Indented code blocks and HTML comments (an `@path`
there is read as an import — loud, never silently uncounted); directories
above `$HOME` (Claude Code walks to `/`; the walk stops at `--home` so fixtures
stay hermetic); import approval and file-type filters (every import counts, so
the total is a ceiling); `.claude/rules/`.

`--json` prints the same report as one JSON document: per session, `dir`,
`total_bytes`, the ceilings, `files` (`path`, `bytes`, `depth`, `origin` —
`global` / `chain` / `import` — `imported_by`, `line`), `cycles` and `errors`.

### The ledger — a byte gate is a ratchet

A fixed per-session ceiling covers only the directories someone listed: blue
loaded 78,020 B with a 28,952 B `CLAUDE.md` (2026-10-22) and no gate measured
it. With `--baseline` / `--write-baseline` the ceiling is the recorded
measurement per scope, and coverage is discovered, not listed:

```
skill-lint chain --home H --sessions-under H --max-file-bytes 25000 \
  --baseline L [--waivers W] [--previous OLD] [--bank-headroom 2048]
```

- `--sessions-under R`: R plus every directory under it with a chain file
  (hidden, `target*`, `result*`, `node_modules` not walked). Repeatable, and
  combines with `--dir`.
- Ledger rows, one ratchet each (`crate::ratchet`, which is `joeira-ratchet`):
  `session: <dir> <bytes>` for every session, `file: <path> <bytes>` for every
  file over `--max-file-bytes` (recorded debt that may only shrink).
- Verdicts: **Unrecorded** (no row: red; a new scope is recorded on purpose),
  **Grew** (red), **Held**, **Shrunk** within `--bank-headroom` (green, reported),
  **Unbanked** shrink past the headroom (red: bank it), **orphan** row for a
  scope gone (advisory, never red).
- `--write-baseline` only lowers: new scopes recorded, shrinks banked, paid file
  debt and orphans dropped, a grown row kept (still red). A raise is a hand edit
  with `why: <key> = <receipt>` naming a world-fact or a `merlin` A/B; an empty
  or dangling `why` is refused, and `--previous OLD` refuses any row raised
  against OLD without one. That a receipt is true is review, not a check.
- `--waivers W`: `skip-context-budget: <key> <reason>` excludes a session and
  everything under it; no reason is refused.
- With a ledger, `--max-file-bytes` selects file debt instead of failing; the
  per-session ceiling is the ledger. `--max-bytes` stays for a world-fact cap.

The fleet ledger is `nix/parts/context-budget.baseline`, run by the nix repo's
`context-budget` check and tightened by `nix run .#context-budget-tighten`.

## `usage` — which skills are actually invoked

`budget` will not guess which descriptions the platform drops on overflow: that
order is by invocation frequency, and frequency was not on disk. `usage` puts it
there. `usage record` runs as a Claude Code hook (`PreToolUse` with matcher
`Skill`, and `UserPromptSubmit`) and appends one line per skill invocation to
`$XDG_STATE_HOME/skill-lint/usage.jsonl` (else `~/.local/state/…`):

```json
{"ts":"2026-10-01T14:33:05Z","event":"PreToolUse","skill":"bidama","trigger":"tool","session_id":"…","cwd":"/…","transcript_path":"/…","tool_input":{"skill":"bidama"}}
```

`trigger` is `tool` (the model called the `Skill` tool; the name is
`tool_input.skill`, measured from recorded transcripts, with `command` / `name`
read defensively and the raw `tool_input` kept) or `slash` (the prompt starts
with `/<name>` and `<name>` is a deployed `~/.claude/skills/<name>/SKILL.md`, so
`/clear` is not a skill). `transcript_path` and `tool_input` are omitted when
absent.

**The recorder never touches the session.** A hook's exit status and stdout
reach the agent: exit 2 blocks the tool call or erases the prompt, and a
`UserPromptSubmit` hook's stdout is added to the context. So every failure —
malformed input, an unwritable log, a panic, and a flag this binary does not
know — ends in exit 0 with nothing printed and nothing written. `usage record`
is dispatched before `Cli::parse` for that last one: clap exits 2 on a bad
argument. One `write` per line on an `O_APPEND` file, so concurrent sessions
interleave whole lines.

```
skill-lint usage report [--since 30d|12h|2w|all] [--skills-dir ~/.claude/skills] [--json]
```

Per skill in the window: total, slash, tool, last used. Then deployed skills
with no use in the window (retire/merge candidates, with their last use ever),
skills used but not deployed (plugins, retired ones), and the **drop order**:
every deployed skill least used first — never-seen before seen-long-ago — with
its listing cost and the cumulative chars freed, marking where the listing
would fit (`--budget-chars` / `--window-tokens`, as `budget`). A missing log is
zero events, not an error; an unreadable line is counted as malformed, never
silently dropped. MCP lines in the same log are counted as `mcp_lines`, not
malformed.

### MCP servers — `usage mcp-report`

Every configured MCP server costs every session its tool names and its
instruction block, used or not. Wired as a `PreToolUse` hook with matcher
`mcp__.*`, `usage record` also writes one line per MCP tool call:

```json
{"ts":"2026-10-01T14:33:05Z","event":"PreToolUse","trigger":"mcp","server":"github","tool":"get_me","session_id":"…","cwd":"/…"}
```

`tool_name` `mcp__<server>__<tool>` is split at the first `__` after the
prefix. **No `tool_input` is ever stored for an MCP call**: arguments carry
queries and secrets. Only `PreToolUse` counts, as for skills.

```
skill-lint usage mcp-report [--since 30d] [--config ~/.claude.json]... [--tools <names-file>] [--json]
```

Per server in the window: calls, distinct tools used (and, with `--tools`, out
of how many it registers), last use, and whether it is configured. Then the
configured servers with no call in the window, the retire candidates, ranked by
tool count (unknown last) with their last use ever.

- **Configured set:** the top-level `mcpServers` map of each `--config` file
  (repeatable, unioned; `.mcp.json` has the same shape). The default is
  `$HOME/.claude.json`, the user scope every session loads; that is where
  blackmatter-claude merges its declared servers. `_retiredMcpServers` and
  per-project `projects.<dir>.mcpServers` are not read: they do not load in
  every session. A missing default is reported as `present: false`; a missing
  explicit `--config` fails.
- **Name join:** a configured name maps to its tool prefix the way Claude Code
  builds it (every char outside `[A-Za-z0-9_-]` becomes `_`), so `my.server`
  matches `mcp__my_server__*`. Servers used but not in any config (claude.ai
  connectors, plugins) are listed as not configured.
- **Tool counts:** nothing on disk lists a server's tools, so `--tools` takes a
  file of `mcp__<server>__<tool>` names (whitespace-separated or a JSON array;
  anything else is ignored), such as a pasted deferred-tool listing.

## `why-not` and `usage misses` — remediating a skill that did not fire

```
skill-lint why-not --skill <name> [--prompt-file F | stdin] [--json]
skill-lint usage misses [--window 30|30d|all] [--json]
```

**What reaches the model.** The listing carries name plus description (see
`budget`). `metadata.domain_keywords` is read by no hook or router: `why-not`
scans the claude, pleme and nix repos for a reader on every run and prints the
denominator (measured 2026-10-21: 0 of 18,864 source files). Keywords score
separately as "invisible to the model"; only name and description count toward
the score, so a keyword suggestion is documentation, never a routing fix.

**Checks, ranked blocking, likely, advisory:** `not_deployed` (absent or
dangling under the deployed home), `stale_deploy` (deployed text differs from
source: a push without a rebuild; content is compared, because store files carry
no useful mtime), `frontmatter_invalid` (parse, description present, 60-char cap,
no first or second person, name equals directory), `user_only`
(`disable-model-invocation`; `allowed-tools` alone never blocks), `dropped_by_budget`
(inside `usage report`'s drop order), `description_truncated`, `shadowed`
(project scope, a second source home, a same-named plugin skill), `map_integrity`
(entry, domain, references, dead body links), `body_over_cap` (12,000 bytes),
and with a prompt `outranked` and `lexical_gap`.

**The score** (`route.rs`). Terms: lowercase alphanumeric words of 3 to 24
chars, stopwords dropped, plural `s`/`ies`/`es` stemmed. Weight: idf =
ln(1 + N/df) over the deployed skills. Score in 0..1000 = weight of the prompt's
known terms found in the skill's name or description, divided by the weight of
all known terms. A skill is a candidate with at least 2 matched terms; strong
means 400 or more. Terms no skill mentions are ignored in the denominator and
offered as candidate trigger terms when another skill knows them.

**Privacy.** The prompt is read for scoring and never stored. Whitespace tokens
that look like secrets (known prefixes, 20+ chars mixing character classes, long
hex) are dropped before scoring. `usage record` appends one extra line per
prompt: `ts`, `event`, `id` (hash of session, time, nonce: no prompt bytes),
`session_id`, and the top 3 `{skill, permille}`. Whether a skill followed is
computed at read time: a skill line in the same session before the next prompt.
`--no-prompts` turns the line off. Tests: `tests/prompts.rs`.

**`usage misses`** lists prompts with a strong candidate and no skill fired,
grouped by skill, with a miss rate and the dominant class: a structural class
from `why-not` (`not_deployed`, `dropped_by_budget`, `stale_deploy`, ...), else
`outranked` (a higher candidate in the logged top 3), `lexical_gap` (score under
500), else `unexplained` (the lexical match was strong and the model still did
not invoke it).

## `pipe-guard` — the lie-verdict lock

A verification piped into a discarding filter cannot report its own verdict:
the pipeline's exit code is the filter's, so `nix flake check | tail` says 0
whatever happened — and a backgrounded task's notification wears that 0 as
the verdict. Two red builds reported `exit code 0` on 2026-12-29
(`nix/docs/knowledge/code/feedback_background_pipe_hides_red.md`).

```
skill-lint pipe-guard   # reads the PreToolUse Bash event on stdin
```

Exit 2 blocks the call with the reason; 0 allows it. Only a command that
runs a verification (`nix flake check`, `nix build`, `cargo test`, `blue
test`, …) AND pipes into `tail`/`head`/`wc` (single `|`, not `||`) is
refused — reading a file through `tail` is fine. Fails open: unreadable
input is allowed, because a guard that wedges on garbage is worse than one
that misses. Wired as a `PreToolUse` hook on `Bash` in blackmatter-claude
(`pipeGuard.enable`, on by default), beside `usage record`.

## `metadata` — the frontmatter contract, checked

Every authored artifact carries YAML frontmatter — `version` (integer or
semver), `updated` (ISO date of the last human-verified read), `kind` (the
closed set: how-to, reference, explanation, tutorial, decision, receipt) and
optional `source` (what it renders from) — and every rendering carries none:
a generated file's lock is its metadata. The contract is closed; an unknown
field is refused by name, so a typo cannot pass as documentation.

```
skill-lint metadata --file docs/a.md --file docs/b.md [--baseline FILE] [--write-baseline FILE]
```

Baseline-debt shaped exactly like `claudemd`: a baselined file passes
untouched, a new file without frontmatter fails, the baseline only shrinks.
Zero files is an error, never a pass. Doctrine: the renderings standard's
metadata contract (the spec-first doctrine doc); the roadmap's rung-3
machine until substrate's `checks.metadata` wires it per-repo.
