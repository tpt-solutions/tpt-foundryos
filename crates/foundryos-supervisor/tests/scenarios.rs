//! Scenario integration tests for the supervisor v0 loop.

use foundryos_control_core::Setpoint;
use foundryos_sim_plant::Fault;
use foundryos_supervisor::Supervisor;

#[test]
fn normal_operation_runs_and_approves() {
    let mut sup = Supervisor::new(Setpoint::default());
    let approved = sup.run(500);
    assert!(approved > 0, "expected some approved cycles");
    assert!(sup.cycles() == 500);
}

#[test]
fn induced_runaway_trips_safety_and_recovers() {
    let mut sup = Supervisor::new(Setpoint::default());
    // Run normally for a while.
    sup.run(200);
    assert!(matches!(sup.safety_state(), foundryos_safety_core::SafetyState::Nominal | foundryos_safety_core::SafetyState::Warning));

    // Inject a coolant-loss + runaway-heating fault.
    sup.inject_fault(Fault::CoolantLoss, true);
    sup.inject_fault(Fault::RunawayHeating, true);

    // Run long enough for the plant to exceed the pressure limit.
    let mut vetoed = false;
    for _ in 0..1000 {
        let outcome = sup.cycle();
        if matches!(outcome, foundryos_arbiter::Arbitration::Vetoed) {
            vetoed = true;
            break;
        }
    }
    assert!(vetoed, "safety must veto once the plant exceeds limits");
    assert!(matches!(
        sup.safety_state(),
        foundryos_safety_core::SafetyState::Tripped(_)
    ));

    // Operator recovery: clear faults, manual-reset, reset.
    sup.inject_fault(Fault::CoolantLoss, false);
    sup.inject_fault(Fault::RunawayHeating, false);
    // Allow the plant to cool by running many cycles with no fault.
    sup.run(2000);
    // The arbiter is still tripped; perform manual reset + reset.
    sup.arbiter_manual_reset();
    sup.arbiter_reset();
    assert!(matches!(sup.safety_state(), foundryos_safety_core::SafetyState::Nominal));
}

#[test]
fn valve_fault_locks_and_recovers() {
    let mut sup = Supervisor::new(Setpoint::default());
    sup.run(100);
    // Simulate a hard interlock (operator E-stop equivalent).
    sup.arbiter_lock();
    let outcome = sup.cycle();
    assert!(matches!(outcome, foundryos_arbiter::Arbitration::Locked));
    assert!(matches!(sup.safety_state(), foundryos_safety_core::SafetyState::Locked));
    // Recover.
    sup.arbiter_manual_reset();
    sup.arbiter_reset();
    assert!(matches!(sup.safety_state(), foundryos_safety_core::SafetyState::Nominal));
}
