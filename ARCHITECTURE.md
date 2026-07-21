# Architecture

FoundryOS is a Cargo workspace of separately-published `foundryos-*` crates. It is
split into two domains that must never depend on each other circularly:

- **Safety Domain** (`no_std`, optionally `no_alloc`): `units`, `types`, `safety-core`,
  `safety-plc`. Formally verified where it matters. Has hardware-level override
  authority.
- **Control Domain** (`std`): `types`, `io-core`, `physics`, `sim-plant`,
  `digital-twin`, `control-core`, `control-feedforward`. Optimizes yield and predicts
  thermal trajectories.
- **Bridge**: `arbiter` depends on both `safety-core` and `control-core`. In real
  deployment the safety evaluation happens on separate hardware over EtherCAT; the
  `arbiter` crate is the dev/sim monolith stand-in.

## Dependency graph (acyclic)

```
units → types → safety-core ─┬─ safety-proofs (isolated, publish=false, nightly)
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

**Safety never depends on Control.** This is a hard architectural invariant: the
verified safety state machine must remain analyzable in isolation.

## Domain boundaries

### Safety Domain
- `foundryos-safety-core` is `#![no_std]`, `#![forbid(unsafe_code)]`, and (for the
  embedded PLC target) allocator-free. It exposes `evaluate()`, limit models, the
  valve-lock state machine, and watchdog logic.
- `foundryos-safety-plc` provides the cyclic executor and hardware IO glue that runs
  `safety-core` on a real PLC. In production this runs on separate hardware from the
  supervisor, communicating only over EtherCAT frames.

### Control Domain
- `foundryos-physics` is a pure model of molten regolith electrolysis (heat
  generation, loss, coolant transfer) with no IO.
- `foundryos-sim-plant` is a **permanent, production-quality** simulated hardware
  backend implementing `io-core`, driven by `physics`, with fault injection. It is
  not demo scaffolding — it stands in for hardware that does not exist.
- `foundryos-digital-twin` runs the physics forward in time to predict the outcome of
  control actions before they are applied (feed-forward basis).

### Arbitration
`foundryos-arbiter` is the only crate depending on both safety and control cores. Flow:
control proposes a command → safety evaluates it → approved writes reach the IO
backend. An unsafe proposal is vetoed and never reaches hardware.

## Production topology warning

Do **not** "simplify" the safety/control split back into a single process for a real
plant. The separation is physically realized: `foundryos-safety-plc` runs on distinct
hardware, and the only channel between domains is EtherCAT. The `arbiter` monolith is
a development/CI convenience.

## Real-time determinism (deployment concern)

The FoundryOS library crates are designed for real-time use but do **not** themselves
guarantee OS-level scheduling determinism. The following are deployment concerns that
must be addressed outside the library:

- **Cycle deadline**: `foundryos-safety-plc`'s cyclic executor assumes the underlying
  OS/RTOS meets its scheduling deadline. On Linux, a PREEMPT_RT patched kernel or a
  dedicated RTOS is required. On bare-metal (the production PLC target), the HAL
  provides the timing guarantee.
- **Jitter**: EtherCAT distributed-clock synchronization and OPC-UA publish intervals
  are configured at deployment time, not by the library. The library provides the
  primitives; the deployment configures the timing.
- **Priority inversion**: The safety evaluation (`evaluate()`) must run at a higher
  priority than the control loop. This is an OS scheduling policy, not a library
  concern.
- **Interrupt latency**: On embedded targets, the PLC's interrupt handler must meet the
  EtherCAT frame deadline. This is a hardware/HAL concern.

The library's `no_std` + `no_alloc` design for the safety domain makes it compatible
with hard-real-time runtimes, but the actual scheduling guarantees are the deployment's
responsibility.
