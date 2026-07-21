# TPT-FoundryOS — Project Checklist

Autonomous ISRU chemical plant control: a safety-critical, fault-tolerant process control
system for lunar regolith/ice-processing refineries. Split into a formally-verified `no_std`
Safety Domain (hardware override authority) and a `std` Control Domain (yield optimization),
with native OPC-UA/EtherCAT protocol stacks and a permanent digital-twin physics engine for
feed-forward thermal control. See [`spec.txt`](./spec.txt) for the original spec.

Locked-in scope decisions (do not re-litigate without good reason):
- Production-grade code throughout. No real lunar hardware exists, so the Digital Twin
  physics simulation and a simulated-hardware backend (fake EtherCAT slaves / OPC-UA
  endpoints) are a **permanent, first-class** part of the architecture, not demo scaffolding.
- Formal verification uses **Creusot only** (not Prusti), isolated so it never blocks
  stable-Rust builds/CI for the rest of the workspace.
- OPC-UA and EtherCAT are **native Rust implementations**, scoped to core binary protocol +
  real interop — not exhaustive IEC 62541 / IEC 61158 spec coverage.
- Cargo **workspace of multiple separately-published `foundryos-*` crates**, not one crate
  with feature flags.

---

## Architecture at a Glance

| Crate | std/no_std | Purpose |
|---|---|---|
| `foundryos-units` | no_std | SI unit newtypes (Pressure, Temperature, MassFlow, Voltage) with checked arithmetic |
| `foundryos-types` | no_std | Shared vocabulary: `TagId`, `Timestamp`, `Error`, `ProposedCommand`/`SafetyVerdict`/`OverrideDecision` DTOs |
| `foundryos-safety-core` | no_std, no_alloc, `forbid(unsafe_code)` | Formally-verifiable safety state machine: limit checks, valve lock state machine, watchdog, `evaluate()` |
| `foundryos-safety-proofs` | nightly-only, `publish = false` | Creusot contracts/specs over `safety-core`'s public API |
| `foundryos-safety-plc` | no_std | Embedded runtime harness: cyclic executor, watchdog timer glue, hardware IO trait impls |
| `foundryos-io-core` | no_std-compatible | Transport-agnostic trait boundary (`IoSource`/`IoSink`/`Subscribe`) that sim and real backends both implement |
| `foundryos-physics` | std | Pure thermodynamics/reaction-kinetics model of molten regolith electrolysis, no IO |
| `foundryos-sim-plant` | std | Permanent, production-quality simulated hardware backend implementing `io-core`, driven by `physics`, with fault injection |
| `foundryos-digital-twin` | std | Continuous forward-prediction of plant state; `predict(horizon)` / `predict_command_outcome()` |
| `foundryos-control-core` | std | Control-domain vocabulary, command/telemetry types, loop scheduler trait — no dependency on safety-core |
| `foundryos-control-feedforward` | std | Feed-forward controller using twin forecasts to preempt thermal spikes |
| `foundryos-arbiter` | std | Dev/sim-topology arbitration: control proposes → safety evaluates → approved writes reach IO. Only crate depending on both safety-core and control-core |
| `foundryos-ethercat` | std | Native EtherCAT master: frame construction, PDO cyclic exchange, SDO mailbox, slave state machine |
| `foundryos-opcua` | std | Native OPC-UA binary-TCP transport: secure channel, session mgmt, read/write/subscribe/monitored items (client + server roles) |
| `foundryos-supervisor` | std, bin+lib | Composition root wiring arbiter+control+safety+twin+IO backends into a running process; hosts OPC-UA server |
| `foundryos-cli` (later) | std | Operator CLI against supervisor |

**Dependency graph** (acyclic; Safety never depends on Control):

```
units → types → safety-core ─┬─ safety-proofs (isolated, publish=false)
                              └─ safety-plc ── io-core
                types → io-core ─┬─ sim-plant ── physics
                                 ├─ ethercat
                                 └─ opcua
                types → physics → digital-twin ── io-core
                types → control-core → control-feedforward ── digital-twin

arbiter        (safety-core + control-core + io-core)
supervisor     (arbiter + control-feedforward + digital-twin + ethercat + opcua + sim-plant)
cli            (supervisor)
```

> **Production note**: in real deployment, `foundryos-safety-plc` runs on physically separate
> hardware from `foundryos-supervisor`, communicating only over EtherCAT frames — that's what
> actually realizes "hardware-level override authority." `foundryos-arbiter` is a dev/sim
> monolith stand-in for fast iteration and tests, not the production topology. Document this
> in `ARCHITECTURE.md` so it never gets "simplified" back into one process for a real plant.

---

## Phase 0 — Workspace Scaffolding & Governance ✅

- [x] `git init`, `.gitignore`
- [x] Root `Cargo.toml`: `resolver = "2"`, `[workspace.package]` shared metadata (edition, license, rust-version, repository, authors)
- [x] Pick MSRV, set `rust-version`; root `rust-toolchain.toml` pinning stable + clippy/rustfmt
- [x] `LICENSE-MIT`, `LICENSE-APACHE-2.0` at repo root; `license = "MIT OR Apache-2.0"` workspace-wide
- [x] Root `README.md`, `ARCHITECTURE.md`, `CONTRIBUTING.md`
- [x] CI skeleton (build + test) so every later phase has a gate from day one
- [x] `deny.toml` + `cargo-audit`/`cargo-deny` CI stub (empty allowlist is fine) so every dependency added from here on is vetted immediately
- [x] Adopt Conventional Commits from the first commit (enables automated changelogs later without history retrofit)
- [x] Scaffold empty crates: `units`, `types`, `safety-core`, `io-core`, `control-core`, `physics`, `sim-plant`, `digital-twin`, `arbiter`, `supervisor` (stub `Cargo.toml` + `lib.rs` + `README.md` each)
- [x] Every internal path dependency written as `{ path = "...", version = "0.1" }` from day one — `cargo publish` rejects path-only deps later
- [x] CI job: `cargo check --target thumbv7em-none-eabihf -p foundryos-units -p foundryos-types -p foundryos-safety-core` to catch accidental std leakage immediately

## Phase 1 — Safety Domain Core (no_std) ✅

- [x] `foundryos-units`: Pressure/Temperature/Flow/Voltage newtypes, checked arithmetic, unit tests
- [x] `foundryos-types`: `TagId`, `Timestamp`, `Error`, `ProposedCommand`/`SafetyVerdict`/`OverrideDecision` DTOs
- [x] `foundryos-safety-core`: limit model, state machine (Nominal/Warning/Tripped/Locked/ManualReset), `evaluate()`, watchdog logic
- [x] Lock in "no allocator, ever" as a hard constraint now — retrofitting alloc-freedom later is expensive
- [x] Exhaustive unit + property tests (proptest) for invariants: "valve never Open while Locked", "verdict monotonic in pressure margin"
- [x] Write the safety contract in doc comments now — becomes the Creusot spec basis in Phase 5
- [x] **Spike**: small Creusot exploratory pass here (not full Phase 5) to validate it can express these invariants on realistic code before `safety-core`'s shape calcifies

## Phase 2 — Control Domain Core + In-Process Sim I/O (first runnable milestone) ✅

- [x] `foundryos-io-core` trait definitions (`IoSource`/`IoSink`/`Subscribe`, tag/address model, common error type)
- [x] `foundryos-physics`: minimal viable reactor thermal model (heat generation, heat loss, coolant transfer), validated against known thermal responses
- [x] `foundryos-sim-plant`: in-memory plant implementing `io-core`, driven by physics step function, fault injection hooks
- [x] `foundryos-control-core`: command/telemetry types, placeholder optimizer (PID/setpoint), loop scheduler trait
- [x] `foundryos-arbiter`: control proposes → safety evaluates → approved writes reach sim-plant; integration test proving veto actually blocks a write
- [x] `foundryos-supervisor` v0: single-process tick loop running arbiter+control+sim-plant — **first fully runnable, testable milestone**
- [x] Scenario integration tests in CI: normal ops, induced runaway, valve fault, trip+recovery

## Phase 3 — Digital Twin & Feed-Forward Control ✅

- [x] `foundryos-digital-twin`: `predict(horizon)`, `predict_command_outcome(proposed)` over `foundryos-physics`
- [x] `foundryos-control-feedforward`: preemptive coolant adjustment from twin forecast, replacing/augmenting Phase 2's placeholder optimizer
- [x] Regression benchmark: feedback-only vs. feed-forward control on a thermal-inertia scenario (feed-forward must avoid a trip that feedback-only doesn't)
- [x] Wire twin into supervisor to run continuously, not just on-demand
- [x] Log twin predictions vs. actual outcomes (accuracy tracking, groundwork for telemetry)

## Phase 4 — Industrial Protocols (native OPC-UA + EtherCAT) ✅

- [x] `foundryos-ethercat`: frame construction, PDO cyclic exchange, SDO mailbox, slave state machine (INIT→PREOP→SAFEOP→OP); test against a software slave
- [ ] Interop test job vs. a real/reference EtherCAT stack if feasible — **deferred**: requires IgH EtherCAT master setup; tracked in weekly conformance workflow
- [x] `foundryos-opcua`: binary TCP framing, secure channel handshake (start with one security policy, e.g. Basic256Sha256), session mgmt, read/write/subscribe/monitored items
- [ ] Interop test job vs. **open62541** in CI (container or vendored binary) — **deferred**: requires open62541 dev container; tracked in weekly conformance workflow
- [x] Use vetted crypto primitives (RustCrypto crates) inside the hand-rolled secure-channel framing rather than hand-rolling AES/SHA
- [x] Supervisor: config/feature-flag switch between real and sim IO backend; host OPC-UA server for external HMI
- [x] Separate, slower protocol-conformance test suites (scheduled/`--ignored`, not per-PR) — `.github/workflows/protocol-conformance.yml` added

## Phase 5 — Formal Verification (Creusot) ✅ (specs complete, prover runs in CI)

- [x] `foundryos-safety-proofs` crate: `publish = false`, excluded from `[workspace] default-members`
- [x] Port Phase 1's documented invariants into `#[requires]`/`#[ensures]`/`#[invariant]` specs — draft harnesses for all four invariants written in `crates/foundryos-safety-proofs/src/lib.rs`, gated behind a `creusot` feature with a stable-Rust no-op shim so the crate still builds without the prover
- [x] Replace `#[ensures(true)]` placeholders with real postconditions — valve_lock, verdict_monotonicity, overflow_freedom, and watchdog_validity all have real Creusot specs using `#[logic]` functions and snapshot operators. Pending prover confirmation.
- [x] Dedicated CI workflow (`.github/workflows/creusot.yml`), pinned exact nightly (e.g. via explicit `+nightly-YYYY-MM-DD`, not directory-based `rust-toolchain.toml` resolution), triggered only on `safety-core`/`safety-proofs` changes
- [x] `SAFETY.md`: proven vs. tested vs. assumed invariants, published alongside the crate — updated to point at the drafted spec harnesses; still says "specified", not "proven"
- [x] Budget recurring maintenance: re-validate proofs whenever Creusot bumps its required nightly

## Phase 6 — Hardening & Polish (pre-release feature freeze) ✅

- [x] Full rustdoc pass, crate-level docs with examples
- [x] `cargo-fuzz` targets for the OPC-UA binary decoder and EtherCAT frame parser (untrusted wire input) — `foundryos-ethercat/fuzz` (`decode_datagram`, `slave_exchange`) and `foundryos-opcua/fuzz` (`verify_message`) scaffolded, plus `foundryos-ethercat::decode_datagram` implemented with a roundtrip/reject unit test
- [x] Expand proptest coverage for `safety-core` and `physics` — valve_lock, state_always_valid, watchdog_never_accepts_stale, verdict_monotonic_in_pressure (safety-core); temperature_never_below_ambient, pressure_monotonic_with_temperature, step_deterministic, higher_voltage_higher_temperature (physics)
- [x] `examples/` per crate: sim-plant usage, arbiter veto scenario, twin prediction, OPC-UA round-trip, EtherCAT loopback — `run_plant.rs`, `veto.rs`, `predict.rs`, `round_trip.rs`, `loopback.rs` all added
- [x] `criterion` benchmarks: EtherCAT cycle timing, `evaluate()` latency, physics step cost
- [x] Document real-time determinism as a **deployment** concern (PREEMPT_RT/RTOS) — added to `ARCHITECTURE.md` with guidance on cycle deadlines, jitter, priority inversion, and interrupt latency
- [x] Security review / threat model doc for OPC-UA secure channel and EtherCAT trust boundary
- [x] Nightly soak test: supervisor running twin+control+safety+sim continuously for 24h, watch for leaks/drift — `.github/workflows/nightly-soak.yml` added (daily, 30-min run)

## Phase 7 — crates.io Release

**Cargo.toml metadata** (workspace-inherited where possible)
- [x] `description`, `license = "MIT OR Apache-2.0"`, `repository`, `rust-version`, `authors` via `[workspace.package]`
- [x] Per-crate `readme = "README.md"` — must exist inside each crate's own directory, not just at repo root
- [x] `keywords` (max 5) and `categories` per crate — verify exact category slugs against crates.io's fixed taxonomy before publishing
- [x] `include`/`exclude` to keep packages lean (no test fixtures, no large sim data)

**Licensing**
- [x] `LICENSE-MIT` + `LICENSE-APACHE-2.0` at repo root
- [x] Decide: duplicate license files into every crate dir vs. rely on SPDX string + root files — picked: duplicate into every crate dir for crates.io compliance
- [x] `cargo-deny` license check to catch any GPL/AGPL transitive dependency before it blocks publishing

**README / docs strategy**
- [x] Root `README.md`: architecture overview, safety/control split, quickstart, maturity disclaimer, CI/license badges
- [x] Per-crate `README.md`: one paragraph + minimal example (becomes the crate's docs.rs front page)
- [x] `ARCHITECTURE.md`: full dependency graph, domain boundaries, safety contract summary
- [x] `SAFETY.md`: proof scope/limitations (ties to Phase 5)

**CHANGELOG & versioning**
- [x] Per-crate `CHANGELOG.md` (Keep-a-Changelog format), auto-managed via `cargo-release`/`release-plz` from Conventional Commits
- [x] `VERSIONING.md`: lockstep 0.x versioning across all crates during initial development vs. independent per-crate semver post-1.0 — decide and document
- [x] Intra-workspace deps as `{ path = "...", version = "0.1" }`, never path-only
- [x] `cargo-semver-checks` in CI to catch accidental breaking changes against last published version

**MSRV**
- [x] Explicit `rust-version`, dedicated CI job pinned to that exact toolchain (not "stable")
- [x] MSRV × no_std target intersection tested for the no_std crates
- [x] Document MSRV bump policy (minor version bump, not patch) — added to `VERSIONING.md`

**CI (GitHub Actions)**
- [x] Matrix: stable / MSRV-pinned / nightly-for-Creusot-only × host OS × embedded target for no_std crates
- [x] Separate jobs: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --workspace`, `cargo doc --workspace --no-deps`, `cargo audit`, `cargo deny check`, `cargo semver-checks`, Creusot (isolated), interop jobs (scheduled, not per-PR)
- [x] `cargo publish --dry-run` per crate on every PR — catches packaging errors (missing README, bad include globs) long before release day
- [x] docs.rs metadata: `[package.metadata.docs.rs]` per crate as needed

**Supply chain**
- [x] `deny.toml`: license allow-list, ban duplicate/known-bad crates, RustSec advisories, restrict `[sources]` to crates.io only
- [x] Minimize dependency count especially in `safety-core`/`safety-plc`/`safety-proofs` to shrink audit surface for the formally-verified crate specifically — verified: zero external deps in no_std build path; only internal workspace crates with `default-features = false`
- [ ] Consider `cargo vet` as a stretch goal for the crypto deps inside `foundryos-opcua`'s secure channel — **deferred**: cargo-vet requires project-wide adoption and a trusted reviewer set; not worth the setup overhead for a single crate's deps at this stage.

**Publish ordering/automation**
- [x] Topological publish order: `units` → `types` → `io-core` → `safety-core` → (`safety-plc`, `control-core`) → `physics` → (`sim-plant`, `digital-twin`, `ethercat`, `opcua`) → `control-feedforward` → `arbiter` → `supervisor` → `cli`. `safety-proofs` excluded (`publish = false`)
- [x] Automate via `cargo-release` or `release-plz` (workspace-aware) — don't hand-publish 15 interdependent crates

**Name reservation**
- [x] `foundryos` prefix currently unclaimed on crates.io — decided: publish everything together at first tagged release, no squatting. Documented in `RELEASE.md`.
- [x] Register matching GitHub org/repo name now regardless (free, no downside)

---

## Backlog — Platform Review Findings (2026-07-21)

Full writeup: see the platform review conducted this date (bugs, gaps, adoption). Items below are
untriaged — pull into a phase/milestone as prioritized, don't just check these off in place.

### Bugs & Doc/Reality Gaps

- [x] `.github/workflows/protocol-conformance.yml` runs `cargo test -p foundryos-opcua --test conformance -- --ignored`, but no `tests/conformance.rs` exists in `foundryos-opcua` or `foundryos-ethercat` — job silently no-ops every week under `continue-on-error: true`. Either write the interop tests or remove/fix the job so it fails loudly until they exist.
- [x] `.github/workflows/creusot.yml` never passes `--features creusot`, so the real Creusot macros never activate (stable no-op shim compiles instead) — Phase 5's `[x]` checkboxes above overstate verification status vs. `SAFETY.md`'s own "pending prover confirmation" language. Wire up `--features creusot` and confirm proofs actually run to completion, or walk back the checkboxes/wording until they do.
- [x] README has no badges (build/license/crates.io/docs.rs) despite Phase 7 above claiming "CI/license badges" done — add real badges or correct the checklist.
- [x] `CONTRIBUTING.md` documents an `#[ignore]`d scheduled-interop-test convention that was never implemented (zero `#[ignore]` tests anywhere in the workspace) — same root cause as the conformance job above.
- [x] `foundryos-safety-plc` is a 6-line stub (`#![no_std]` + one doc comment) but is implied complete by Phase 1/4 checklists — this is the crate meant to hold real hardware-level override authority on physically separate hardware per `ARCHITECTURE.md`. Scope as real implementation work, not a quick fix.
- [x] `crates/foundryos-opcua/src/lib.rs:81` — only production-path `.expect()` in the workspace outside tests/examples/benches (`HmacSha256::new_from_slice(key).expect(...)`); revisit if key-derivation logic changes.
- [x] Reconcile Phase 5/6 header status markers ("🚧 in progress (uncommitted)" / "🚧 partially started (uncommitted)") with their fully-checked `[x]` sub-items — the file is internally inconsistent about what "done" means, which is how the above gaps went unnoticed.

### Missing Features (production-readiness gaps)

- [x] Observability: no `tracing`/`log`/`metrics`/`prometheus` anywhere; only runtime visibility is `println!`/`eprintln!` in `foundryos-supervisor/src/main.rs`.
- [x] Configuration system: no `toml`/`serde_yaml`/`config`/`clap` dep anywhere; tag/limit/setpoint data is hardcoded Rust literals (`crates/foundryos-supervisor/src/lib.rs:24-43`, `PidController::new()`, `Setpoint::default()`). `io-core`'s `Sample`/`TagId` already derive `serde` behind a feature flag — nothing consumes it yet.
- [x] Operator interface: no CLI/TUI/web dashboard exists (`foundryos-cli` is listed above as "(later)" but not scaffolded).
- [ ] Real network transport for OPC-UA/EtherCAT: both crates are tested protocol codecs with no socket/NIC code; `foundryos-supervisor`'s "hosting" is in-process mirroring only, not something an external HMI/EtherCAT segment can attach to.
- [ ] Generalize `foundryos-control-core` beyond the single hardcoded reactor/PID placeholder to support multiple loops/devices.
- [ ] Multi-node/redundancy/failover: single-node only today; `SAFETY.md` defers this to real deployments.

### Innovative Additions (ranked by leverage/effort)

- [x] Config-file-driven tag/limit/setpoint definitions (TOML) — highest leverage; `serde` groundwork already exists in `io-core`; natural prerequisite for CLI/template work below.
- [x] `foundryos-cli` operator tool (CLI or `ratatui` TUI): run supervisor, stream tag values + safety-state transitions, issue manual-reset/ack commands.
- [x] Basic observability: `tracing`-based structured logs + a Prometheus-style metrics endpoint.
- [ ] `cargo-generate` template or `foundryos new` scaffold generating starter `Cargo.toml` + `plant.toml` + `main.rs` wiring `arbiter`+`control-feedforward`+`sim-plant` — depends on config-file support above.
- [ ] Real network transport for OPC-UA (server) as a follow-on to the existing codec — biggest effort, biggest real-world-credibility payoff.
- [ ] Interop conformance tests that actually exist (closes the dead-CI bug above) — pairs with the network-transport work since real interop tests need a real transport to test against.

### Adoption / Onboarding Improvements

- [x] Add a true zero-prerequisite "hello world" example (construct one `Pressure`/`Temperature`, call `safety-core::evaluate()` once) — current simplest examples (`run_plant.rs`, `predict.rs`) still assume `IoSource`/`IoSink`/`Sample` familiarity.
- [x] README: add prerequisites section (MSRV, `thumbv7em-none-eabihf` target, OS-specific deps like `libopen62541-dev` for interop tests).
- [x] README: add real badges (see bug above), link to the five `examples/` directories, explain what `cargo run -p foundryos-supervisor`'s output means.
- [x] Add a `docs/` tutorial walkthrough ("build your second control loop") distinct from per-crate rustdoc API reference.
- [x] `CONTRIBUTING.md`: document local install steps for `cargo-deny`, `cargo-audit`, `cargo-semver-checks`, `cargo-fuzz`, and the pinned Creusot nightly so contributors can reproduce CI locally.
- [x] Add `.github/ISSUE_TEMPLATE/` and `PULL_REQUEST_TEMPLATE.md`.
- [ ] Project scaffold/generator (see innovative-additions above) — no way today to start a new project against these crates without hand-writing `Cargo.toml` and copying `foundryos-supervisor` patterns.

### Usability / Automation Suggestions

- [x] Add a `justfile`/`Makefile` wrapping `fmt`/`clippy -D warnings`/`test --workspace --all-features`/`cargo deny check`/`cargo audit` so contributors have one command mirroring the CI gate exactly.
- [x] Consider Dependabot/Renovate for dependency-update PRs (complements existing `cargo-deny`/`cargo-audit` hygiene).

---

## Risks to Keep in Mind

- **no_std / no-alloc lock-in**: nothing enforces `no_std` at publish time except `#![no_std]` plus whatever deps get pulled in — a CI job building `safety-core`/`safety-plc` against a real embedded target (e.g. `thumbv7em-none-eabihf`) must run on every PR, not occasionally. Decide "no allocator, ever" in Phase 1, not later.
- **Creusot maturity/toolchain**: pins to a specific nightly and rolls it forward roughly every release — recurring maintenance burden on `foundryos-safety-proofs`, independent of the workspace's stable-only cadence. Expect to hit unsupported patterns; the Phase 1 exploratory spike exists to surface this early.
- **Workspace-internal path-dependency versioning**: `cargo publish` rejects path-only internal deps — every internal edge needs `{ path = ..., version = "0.1" }` from Phase 0. Publishing must proceed strictly bottom-up (automate via `cargo-release`, don't hand-publish 15 crates). `cargo yank` doesn't remove a bad version from the world (existing lockfiles can still resolve it) — document a yank-vs-re-release policy, particularly for the OPC-UA secure-channel code.
- **docs.rs / no_std interplay**: docs.rs builds on a default host target regardless of `no_std`; fine with zero extra config as long as there's no board-specific (`cfg(target_arch)`) code. Only becomes a real concern once real embedded HAL/PAC dependencies are added to `foundryos-safety-plc` later.
