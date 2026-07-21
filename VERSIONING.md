# Versioning Policy — FoundryOS

All `foundryos-*` crates are released together under a **single, lockstep 0.x version**
during initial development. They are published as a coherent workspace, not as
independently-versioned libraries, because the dependency graph is intentionally tight
and the Safety/Control boundary is version-coupled.

## Current scheme (0.x, pre-1.0)

- Every crate shares the workspace version (`0.1.0` today) via `[workspace.package]`.
- Intra-workspace dependencies are declared as `{ path = "...", version = "0.1" }` so
  `cargo publish` always succeeds (path-only internal deps are rejected at publish time).
- A breaking change to **any** crate bumps the shared minor version (e.g. `0.1` → `0.2`).
  Under 0.x SemVer, *anything* may break between `0.x` releases, so a lockstep minor bump
  is sufficient and avoids a confusing per-crate matrix.
- `cargo-semver-checks` still runs in CI against the last published version to catch
  *accidental* API breakage we did not intend.

## Post-1.0 scheme (decided for later)

When the API stabilizes and we cut `1.0.0`:

- Move to **independent per-crate SemVer**. Each crate gets its own version and its own
  `CHANGELOG.md`. A change to `foundryos-units` that breaks `foundryos-safety-core` bumps
  only those crates; downstream crates bump when they take the new dependency.
- MSRV bumps remain a **minor** version change, never a patch (documented in each
  crate's `CHANGELOG` under `### Changed`).
- `cargo-release` / `release-plz` in *workspace-aware* mode will handle the topological
  publish order (see `RELEASE.md`).

## Publish order (topological, bottom-up)

```
units → types → io-core → safety-core → (safety-plc, control-core)
       → physics → (sim-plant, digital-twin, ethercat, opcua)
       → control-feedforward → arbiter → supervisor → cli
```

`foundryos-safety-proofs` is **never published** (`publish = false`).

## MSRV bump policy

When the minimum supported Rust version (MSRV) is bumped:

- An MSRV bump is a **minor** version change, never a patch. Bumping from `0.x` to
  `0.(x+1)` when the MSRV changes ensures downstream users on older toolchains are not
  silently broken.
- The MSRV is documented in `[workspace.package] rust-version` and enforced by a
  dedicated CI job (`.github/workflows/ci.yml` → `msrv` job) that builds with the
  exact pinned toolchain.
- MSRV × `no_std` target intersection: the `no_std` CI job checks crates against
  `thumbv7em-none-eabihf` using the MSRV toolchain to catch accidental use of APIs
  unavailable on older stable releases.
- Post-1.0: MSRV bumps remain a minor-version change per SemVer, documented in each
  crate's `CHANGELOG.md` under `### Changed`.

## Creusot maintenance

`foundryos-safety-proofs` pins to a specific nightly toolchain with Creusot. This
requires **recurring maintenance** independent of the stable-Rust release cadence:

- Whenever Creusot bumps its required nightly, `foundryos-safety-proofs` must be
  re-validated against the new toolchain. This is tracked in
  `.github/workflows/creusot.yml` and is **never a gating** CI job.
- Creusot version bumps are documented in the workspace `CHANGELOG.md` under
  `### Changed` and do not affect the lockstep version of the published crates
  (since `safety-proofs` is `publish = false`).
- If a new nightly breaks proofs, the fix is to pin to a known-good nightly
  temporarily and file an issue. The safety invariants remain fully tested by
  `proptest` property tests in `foundryos-safety-core` regardless of Creusot status.

## Yank vs re-release

`cargo yank` does not remove a bad version from the world — existing lockfiles can still
resolve it. For the OPC-UA secure-channel code in particular, a yanked version that had a
crypto flaw must be **re-released** with a fix (not merely yanked) and an advisory posted
in `SECURITY-THREAT-MODEL.md`. Document the yank in the crate `CHANGELOG` under
`### Security`.
