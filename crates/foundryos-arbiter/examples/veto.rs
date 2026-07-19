//! Demonstrate the arbiter's safety veto: a runaway (over-pressured) plant causes the
//! safety domain to reject a control command, so the proposed write never reaches IO.
//!
//! Run with: `cargo run -p foundryos-arbiter --example veto`

use foundryos_arbiter::{Arbiter, Arbitration, TagMap};
use foundryos_control_core::{ControlOutput, Setpoint};
use foundryos_io_core::IoSink;
use foundryos_safety_core::{Limit, Limits, SafetyState};
use foundryos_sim_plant::{tags as sim_tags, Fault, SimPlant};
use foundryos_units::{MassFlow, Pressure, Temperature, Voltage};

fn tag_map() -> TagMap {
    TagMap {
        reactor_temp: sim_tags::REACTOR_TEMP,
        reactor_pressure: sim_tags::REACTOR_PRESSURE,
        cell_voltage: sim_tags::CELL_VOLTAGE,
        coolant_flow: sim_tags::COOLANT_FLOW,
    }
}

fn limits() -> Limits {
    let mut l = Limits::new();
    l.add(Limit {
        tag: sim_tags::REACTOR_PRESSURE,
        min_pressure: Pressure::from_kpa(0),
        max_pressure: Pressure::from_kpa(900),
        min_temp: Temperature::from_kelvin(0),
        max_temp: Temperature::from_kelvin(2000),
    })
    .unwrap();
    l
}

fn main() {
    // Build a plant already in runaway: too much voltage, no relief, until overpressured.
    let mut plant = SimPlant::new();
    plant.set_fault(Fault::RunawayHeating, true);
    plant
        .write(sim_tags::CELL_VOLTAGE, foundryos_io_core::Sample::Voltage(Voltage::from_milli_volt(5000)))
        .unwrap();
    for _ in 0..400 {
        plant.tick();
    }
    assert!(plant.reactor_state().pressure_pa > 900_000.0, "plant must be overpressured");

    let mut arb = Arbiter::new(plant, limits(), tag_map());
    let cmd = ControlOutput {
        voltage: Voltage::from_milli_volt(3000),
        coolant: MassFlow::from_kg_per_s(1, 0),
    };

    let outcome = arb.apply(&cmd, &Setpoint::default());
    println!("arbiter outcome: {outcome:?}");
    assert_eq!(outcome, Arbitration::Vetoed);
    assert!(matches!(arb.safety_state(), SafetyState::Tripped(_)));

    // Crucially, the vetoed command never reached the plant.
    assert_ne!(arb.read_voltage(), Voltage::from_milli_volt(3000));
    println!("verdict: command was vetoed and NOT written to IO — safety authority held.");
}
