//! `foundryos-supervisor` entry point (v0).
//!
//! Runs the in-process supervisor against the permanent simulated plant backend for a
//! fixed number of control cycles and reports the outcome. This is the first fully
//! runnable, testable milestone.

use foundryos_control_core::Setpoint;
use foundryos_supervisor::Supervisor;

fn main() {
    let setpoint = Setpoint::default();
    let mut sup = Supervisor::new(setpoint);

    const CYCLES: u64 = 1_000;
    let approved = sup.run(CYCLES);

    println!(
        "foundryos-supervisor v0: ran {} cycles, {} approved, {} vetoed/locked",
        sup.cycles(),
        approved,
        CYCLES - approved
    );
    println!("final safety state: {:?}", sup.safety_state());

    // Demonstrate the OPC-UA address-space mirror for an external HMI.
    let host = sup.opcua_host();
    println!(
        "opcua nodes: temp={:?} pressure={:?} voltage={:?} safety={:?}",
        host.read(foundryos_supervisor::opcua_host::nodes::REACTOR_TEMP),
        host.read(foundryos_supervisor::opcua_host::nodes::REACTOR_PRESSURE),
        host.read(foundryos_supervisor::opcua_host::nodes::CELL_VOLTAGE),
        host.read(foundryos_supervisor::opcua_host::nodes::SAFETY_STATE),
    );

    if approved == 0 {
        eprintln!("warning: no commands were approved; check plant/safety wiring");
        std::process::exit(1);
    }
}
