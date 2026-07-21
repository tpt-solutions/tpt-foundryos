//! Hello world: a single safety evaluation with no IO traits, no sim-plant, no twin.
//!
//! This is the simplest possible integration with `foundryos-safety-core`:
//! construct a machine, define limits, feed sensor readings, and evaluate a
//! proposed command.
//!
//! ```sh
//! cargo run --example hello_safety -p foundryos-safety-core
//! ```

use foundryos_io_core::Sample;
use foundryos_safety_core::{Limit, Limits, OverrideDecision, SafetyMachine, SafetyVerdict};
use foundryos_types::{ProposedCommand, TagId};
use foundryos_units::{Pressure, Temperature};

fn main() {
    // 1. Define a safety limit for tag 1 (reactor pressure + temperature).
    let mut limits = Limits::new();
    limits
        .add(Limit {
            tag: TagId(1),
            min_pressure: Pressure::from_kpa(50),
            max_pressure: Pressure::from_kpa(500),
            min_temp: Temperature::from_kelvin(200),
            max_temp: Temperature::from_kelvin(1200),
        })
        .unwrap();

    // 2. Create a fresh safety machine (Nominal state, valve Open).
    let mut machine = SafetyMachine::new();

    // 3. Simulated sensor readings: 300 kPa, 800 K (both within limits).
    let live = [
        (TagId(1), Sample::Pressure(Pressure::from_kpa(300))),
        (TagId(1), Sample::Temperature(Temperature::from_kelvin(800))),
    ];

    // 4. A proposed control command: set 300 kPa, 800 K.
    let cmd = ProposedCommand {
        tag: TagId(1),
        pressure: Some(Pressure::from_kpa(300)),
        temperature: Some(Temperature::from_kelvin(800)),
        flow: None,
        voltage: None,
    };

    // 5. Evaluate.
    let (verdict, decision) = machine.evaluate(&cmd, &live, &limits);

    println!("=== FoundryOS Safety Hello World ===");
    println!("Sensor:  300 kPa, 800 K");
    println!("Command: 300 kPa, 800 K");
    println!("Verdict: {:?}", verdict);
    println!("Decision: {:?}", decision);
    println!("Valve:   {:?}", machine.valve_state());

    assert_eq!(verdict, SafetyVerdict::Approve);
    assert_eq!(decision, OverrideDecision::Allow);
    println!("\nResult: APPROVED (valve stays open)");

    // 6. Now try an out-of-range command: 600 kPa exceeds max_pressure.
    let bad_cmd = ProposedCommand {
        tag: TagId(1),
        pressure: Some(Pressure::from_kpa(600)),
        temperature: Some(Temperature::from_kelvin(800)),
        flow: None,
        voltage: None,
    };
    let (verdict, decision) = machine.evaluate(&bad_cmd, &live, &limits);
    println!("\n--- Out-of-range command ---");
    println!("Command: 600 kPa, 800 K");
    println!("Verdict: {:?}", verdict);
    println!("Decision: {:?}", decision);
    println!("Valve:   {:?}", machine.valve_state());

    assert_eq!(verdict, SafetyVerdict::Reject);
    assert_eq!(decision, OverrideDecision::Lock);
    println!("\nResult: REJECTED (valve locked safe)");
}
