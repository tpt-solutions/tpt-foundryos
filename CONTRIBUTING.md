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
- Slow protocol-conformance and interop tests are `#[ignore]`d or scheduled, not run
  per-PR.
