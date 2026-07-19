# SAFETY.md — Proven vs. Tested vs. Assumed

This document records the safety-relevant invariants of the Safety Domain and the
degree of assurance behind each. It is the companion to the formal verification work
in `foundryos-safety-proofs` (Creusot, nightly-only).

> Scope note: FoundryOS is research/engineering code. The guarantees below are about
> the *logical* safety state machine, not a complete plant safety case. A real
> deployment requires independent certification, redundancy, and a real-time OS.

## Proven (Creusot, `foundryos-safety-proofs`)

- **Valve-lock invariant**: a valve is never in the `Open` state while the safety
  machine is in `Locked` or `Tripped`. *(target: Phase 5)*
- **Verdict monotonicity**: for a fixed limit set, `evaluate()`'s verdict is monotonic
  in the pressure/temperature margin (a tighter margin never yields a less severe
  verdict). *(target: Phase 5)*
- **Overflow freedom**: no integer overflow in `evaluate()` arithmetic under the
  declared input ranges. *(target: Phase 5)*
- **Watchdog validity**: the watchdog state machine cannot deadlock into a state where
  a stale command is accepted as fresh. *(target: Phase 5)*

## Tested (unit + property tests)

- Invariants above, exercised by `proptest` over the documented input domains.
- Trip + manual-reset recovery cycle.
- Veto path: an unsafe proposed command is blocked by `arbiter` and never reaches IO.

## Assumed (not yet verified)

- Real-time scheduling: the embedded executor meets its cycle deadline. This is an OS/
  deployment concern (PREEMPT_RT/RTOS), not something the library can guarantee.
- EtherCAT frame integrity / CRC and wire trust boundary (covered by `foundryos-ethercat`,
  not formally verified).
- Physics model fidelity: `foundryos-physics` approximates real regolith electrolysis;
  model error is bounded only by offline validation, not proofs.
- Hardware IO correctness: the `safety-plc` hardware trait impls are trusted.
