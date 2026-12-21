# SigmaOS-mergechanges — Current Working & Connection Status

## Component

- **Name:** SigmaOS-mergechanges
- **Description:** mergechanges-compatible merger of .changes Architecture:/Files:/checksums fields (devscripts)
- **Manifest:** `COMPONENT.toml`
- **Agent rules:** `AGENTS.md`

## Working status

- Implementation: Rust crate (`src/lib.rs` + `src/main.rs`), real working code — no stubs.
- Verification gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
- Differential verification: 20+ cases byte-identical (stdout+stderr+exit status) to the reference devscripts `mergechanges`, covering arch/source/indep merges, PGP-signed input, 1.7/1.8 format mixing, all sanity-check error paths, `-f`/`-d` modes, and silent `set -e` deaths.

## Connections

- Contract `provides`: `mergechanges`, `sigmaos-mergechanges`.
- Sibling components: `SigmaOS-annotate-output`, `SigmaOS-debc`, `SigmaOS-debdiff`, `SigmaOS-debsums`, `SigmaOS-list-unreleased`.
- Interconnect helper: `tools-sigmaos.sh` (`info|test|build|sync|deps|peers|link|status|check`).

<!-- sigmaos-whats-next:begin -->

## What's next

- **Declared maturity:** `Implemented`
- **Next milestone:** none
- **Test evidence:** cargo test
- Declared next milestone: none
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

<!-- sigmaos-whats-next:end -->
