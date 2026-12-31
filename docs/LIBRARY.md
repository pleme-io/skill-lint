# Skills as a library

Up: [`CLAUDE.md`](../CLAUDE.md). A skill is reused by link, like code: one home per fact, and a
link where another skill needs it.

## `repeats` — one home per fact

```
skill-lint repeats --skills-dir <home>... [--min-bytes 140]
```

Skills are reused by link, like code. A prose paragraph of 140 bytes or more
that stands in two skills fails, with both places named: keep it in the skill
that owns the subject and name that skill in the other. Line wrapping does not
hide a copy. Fenced templates, front matter, `references/archive/` and a
paragraph repeated inside one skill are not findings; zero skills scanned
fails. There is no baseline: the fleet stood at zero when the check landed.

## `links` — the map holds every link a body makes

```
skill-lint links --skills-dir <home>... --map-dir <dir>... [--write]
```

A body that names a skill (`/name`, `[[name]]`, or a hyphenated `name` in
backticks) links to it, so the map must hold that edge; a skill with no edge in
or out is alone and fails too. `--write` adds the missing edges to the map files
and refuses an edit that would change anything else. A one-word `name` in
backticks is a common word, not a link: write `/name`. Excuse a crate or route of
the same name with `pending-skill-pointer: /name`. Zero skills scanned fails.
