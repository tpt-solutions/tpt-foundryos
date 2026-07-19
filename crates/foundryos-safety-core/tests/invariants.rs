//! Property tests for the safety invariants that Phase 5 will prove with Creusot.
//!
//! These run on the host only (proptest requires `std`); they are not part of the
//! embedded `no_std` build.

use foundryos_safety_core::{Limits, Limit, SafetyMachine, SafetyState, ValveState};
use foundryos_types::{ProposedCommand, TagId};
use foundryos_units::{Pressure, Temperature};
use proptest::prelude::*;

fn limits() -> Limits {
    let mut l = Limits::new();
    l.add(Limit {
        tag: TagId(1),
        min_pressure: Pressure::from_kpa(100),
        max_pressure: Pressure::from_kpa(500),
        min_temp: Temperature::from_kelvin(300),
        max_temp: Temperature::from_kelvin(1200),
    })
    .unwrap();
    l
}

fn cmd(p: i64, t: i64) -> ProposedCommand {
    ProposedCommand {
        tag: TagId(1),
        pressure: Some(Pressure::from_kpa(p)),
        temperature: Some(Temperature::from_kelvin(t)),
        flow: None,
        voltage: None,
    }
}

fn live(p: i64, t: i64) -> [(TagId, foundryos_io_core::Sample); 2] {
    [
        (TagId(1), foundryos_io_core::Sample::Pressure(Pressure::from_kpa(p))),
        (TagId(1), foundryos_io_core::Sample::Temperature(Temperature::from_kelvin(t))),
    ]
}

proptest! {
    /// Invariant 1 (valve-lock): once the machine enters `Locked` or `Tripped`, the
    /// valve is never `Open` on any subsequent `evaluate`.
    #[test]
    fn valve_never_open_while_locked_or_tripped(
        p1 in 0i64..2000, t1 in 0i64..3000,
        p2 in 0i64..2000, t2 in 0i64..3000,
        p3 in 0i64..2000, t3 in 0i64..3000,
    ) {
        let mut m = SafetyMachine::new();
        m.evaluate(&cmd(p1, t1), &live(p1, t1), &limits());
        m.evaluate(&cmd(p2, t2), &live(p2, t2), &limits());
        if matches!(m.state(), SafetyState::Locked | SafetyState::Tripped(_)) {
            let _ = m.evaluate(&cmd(p3, t3), &live(p3, t3), &limits());
            prop_assert_ne!(m.valve_state(), ValveState::Open);
        }
    }

    /// Invariant 2 (verdict monotonicity in pressure margin): if a proposed pressure is
    /// moved *further* outside the limit, the verdict can only become more severe
    /// (Approve -> Reject). A command at the limit is approved; one further out is
    /// rejected.
    #[test]
    fn verdict_monotonic_in_pressure_margin(p in 500i64..2000) {
        let mut m = SafetyMachine::new();
        let (v_in, _) = m.evaluate(&cmd(450, 800), &live(450, 800), &limits());
        // 450 is within [100,500] -> Approve. A larger p beyond 500 must not approve.
        let mut m2 = SafetyMachine::new();
        let (v_out, _) = m2.evaluate(&cmd(p, 800), &live(p, 800), &limits());
        if p > 500 {
            prop_assert_eq!(v_out, foundryos_types::SafetyVerdict::Reject);
        } else {
            prop_assert_eq!(v_in, foundryos_types::SafetyVerdict::Approve);
            prop_assert_eq!(v_out, foundryos_types::SafetyVerdict::Approve);
        }
    }

    /// A command strictly inside the envelope is always approved (no spurious veto).
    #[test]
    fn interior_always_approved(p in 110i64..490, t in 310i64..1190) {
        let mut m = SafetyMachine::new();
        let (v, d) = m.evaluate(&cmd(p, t), &live(p, t), &limits());
        prop_assert_eq!(v, foundryos_types::SafetyVerdict::Approve);
        prop_assert_eq!(d, foundryos_types::OverrideDecision::Allow);
        prop_assert_eq!(m.valve_state(), ValveState::Open);
    }
}
