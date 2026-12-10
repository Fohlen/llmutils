# Agent Ground Rules

## Project Goal

`llmutils` is a Unix coreutils-like collection of small, focused, composable Rust utilities for interacting with LLM applications (inspired by `llm.datasette.io`, without being a monolith).

## Iterative Development & Atomic Changes

Follow the `atomic-commits` skill (`.agents/skills/atomic-commits/SKILL.md`):

- **One change at a time**: Keep each commit focused on a single type of work (`refactor`, `feature`, or `cleanup`). Never bundle unrelated changes.
- **200 LOC max per change**: Every commit/change must be at most 200 lines of diff. If a task would exceed 200 LOC, split it along a natural seam into sequential, independently valid commits.
- **Always valid, no dead code**: Every commit must build cleanly, pass all checks, and introduce no unreachable code, unused imports, or half-wired features.
- **Stop and ask on ambiguity**: If requirements, interfaces, or design trade-offs are ambiguous, stop and ask the user before implementing.
- **No tagging without sign-off**: Never create git tags or bump release versions without explicit user sign-off.

## Complexity Limits

Complexity is enforced at check time via `[lints.clippy]` in `Cargo.toml` and thresholds in `clippy.toml`:

- `clippy::cognitive_complexity` <= 15 (`deny`)
- `clippy::excessive_nesting` <= 4 (`deny`)
- `clippy::too_many_lines` <= 60 (`deny`)

Do not silence these lints with `#[allow(...)]` unless the user explicitly approves an exception; prefer decomposing functions into smaller, cohesive units.

## Required Checks Before Every Commit

Run these checks and ensure they pass before committing any change:

```bash
cargo clippy --all-targets -- -D warnings
cargo test
cargo audit
git diff --cached --stat  # confirm <= 200 LOC changed
```
