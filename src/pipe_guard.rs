//! `pipe-guard` — a verification's exit code is the verdict; a pipe through a
//! discarding filter throws it away.
//!
//! The global CLAUDE.md's shell table has named this class since it was
//! written (`cmd | tail` discards the exit status of every stage but the
//! last). What the table could not name is the form it took on 2026-12-29,
//! twice in one night: a **backgrounded** verification piped through `tail`
//! reports the pipeline's exit code — the filter's, always 0 — and the task
//! notification wears it as a verdict. Two builds were red while their
//! notifications said `exit code 0`. The knowledge note
//! (`nix/docs/knowledge/code/feedback_background_pipe_hides_red.md`) records
//! the receipts; this module is the lock: a PreToolUse hook that refuses the
//! command shape outright, so no future session can even pose the question
//! the notification answers falsely.
//!
//! # Scope, deliberately narrow
//!
//! Only a command that RUNS A VERIFICATION (`nix flake check`, `nix build`,
//! `cargo test`, …) and pipes into a discarding filter (`tail`, `head`,
//! `wc`) is refused. Reading a log through `tail` is fine; piping a
//! non-verdict command is fine. A rare false positive (`--help | head`)
//! costs one retry without the pipe; a false negative costs a red build
//! believed green — the asymmetry is the whole design.
//!
//! # Failure posture
//!
//! Fail-open. A guard that exits non-zero on malformed hook input wedges
//! every session it touches; one that stays silent on garbage costs nothing,
//! because the input it failed to read was not a command anyway.

/// Commands whose exit code is a verdict. Anything that builds, checks or
/// tests.
const VERIFICATION_HEADS: &[&str] = &[
    "nix flake check",
    "nix build",
    "nix run",
    "nix develop",
    "nix profile install",
    "cargo test",
    "cargo build",
    "cargo clippy",
    "cargo nextest",
    "blue test",
    "blue check",
    "gen build",
];

/// Filters that discard a pipeline's exit code (and, usually, its output).
const DISCARDING_FILTERS: &[&str] = &["tail", "head", "wc"];

/// Does `command` pipe into a discarding filter? A single `|` (not `||`),
/// optionally the both-streams `|&` form, the next word being the filter.
/// Answers with the pipe's position, so the feeding stage can be isolated.
#[must_use]
pub fn discarding_filter(command: &str) -> Option<(usize, &'static str)> {
    let bytes = command.as_bytes();
    for (at, _) in command.match_indices('|') {
        let before_ok = at == 0 || bytes[at - 1] != b'|';
        let mut after = at + 1;
        let after_ok = after >= bytes.len() || bytes[after] != b'|';
        if !before_ok || !after_ok {
            continue;
        }
        // `|&` pipes both streams; the filter is the word after the `&`.
        if after < bytes.len() && bytes[after] == b'&' {
            after += 1;
        }
        let rest = command[after..].trim_start();
        for filter in DISCARDING_FILTERS {
            if let Some(tail) = rest.strip_prefix(filter) {
                let boundary = tail.is_empty()
                    || !tail.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
                if boundary {
                    return Some((at, filter));
                }
            }
        }
    }
    None
}

/// The pipeline stage that feeds the pipe at `pipe_at`: everything before it,
/// cut at the last flow operator (`||`, `&&`, `;`, an earlier `|`).
///
/// This is the scope rule: `nix build || echo failed | tail` pipes the
/// FALLBACK into the filter, not the verification, and is allowed — the
/// refusal must sit on the stage whose verdict the filter would discard.
/// Redirects are not flow operators, so `nix flake check 2>&1 | tail` still
/// feeds the check itself into the filter and is refused.
#[must_use]
fn feeding_stage(command: &str, pipe_at: usize) -> &str {
    let left = &command[..pipe_at];
    let mut cut = 0;
    for op in ["||", "&&", ";", "|"] {
        if let Some(at) = left.rfind(op) {
            cut = cut.max(at + op.len());
        }
    }
    &left[cut..]
}

/// The refusal for `command`, or `None` when the command may run.
#[must_use]
pub fn refusal(command: &str) -> Option<String> {
    let (at, filter) = discarding_filter(command)?;
    let stage = feeding_stage(command, at);
    let head = VERIFICATION_HEADS.iter().find(|h| stage.contains(*h))?;
    Some(format!(
        "a verification piped into {filter} throws away its own verdict: the pipeline's exit \
         code is the filter's, so a red build reports green — twice on 2026-12-29, once as a \
         task notification that said `exit code 0` over a failed check. Run `{head}` with no \
         pipe and read the output (the whole log for a backgrounded task); if you only want \
         the tail of a FILE, pipe the file, not the verification. \
         (nix/docs/knowledge/code/feedback_background_pipe_hides_red.md)"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    // ───────────────────────── the receipts, verbatim ──────────────────────

    /// RED. Receipt 1 (2026-12-29): `nix flake check 2>&1 | tail -40` exited
    /// 0 while the build inside failed E0583; the task notification reported
    /// the pipeline's code as the verdict.
    #[test]
    fn receipt_one_the_flake_check_pipe_is_refused() {
        let command = "cd /Users/drzzln/code/github/pleme-io/skill-lint && nix flake check 2>&1 | tail -40";
        let why = refusal(command).expect("the receipt must be refused");
        assert!(why.contains("nix flake check"), "{why}");
        assert!(why.contains("tail"), "{why}");
    }

    /// RED. Receipt 2 (2026-12-29): `nix build ... 2>&1 | tail -25`, same
    /// shape on a different check.
    #[test]
    fn receipt_two_the_build_pipe_is_refused() {
        let command = "cd /Users/drzzln/code/github/pleme-io/blue && nix build .#checks.aarch64-darwin.rust-test-blue-lang-runtime 2>&1 | tail -25";
        assert!(refusal(command).is_some(), "the second receipt must be refused");
    }

    // ───────────────────────── the pass-throughs ───────────────────────────

    #[test]
    fn a_bare_verification_passes() {
        assert_eq!(refusal("nix flake check"), None);
        assert_eq!(refusal("nix build .#checks.aarch64-darwin.skill-map"), None);
    }

    #[test]
    fn reading_a_file_through_tail_passes() {
        assert_eq!(refusal("tail -20 build.log"), None);
        assert_eq!(refusal("cat result.log | tail -5"), None);
    }

    #[test]
    fn a_non_verification_pipe_passes() {
        assert_eq!(refusal("ls | head -5"), None);
        assert_eq!(refusal("git log --oneline | head -3"), None);
    }

    /// `||` is an OR, not a pipe: a fallback is not a discarding filter.
    #[test]
    fn an_or_fallback_is_not_a_pipe() {
        assert_eq!(refusal("nix build .#x || echo failed | tail -1"), None);
    }

    /// The scope rule from the other side: a verification joined BEFORE the
    /// pipe still feeds the filter and is refused (`2>&1` is a redirect, not
    /// a flow operator — receipt 1's exact shape).
    #[test]
    fn a_verification_after_a_join_still_feeds_the_filter() {
        assert!(refusal("cd /repo && nix flake check 2>&1 | tail -40").is_some());
        assert!(refusal("cargo test && cargo clippy | tail -3").is_some());
        // The `&&` sibling of the fallback rule: piping the success message
        // is not piping the verification.
        assert_eq!(refusal("nix build .#x && echo done | tail -1"), None);
    }

    /// `|&` (both streams) is still a pipe into the filter.
    #[test]
    fn a_both_streams_pipe_is_still_a_pipe() {
        assert!(refusal("cargo test |& tail -3").is_some());
    }

    /// `tailx` is not `tail`: the word boundary holds.
    #[test]
    fn a_longer_word_is_not_the_filter() {
        assert_eq!(refusal("nix build .#x | tailx"), None);
    }
}
