//! Control-domain vocabulary, command/telemetry types, and the loop scheduler trait.
//!
//! Intentionally has **no** dependency on `foundryos-safety-core` — the Safety Domain
//! never depends on Control, and Control must not reach back into Safety internals.
//! The only bridge is `foundryos-arbiter`.

use foundryos_io_core::Sample;
use foundryos_types::{ProposedCommand, TagId};
use foundryos_units::{MassFlow, Temperature, Voltage};

/// A control setpoint: the quantity to regulate and its target. Currently the
/// controller regulates reactor temperature via cell voltage and coolant flow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setpoint {
    /// Target melt temperature.
    pub target_temp: Temperature,
    /// Nominal coolant flow to hold when not actively trimming.
    pub nominal_coolant: MassFlow,
}

impl Default for Setpoint {
    fn default() -> Self {
        Self {
            target_temp: Temperature::from_kelvin(1200),
            nominal_coolant: MassFlow::from_kg_per_s(1, 0),
        }
    }
}

/// Output of a control step: the command the controller wants to propose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlOutput {
    pub voltage: Voltage,
    pub coolant: MassFlow,
}

/// A feedback controller that proposes actuator commands toward a [`Setpoint`].
pub trait Controller {
    /// Given the current measured temperature and the setpoint, produce the command
    /// to propose (subject to safety arbitration).
    fn step(&mut self, measured_temp: Temperature, setpoint: &Setpoint) -> ControlOutput;
}

/// A placeholder PID controller for reactor temperature. It modulates cell voltage to
/// close the temperature error and trims coolant flow around the nominal.
///
/// This is the Phase 2 stand-in; Phase 3's feed-forward controller augments/replaces
/// it using digital-twin forecasts.
pub struct PidController {
    kp: f64,
    ki: f64,
    kd: f64,
    integral: f64,
    prev_error: f64,
    min_v: Voltage,
    max_v: Voltage,
}

impl PidController {
    /// Default gains tuned for the default reactor model.
    pub fn new() -> Self {
        Self {
            kp: 2.5,
            ki: 0.4,
            kd: 0.5,
            integral: 0.0,
            prev_error: 0.0,
            min_v: Voltage::from_milli_volt(0),
            max_v: Voltage::from_milli_volt(6000),
        }
    }

    fn clamp_v(&self, v: f64) -> Voltage {
        let mv = (v * 1000.0).clamp(self.min_v.as_milli_volt() as f64, self.max_v.as_milli_volt() as f64);
        Voltage::from_milli_volt(mv as i64)
    }
}

impl Default for PidController {
    fn default() -> Self {
        Self::new()
    }
}

impl Controller for PidController {
    fn step(&mut self, measured_temp: Temperature, setpoint: &Setpoint) -> ControlOutput {
        let error = (setpoint.target_temp.as_kelvin() as f64) - (measured_temp.as_kelvin() as f64);
        self.integral += error;
        self.integral = self.integral.clamp(-2000.0, 2000.0);
        let derivative = error - self.prev_error;
        self.prev_error = error;

        // Map temperature error (K) to a cell voltage (V) via PID. Positive error
        // (too cold) -> more voltage -> more heat.
        let v = self.kp * error + self.ki * self.integral + self.kd * derivative;
        let voltage = self.clamp_v(3.0 + v / 200.0);
        ControlOutput {
            voltage,
            coolant: setpoint.nominal_coolant,
        }
    }
}

/// A single control-loop scheduler tick. Implemented by the supervisor (and tests) to
/// drive the controller at a fixed rate.
pub trait LoopScheduler {
    /// Advance one control cycle: read telemetry, run the controller, and return the
    /// proposed command for the arbiter to evaluate. `read_temp` yields the latest
    /// measured reactor temperature.
    fn cycle(
        &mut self,
        read_temp: Temperature,
        setpoint: &Setpoint,
    ) -> ProposedCommand;
}

/// Build a [`ProposedCommand`] from a [`ControlOutput`] for the reactor tags.
pub fn command_from_output(out: &ControlOutput) -> ProposedCommand {
    ProposedCommand {
        tag: TagId(3), // CELL_VOLTAGE; twin/arbiter may also consider coolant (tag 4)
        pressure: None,
        temperature: None,
        flow: Some(out.coolant),
        voltage: Some(out.voltage),
    }
}

/// Convert a plant [`Sample`] into a reactor temperature if it carries one.
pub fn sample_as_temp(s: &Sample) -> Option<Temperature> {
    match s {
        Sample::Temperature(t) => Some(*t),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_drives_toward_setpoint() {
        let mut c = PidController::new();
        let sp = Setpoint::default();
        // Start cold; controller should command meaningful (non-zero) voltage.
        let out = c.step(Temperature::from_kelvin(900), &sp);
        assert!(out.voltage.as_milli_volt() > 0);
        // At/above setpoint, voltage should be near the nominal 3.0 V floor.
        let out2 = c.step(Temperature::from_kelvin(1250), &sp);
        assert!(out2.voltage.as_milli_volt() <= 3000 + 500);
    }

    #[test]
    fn command_carries_voltage_and_flow() {
        let out = ControlOutput {
            voltage: Voltage::from_milli_volt(3500),
            coolant: MassFlow::from_kg_per_s(1, 0),
        };
        let cmd = command_from_output(&out);
        assert_eq!(cmd.voltage, Some(Voltage::from_milli_volt(3500)));
        assert_eq!(cmd.flow, Some(MassFlow::from_kg_per_s(1, 0)));
    }
}
