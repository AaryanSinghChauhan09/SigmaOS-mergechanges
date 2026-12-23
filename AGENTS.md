# AGENTS.md — SigmaOS-mergechanges

## Build & Test

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## Rules

- No unsafe code (`#![forbid(unsafe_code)]`).
- No hardcoded secrets — env vars or secret manager only.
- GPL-3.0-or-later. SigmaOS identity only; no upstream project references.
- Single `main` branch; tests follow AAA pattern.
- Component manifest: `COMPONENT.toml`. Interconnect: `tools-sigmaos.sh`.
- NO DEMO & NO STUB — real working code only.
- Fidelity target: byte-identical observable behaviour vs the reference
  tool where applicable.

## Component notes

- `mergechanges`-compatible merger of `.changes` files: merges
  Architecture:/Binary:/Files:/Checksums-* fields across arch and
  source changes files, with `-d`/`-f`/`-i`/`-S` modes.
- Replicates reference quirks: first-paragraph deb822 parsing with
  PGP-armor skip, command-substitution trailing-newline stripping,
  awk `$NF` dedup, `set -e` silent deaths on empty grep filters,
  subshell-surviving `exit 1` on unrecognized Files entries, and the
  perl flip-flop PGP strip (keeps only lines between first and second
  blank lines).

## Repository Skill

- Read `.agents/skills/sigmaos-mergechanges-maintenance/SKILL.md` before changing code, tests, manifests, or documentation.
- Also load `~/.agents/skills/sigmaos-universal-component-maintenance/SKILL.md` (universal rules for all SigmaOS repos).
- Also load `~/.agents/skills/sigmaos-engineering-principles-extended/SKILL.md` (domain-specific rules).
- Also load `.agents/skills/sigmaos-debian-mint-parity/SKILL.md`, `.agents/skills/sigmaos-testing-and-verification/SKILL.md`, and `.agents/skills/sigmaos-docs-wiki-and-security/SKILL.md`.
