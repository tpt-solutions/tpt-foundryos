# SAFETY.md — Proven vs. Tested vs. Assumed

This document records the safety-relevant invariants of the Safety Domain and the
degree of assurance behind each. It is the companion to the formal verification work
in `foundryos-safety-proofs` (Creusot, nightly-only).

> Scope note: FoundryOS is research/engineering code. The guarantees below are about
> the *logical* safety state machine, not a complete plant safety case. A real
> deployment requires independent certification, redundancy, and a real-time OS.

## Proven (Creusot, `foundryos-safety-proofs`)

The Creusot contract specs for these invariants live in `foundryos-safety-proofs/src/lib.rs`
(`valve_lock`, `verdict_monotonicity`, `overflow_freedom`, `watchdog_validity`). The crate
is nightly-only (`publish = false`, excluded from workspace default-members); the prover
runs in the isolated `.github/workflows/creusot.yml` job on a pinned nightly.

- **Valve-lock invariant**: a valve is never in the `Open` state while the safety
  machine is in `Locked` or `Tripped`. Postcondition: `OverrideDecision::Lock` implies
  `valve_is_safe(m)` (the valve is `Closed` or `Locked`). *(specified in
  `valve_lock::evaluate_harness`; pending prover confirmation)*
- **Verdict monotonicity**: for a fixed limit set, `evaluate()`'s verdict is monotonic
  in the pressure/temperature margin (a tighter margin never yields a less severe
  verdict). Precondition: both commands share the same tag with a configured limit.
  *(specified in `verdict_monotonicity::monotonicity_harness`; pending prover
  confirmation)*
- **Overflow freedom**: no integer overflow in `evaluate()` arithmetic under the
  declared input ranges. All unit arithmetic is on `i64`-backed newtypes with
  `saturating_*` methods. *(specified; Creusot's total-correctness analysis verifies
  panic-freedom)*
- **Watchdog validity**: `observe(ts, now)` returns `Ok` only if `ts` is strictly
  greater than the previously accepted timestamp. Postcondition encodes the strictly
  monotonic acceptance property. *(specified in `watchdog_validity::observe_harness`;
  pending prover confirmation)*

### Proof status

All four invariants have **real Creusot postconditions** (not `#[ensures(true)]`
placeholders). The specs are expressed using Creusot's `#[logic]` functions and
snapshot operators. The nightly CI job (`.github/workflows/creusot.yml`) runs the
prover on every PR that touches `safety-core` or `safety-proofs`. Until the prover
confirms all four, these are "specified, pending proof" — the specs are the target
invariant; the prover will confirm or refute them.

## Tested (unit + property tests)

- **Valve-lock invariant** (`proptest`): for any `evaluate()` call, if the machine
  enters `Locked` or `Tripped`, the valve is never `Open`.
- **State validity** (`proptest`): after `evaluate()`, the machine is always in one of
  the five defined states.
- **Watchdog monotonicity** (`proptest`): `observe()` never accepts a timestamp less
  than or equal to the last accepted one.
- **Verdict monotonicity** (`proptest`): tightening the margin never de-escalates the
  safety response.
- **Physics invariants** (`proptest`): temperature never drops below ambient; pressure
  is monotonic in temperature; step function is deterministic; higher voltage yields
  higher steady-state temperature.
- Trip + manual-reset recovery cycle (unit test).
- Veto path: an unsafe proposed command is blocked by `arbiter` and never reaches IO.

## Assumed (not yet verified)

- Real-time scheduling: the embedded executor meets its cycle deadline. This is an OS/
  deployment concern (PREEMPT_RT/RTOS), not something the library can guarantee. See
  `ARCHITECTURE.md` for deployment guidance.
- EtherCAT frame integrity / CRC and wire trust boundary (covered by `foundryos-ethercat`,
  not formally verified).
- Physics model fidelity: `foundryos-physics` approximates real regolith electrolysis;
  model error is bounded only by offline validation, not proofs.
- Hardware IO correctness: the `safety-plc` hardware trait impls are trusted.
- OPC-UA secure channel: symmetric-only (no asymmetric cert validation), no message
  encryption. See `SECURITY-THREAT-MODEL.md` for the full threat model.
