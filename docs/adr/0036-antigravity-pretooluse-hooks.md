# ADR-0036: Antigravity runs the same PreToolUse guard hooks through `.agents/hooks.json`

- **Status**: Amended
- **Date**: 2026-11-29

## Context

viskit enforced its PreToolUse guards (`scripts/hooks/claude_guard.py` and
`scripts/hooks/provenance_guard.py`) through `.claude/settings.json` for Claude Code alone.
When Antigravity was used on the repository, neither guard ran, because Antigravity
discovers workspace hooks in `.agents/hooks.json`, sets the hook process working directory
to `.agents/`, sends tool arguments under `toolCall.args` on stdin, and reads a JSON
`decision` (`"allow"` or `"deny"` with `"reason"`) on stdout with exit status `0`.

## Decision

1. `.agents/hooks.json` registers `claude-guard` and `provenance-guard` as `PreToolUse`
   hooks matching `*`, invoking `../scripts/hooks/claude_guard.py --antigravity` and
   `../scripts/hooks/provenance_guard.py --antigravity` without depending on
   `CLAUDE_PROJECT_DIR` or other environment variables.
2. Both existing hook scripts support `--antigravity` without duplicating their matching
   logic:
   - `claude_guard.py --antigravity` reads shell commands from `toolCall.args`'s
     `CommandLine`, `command`, `Arguments.CommandLine`, and `Arguments.command`.
   - `provenance_guard.py --antigravity` recursively inspects every string in
     `toolCall.args`.
   - Both emit `{"decision": "deny", "reason": "..."}` or `{"decision": "allow"}` on stdout
     and exit `0`.
   - Default (no-argument) Claude Code behaviour and `provenance_guard.py --check` remain
     unchanged.
3. `.agents/hooks.json` is treated as a rule file alongside `.claude/settings.json` in
   AGENTS.md, `scripts/audit/project.py` (`RULE_FILES`), ARCHITECTURE.md §3, and
   AUDITING.md §2.

## Consequences

- Claude Code and Antigravity share one implementation of both PreToolUse guards.
- Any change to `.agents/hooks.json` is held to the same ADR requirement as
  `.claude/settings.json` by `commit_msg_check.py` and `scripts/audit/documents.py`.

## Amendment (2026-12-06)

Antigravity's hooks page (https://antigravity.google/docs/hooks, read on 2026-12-05 and
again on 2026-12-06) was the source for the contract this record used: workspace hooks in
`.agents/hooks.json` at the project root, the call's arguments in `toolCall.args`, and a
JSON `decision` on stdout with an optional `reason`. It corrected two things the record
said:

1. `"allow"` let the call proceed, delegating to the next hook or the default policy;
   it did not approve it. Approving without a prompt was a separate decision,
   `"auto_approve"`, which neither guard returned, so the guards did not widen what the
   user's settings allowed.
2. The page did not say what the hook process's working directory was, nor what a
   command in `hooks.json` was relative to, nor what an exit status other than 0 or output
   that was not JSON did. `.agents/hooks.json`'s `../scripts/hooks/…` assumed `.agents/`,
   unmeasured; ROADMAP.md §1 asked the owner to measure in Antigravity that both guards
   ran and that a denied command was refused.

CODING.md L4 was made to name `scripts/hooks/` as the home of git, Claude Code and
Antigravity hooks. The owner accepted this amendment on 2026-12-06.
