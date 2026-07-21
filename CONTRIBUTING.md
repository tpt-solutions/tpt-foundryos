# Contributing

Thanks for your interest in FoundryOS. This document covers the conventions every
contributor must follow.

## Commits

We use **Conventional Commits** (`feat:`, `fix:`, `docs:`, `test:`, `refactor:`,
`chore:`, `build:`) from the first commit. This enables automated changelogs and
release management later without history retrofit.

```
feat(safety-core): add valve-lock interlock to evaluate()
fix(sim-plant): clamp negative coolant flow
```

## Code style

- `cargo fmt` and `cargo clippy --all-targets --all-features -- -D warnings` must pass.
- No `unsafe` in `foundryos-safety-core` (`#![forbid(unsafe_code)]`).
- `foundryos-safety-core` and `foundryos-safety-plc` must remain `no_std` and
  (for embedded targets) allocator-free. A CI job builds them for
  `thumbv7em-none-eabihf` on every PR to catch accidental `std` leakage.

## Adding dependencies

Every new dependency is vetted immediately by `cargo-deny` and `cargo-audit` in CI.
Keep the dependency surface of the safety crates (`safety-core`, `safety-plc`,
`safety-proofs`) as small as possible.

Internal path dependencies are always written as
`{ path = "...", version = "0.1" }` so `cargo publish` does not reject them later.

## Architecture invariants

- Safety must never depend on Control. New edges to `safety-core`/`safety-plc` from
  control crates are rejected.
- The simulated hardware backend (`foundryos-sim-plant`) is permanent, not scaffolding.

## Tests

- Unit tests alongside code.
- `proptest` property tests for safety invariants
  ("valve never Open while Locked", "verdict monotonic in pressure margin").
- Scenario integration tests live in the `arbiter`/`supervisor` crates.
- Protocol-conformance and interop tests run on a weekly schedule
  (`.github/workflows/protocol-conformance.yml`), not per-PR. They require external
  stacks (open62541, IgH EtherCAT master) and are gated behind `continue-on-error`.

## Local tool install

The CI gate runs a specific set of tools. Install them locally to catch issues before pushing:

```sh
# Core tooling (required for all contributors)
cargo install just           # task runner — run `just ci` for the full CI gate
cargo install cargo-deny     # license/advisory/ban checks
cargo install cargo-audit    # RustSec vulnerability audit

# Optional but recommended
cargo install cargo-semver-checks   # catches accidental breaking changes
cargo install cargo-fuzz            # for fuzz campaign development
```

### Creusot (proof authoring only)

Formal verification uses a **pinned nightly** toolchain with Creusot. This is only
needed if you are modifying `foundryos-safety-proofs` specs:

```sh
rustup toolchain install nightly-2026-07-21
rustup component add --toolchain nightly-2026-07-21 mirai
cargo +nightly-2026-07-21 install creusot-contracts
```

Proofs are validated in CI (`.github/workflows/creusot.yml`) and never block the
stable-Rust build. See `SAFETY.md` for current proof status.

### Running the full CI gate locally

```sh
just ci
```

This runs: `fmt`, `clippy`, `test --workspace`, `no-std-check`, `doc`, `deny`,
`publish-check` — exactly mirroring what CI validates on every PR.
