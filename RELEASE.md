# Releasing FoundryOS

This document describes how the `foundryos-*` crates are published. It is complementary
to `VERSIONING.md` (version policy) and `ARCHITECTURE.md` (dependency graph).

## Tooling

Publishing is automated with a **workspace-aware** release tool — prefer
[`cargo-release`](https://github.com/crate-ci/cargo-release) or
[`release-plz`](https://github.com/MarcoIeni/release-plz). Do **not** hand-publish the
~15 interdependent crates; the topological order is easy to get wrong and `cargo publish`
rejects path-only internal dependencies.

Minimal `cargo-release` invocation (from the workspace root):

```sh
# Dry run first — verifies packaging (README present, include globs, etc.)
cargo release --workspace --no-publish --no-push --no-tag --execute

# Real publish, bottom-up, in dependency order
cargo release --workspace --execute
```

`release-plz` derives versions and changelog entries from Conventional Commits
automatically (the repo adopted Conventional Commits from the first commit), so each
crate's `CHANGELOG.md` stays in sync without manual editing.

## Publish order (topological, bottom-up)

`cargo-release`/`release-plz` compute this from the workspace graph, but the intended
order is:

```
units → types → io-core → safety-core → (safety-plc, control-core)
       → physics → (sim-plant, digital-twin, ethercat, opcua)
       → control-feedforward → arbiter → supervisor → cli
```

`foundryos-safety-proofs` is **excluded** (`publish = false`) and never published.

## Pre-publish gates (CI, every PR)

Before any publish, these must be green (see `.github/workflows/ci.yml`):

- `cargo fmt --check`
- `cargo clippy --all-targets --all-features -- -D warnings`
- `cargo test --workspace`
- `cargo doc --workspace --no-deps`
- `cargo audit` and `cargo deny check` (no GPL/AGPL, sources = crates.io only)
- `cargo semver-checks` against the last published version
- `cargo publish --dry-run` per crate (catches missing README / bad `include` globs)

## `cargo publish` gotchas already handled

- Intra-workspace deps are written as `{ path = "...", version = "0.1" }` from day one.
- Each crate carries `readme = "README.md"` pointing at its own in-crate README.
- `include`/`exclude` keep packages lean (no test fixtures, no large sim data).

## Name reservation

The `foundryos` prefix is currently unclaimed on crates.io. Decision: publish everything
together at the first tagged release rather than squatting with `0.0.0-alpha` stubs, to
avoid confusing empty placeholder crates. The matching GitHub org/repo is registered.
