//! Use the digital twin to predict a control trajectory and check whether it would
//! trip the plant's pressure/temperature limits before the command is ever applied.
//!
//! Run with: `cargo run -p foundryos-digital-twin --example predict`

use foundryos_digital_twin::DigitalTwin;
use foundryos_units::{MassFlow, Pressure, Temperature, Voltage};

fn main() {
    let twin = DigitalTwin::new();

    let voltage = Voltage::from_milli_volt(4000);
    let coolant = MassFlow::from_kg_per_s(1, 0);
    let horizon = 120u64;

    let traj = twin.predict(voltage, coolant, horizon);
    println!("forecast over {horizon} steps:");
    for point in traj.iter().step_by(20) {
        println!(
            "  step {:>3}: T = {} K, P = {} kPa",
            point.step,
            point.temperature_k as i64,
            point.pressure.as_kpa()
        );
    }

    let (would_trip, peak_t, peak_p) = twin.predict_command_outcome(
        voltage,
        coolant,
        horizon,
        Pressure::from_kpa(900),
        Temperature::from_kelvin(1600),
    );
    println!(
        "predicted outcome: would_trip = {would_trip}, peak T = {} K, peak P = {} kPa",
        peak_t.as_kelvin(),
        peak_p.as_kpa()
    );
}
