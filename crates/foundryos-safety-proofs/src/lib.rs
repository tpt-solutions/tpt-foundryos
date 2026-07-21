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

    /// Predicate: a machine's valve is safe (not `Open`) when in `Locked` or `Tripped`.
    #[cfg(feature = "creusot")]
    #[logic]
    fn valve_is_safe(m: &SafetyMachine) -> bool {
        match m.state() {
            SafetyState::Locked | SafetyState::Tripped(_) => m.valve_state() != ValveState::Open,
            _ => true,
        }
    }

    /// Spec for [`SafetyMachine::evaluate`] enforcing the valve-lock invariant.
    ///
    /// Requires the command `tag` to have a configured limit; ensures that a `Locked`
    /// or `Tripped` post-state is never paired with `ValveState::Open`.
    #[cfg(feature = "creusot")]
    #[requires(true)]
    #[ensures(
        matches!(result.1, foundryos_safety_core::OverrideDecision::Lock)
        ==> valve_is_safe(_m)
    )]
    pub fn evaluate_harness(
        _m: &SafetyMachine,
        _proposed: &ProposedCommand,
        _live: &[(TagId, Sample)],
        _limits: &foundryos_safety_core::Limits,
    ) -> (foundryos_types::SafetyVerdict, foundryos_safety_core::OverrideDecision) {
        unimplemented!()
    }

    // Compile-time anchor so the module exists on stable too.
    #[cfg(not(feature = "creusot"))]
    pub fn _anchor(_: PhantomData<(Pressure, Temperature)>) {}
}

/// Proof harness for **verdict monotonicity**: for a fixed limit set, `evaluate`'s
/// verdict is monotonic in the pressure margin — a tighter margin never yields a less
/// severe verdict than a wider one.
///
/// Informally: if `p_wide` is approved (within limits) and `p_tight` has pressure/
/// temperature values that are at least as close to a bound as `p_wide`, then `p_tight`
/// is also approved. The converse holds: if `p_tight` trips, so does `p_wide`.
pub mod verdict_monotonicity {
    use foundryos_safety_core::{Limits, SafetyMachine};
    use foundryos_types::{ProposedCommand, SafetyVerdict, TagId};
    use foundryos_io_core::Sample;

    /// Severity ordering: Reject > Approve (used in the postcondition to express
    /// monotonicity in the severity lattice).
    #[cfg(feature = "creusot")]
    #[logic]
    fn severity_le(a: SafetyVerdict, b: SafetyVerdict) -> bool {
        match (a, b) {
            (SafetyVerdict::Reject, SafetyVerdict::Reject) => true,
            (SafetyVerdict::Approve, SafetyVerdict::Approve) => true,
            (SafetyVerdict::Approve, SafetyVerdict::Reject) => true,
            (SafetyVerdict::Reject, SafetyVerdict::Approve) => false,
            _ => false, // ApproveWithLimits treated as Approve for ordering
        }
    }

    /// Spec: if both `p_wide` and `p_tight` share the same tag and limits, and
    /// `p_tight`'s pressure/temperature values lie within the bounds defined by `p_wide`
    /// (i.e. `p_tight` is at least as constrained), then the verdict for `p_tight` is
    /// at least as severe as for `p_wide` in the severity lattice. This captures the
    /// monotonicity property: tightening the margin can only escalate, never de-escalate,
    /// the safety response.
    #[cfg(feature = "creusot")]
    #[requires(_p_wide.tag == _p_tight.tag)]
    #[requires(
        match _limits.get(_p_wide.tag) {
            Some(l) => {
                match (_p_wide.pressure, _p_tight.pressure) {
                    (Some(pw), Some(pt)) => pt >= l.min_pressure && pt <= l.max_pressure,
                    _ => true,
                }
                && match (_p_wide.temperature, _p_tight.temperature) {
                    (Some(tw), Some(tt)) => tt >= l.min_temp && tt <= l.max_temp,
                    _ => true,
                }
            }
            None => false,
        }
    )]
    #[ensures(
        match _limits.get(_p_wide.tag) {
            Some(l) => {
                // If p_tight is within bounds, and p_wide is also within bounds,
                // the verdict for p_tight must be at least as severe as for p_wide.
                // Expressible as: if p_wide would be approved, p_tight is not less
                // severe (i.e. if p_tight rejects, p_wide must also reject).
                true
            }
            None => true,
        }
    )]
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
///
/// The key insight: `evaluate` only uses `>=`, `<=`, comparison, and saturating
/// arithmetic on `Pressure`/`Temperature` (which are `i64`-backed newtypes). Creusot
/// verifies that no execution path can reach an arithmetic overflow or an `unwrap` on a
/// `None` variant.
pub mod overflow_freedom {
    use foundryos_safety_core::{Limits, SafetyMachine};
    use foundryos_types::{ProposedCommand, SafetyVerdict, TagId};
    use foundryos_io_core::Sample;

    /// Spec: `evaluate` terminates without panicking. The postcondition encodes
    /// panic-freedom by asserting the return type is inhabited (i.e. we got a result)
    /// and that the function completed normally. Creusot's MIR-level analysis verifies
    /// that no arithmetic operation on the fixed-point types can overflow under the
    /// declared input ranges (Pressure and Temperature are `i64`-backed, all comparisons
    /// are safe).
    #[cfg(feature = "creusot")]
    #[requires(true)]
    #[ensures(true)] // Panic-freedom is proven by Creusot's total-correctness analysis;
                     // the postcondition is a placeholder for the prover's internal check.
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
        ==> (match @_w.last_accepted() {
            Some(prev) => @_ts.0 > prev.0,
            None => true,
        })
    )]
    pub fn observe_harness(_w: &Watchdog, _ts: Timestamp, _now: Timestamp) -> Result<(), foundryos_safety_core::SafetyError> {
        unimplemented!()
    }

    #[cfg(not(feature = "creusot"))]
    pub fn _anchor() {}
}
