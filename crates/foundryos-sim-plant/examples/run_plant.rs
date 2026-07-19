//! Drive the simulated plant: command a cell voltage and coolant flow, advance the
//! physics, and read back the resulting reactor temperature/pressure.
//!
//! Run with: `cargo run -p foundryos-sim-plant --example run_plant`

use foundryos_io_core::{IoSource, IoSink, Sample};
use foundryos_sim_plant::tags;
use foundryos_sim_plant::SimPlant;
use foundryos_units::{MassFlow, Voltage};

fn main() {
    let mut plant = SimPlant::new();

    // Command actuators through the IoSink interface.
    plant
        .write(tags::CELL_VOLTAGE, Sample::Voltage(Voltage::from_milli_volt(3000)))
        .expect("cell voltage is writable");
    plant
        .write(tags::COOLANT_FLOW, Sample::MassFlow(MassFlow::from_kg_per_s(1, 0)))
        .expect("coolant flow is writable");

    // Advance the reactor physics and watch the temperature climb.
    for step in 1..=20 {
        plant.tick();
        let t = plant.read(tags::REACTOR_TEMP).unwrap();
        let p = plant.read(tags::REACTOR_PRESSURE).unwrap();
        println!("step {step:2}: temp = {t:?}, pressure = {p:?}");
    }

    println!("steps executed: {}", plant.step_count());
}
