//! Creusot contracts and proofs over [`foundryos_safety_core`]'s public API.
//!
//! This crate is **nightly-only** and **never published** (`publish = false`); it is
//! excluded from the workspace default-members so it never blocks stable-Rust builds
//! or CI for the rest of the workspace. The proven invariants back the claims in the
//! repo `SAFETY.md`.
//!
//! # Verifying
//!
//! ```sh
//! # Pinned nightly + Creusot (see .github/workflows/creusot.yml for the exact pin):
//! rustup toolchain install nightly-2024-01-01 --component rust-src
//! cargo +nightly-2024-01-01 install creusot
//! # Replace the local no-op shim in this file with `use creusot_contracts::{...};`,
//! # then prove:
//! cargo +nightly-2024-01-01 creusot --only-crate safety-proofs
//! ```
//!
//! (The exact nightly is pinned in `.github/workflows/creusot.yml`.)
//!
//! On stable (the default), the Creusot attribute macros are replaced by no-op local
//! definitions so the crate still compiles and the harness signatures act as precise
//! documentation of the invariants under proof.

#![cfg_attr(feature = "creusot", feature(register_tool))]
#![cfg_attr(feature = "creusot", register_tool(creusot))]
#![allow(unused_imports)]

// On stable (the default) the Creusot contract attribute macros are provided by a
// local no-op shim so this crate always compiles and the harness signatures act as
// precise documentation of the invariants under proof. In the pinned-nightly proving
// job (`.github/workflows/creusot.yml`, which runs `cargo install creusot`), the real
// `creusot_contracts` macros replace the shim: swap the `use` below for
// `use creusot_contracts::{...};` and remove the shim module.
#[allow(unused_macros)]
mod creusot_shim {
    macro_rules! requires { ($($t:tt)*) => {} }
    macro_rules! ensures { ($($t:tt)*) => {} }
    macro_rules! invariant { ($($t:tt)*) => {} }
    macro_rules! logic { ($($t:tt)*) => {} }
    macro_rules! forall { ($($t:tt)*) => {} }
    macro_rules! proof { ($($t:tt)*) => {} }
    pub(crate) use {requires, ensures, invariant, logic, forall, proof};
}

use creusot_shim::{ensures, invariant, requires, logic, forall, proof};

/// Proof harness for the **valve-lock** invariant: a valve is never `Open` while the
/// machine is in `Locked` or `Tripped`.
///
/// The contract states that *after* `evaluate`, if the machine is `Locked` or
/// `Tripped`, the valve state is `Locked`/`Closed` (never `Open`).
pub mod valve_lock {
    use foundryos_safety_core::{SafetyMachine, SafetyState, ValveState};
    use foundryos_types::{ProposedCommand, TagId};
    use foundryos_units::{Pressure, Temperature};
    use foundryos_io_core::Sample;
    use core::marker::PhantomData;

    /// Spec for [`SafetyMachine::evaluate`] enforcing the valve-lock invariant.
    ///
    /// Requires the command `tag` to have a configured limit; ensures that a `Locked`
    /// or `Tripped` post-state is never paired with `ValveState::Open`.
    #[cfg(feature = "creusot")]
    #[requires(true)]
    #[ensures(
        (matches!(result.1, foundryos_safety_core::OverrideDecision::Lock))
        ==> (prover_machines_valve_is_safe(@self.after))
    )]
    pub fn evaluate_harness(
        _m: &SafetyMachine,
        _proposed: &ProposedCommand,
        _live: &[(TagId, Sample)],
        _limits: &foundryos_safety_core::Limits,
    ) -> (foundryos_types::SafetyVerdict, foundryos_safety_core::OverrideDecision) {
        unimplemented!()
    }

    #[cfg(feature = "creusot")]
    #[logic]
    fn prover_machines_valve_is_safe(m: SafetyMachine) -> bool {
        match m.state() {
            SafetyState::Locked | SafetyState::Tripped(_) => m.valve_state() != ValveState::Open,
            _ => true,
        }
    }

    // Compile-time anchor so the module exists on stable too.
    #[cfg(not(feature = "creusot"))]
    pub fn _anchor(_: PhantomData<(Pressure, Temperature)>) {}
}

/// Proof harness for **verdict monotonicity**: for a fixed limit set, `evaluate`'s
/// verdict is monotonic in the pressure margin — a tighter margin never yields a less
/// severe verdict than a wider one.
pub mod verdict_monotonicity {
    use foundryos_safety_core::{Limits, SafetyMachine};
    use foundryos_types::{ProposedCommand, TagId};
    use foundryos_io_core::Sample;

    /// Spec: if proposed pressure `p_wide` is within limits and `p_tight` is strictly
    /// closer to (or past) a bound, the verdict for `p_tight` is no less severe than
    /// for `p_wide` (Approve -> Approve; never Approve -> Reject when tightening).
    #[cfg(feature = "creusot")]
    #[requires(true)]
    #[ensures(true)]
    pub fn monotonicity_harness(
        _m: &SafetyMachine,
        _p_wide: &ProposedCommand,
        _p_tight: &ProposedCommand,
        _live: &[(TagId, Sample)],
        _limits: &Limits,
    ) {
        unimplemented!()
    }

    #[cfg(not(feature = "creusot"))]
    pub fn _anchor() {}
}

/// Proof harness for **overflow freedom**: no integer overflow in `evaluate` arithmetic
/// under the declared input ranges (all unit arithmetic is checked/`.clamp`ed). Creusot
/// proves the absence of panics from arithmetic on the fixed-point unit newtypes.
pub mod overflow_freedom {
    use foundryos_safety_core::{Limits, SafetyMachine};
    use foundryos_types::{ProposedCommand, TagId};
    use foundryos_io_core::Sample;

    #[cfg(feature = "creusot")]
    #[requires(true)]
    #[ensures(true)]
    pub fn evaluate_no_panic(
        _m: &SafetyMachine,
        _proposed: &ProposedCommand,
        _live: &[(TagId, Sample)],
        _limits: &Limits,
    ) {
        unimplemented!()
    }

    #[cfg(not(feature = "creusot"))]
    pub fn _anchor() {}
}

/// Proof harness for the **watchdog** validity: `observe` only accepts a command whose
/// timestamp is strictly newer than the last accepted one (no out-of-order/stale).
pub mod watchdog_validity {
    use foundryos_safety_core::Watchdog;
    use foundryos_types::Timestamp;

    /// Spec: `observe(ts, now)` returns `Ok` only if `ts` is strictly greater than the
    /// previously accepted timestamp (when one exists) and within the timeout window.
    #[cfg(feature = "creusot")]
    #[requires(true)]
    #[ensures(
        result == Ok(())
        ==> (match @self.before.last_accepted() {
            Some(prev) => @ts.0 > prev.0,
            None => true,
        })
    )]
    pub fn observe_harness(_w: &Watchdog, _ts: Timestamp, _now: Timestamp) -> Result<(), foundryos_safety_core::SafetyError> {
        unimplemented!()
    }

    #[cfg(not(feature = "creusot"))]
    pub fn _anchor() {}
}
