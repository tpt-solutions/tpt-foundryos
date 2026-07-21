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

// ---------------------------------------------------------------------------
// Multi-loop / multi-device support
// ---------------------------------------------------------------------------

/// Identifier for a distinct control loop / physical device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceId(pub u32);

/// Per-device setpoint: the target value and nominal actuator output for one
/// control loop. Generalizes [`Setpoint`] to support arbitrary device types.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceSetpoint {
    /// The device this setpoint applies to.
    pub device: DeviceId,
    /// Target value for the controlled variable (e.g. temperature in K).
    pub target: f64,
    /// Nominal actuator output when not actively trimming.
    pub nominal_output: f64,
}

/// Per-device control output: the proposed actuator values for one control loop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceControlOutput {
    /// The device this output targets.
    pub device: DeviceId,
    /// Primary actuator value (e.g. voltage in mV).
    pub primary: f64,
    /// Secondary actuator value (e.g. coolant flow in micro-kg/s).
    pub secondary: f64,
}

/// Configuration for a single control loop: which tags it reads/writes and
/// how to map [`DeviceControlOutput`] back to [`ProposedCommand`] values.
#[derive(Debug, Clone)]
pub struct LoopConfig {
    /// Unique identifier for this loop.
    pub device: DeviceId,
    /// Tag ID for the primary sensor (e.g. temperature).
    pub sensor_tag: TagId,
    /// Tag ID for the primary actuator (e.g. voltage).
    pub actuator_tag: TagId,
    /// Tag ID for the secondary actuator (e.g. coolant flow), if any.
    pub secondary_tag: Option<TagId>,
    /// The setpoint for this loop.
    pub setpoint: DeviceSetpoint,
}

impl LoopConfig {
    /// Build a [`ProposedCommand`] from a [`DeviceControlOutput`] using this
    /// loop's tag mapping.
    pub fn output_to_command(&self, out: &DeviceControlOutput) -> ProposedCommand {
        ProposedCommand {
            tag: self.actuator_tag,
            pressure: None,
            temperature: None,
            flow: self.secondary_tag.map(|_| {
                foundryos_units::MassFlow::from_micro_kg_per_s(out.secondary as i64)
            }),
            voltage: Some(foundryos_units::Voltage::from_milli_volt(out.primary as i64)),
        }
    }

    /// Build a [`ProposedCommand`] from a single-loop [`ControlOutput`] using
    /// this loop's tag mapping. For backward compatibility with the existing
    /// single-reactor controller.
    pub fn control_output_to_command(&self, out: &ControlOutput) -> ProposedCommand {
        ProposedCommand {
            tag: self.actuator_tag,
            pressure: None,
            temperature: None,
            flow: Some(out.coolant),
            voltage: Some(out.voltage),
        }
    }
}

/// A generic per-device controller trait. Each device type (reactor, pump, etc.)
/// implements this with its own sensor reading and output type.
pub trait DeviceController {
    /// Run one control step for this device. Returns the proposed actuator values.
    fn step(&mut self, measured: f64, setpoint: &DeviceSetpoint) -> DeviceControlOutput;
}

/// A simple PID controller that works with any f64-valued control loop.
pub struct GenericPidController {
    kp: f64,
    ki: f64,
    kd: f64,
    integral: f64,
    prev_error: f64,
    min_output: f64,
    max_output: f64,
}

impl GenericPidController {
    pub fn new(kp: f64, ki: f64, kd: f64, min_output: f64, max_output: f64) -> Self {
        Self {
            kp,
            ki,
            kd,
            integral: 0.0,
            prev_error: 0.0,
            min_output,
            max_output,
        }
    }

    pub fn with_gains(kp: f64, ki: f64, kd: f64) -> Self {
        Self::new(kp, ki, kd, 0.0, 6000.0)
    }
}

impl Default for GenericPidController {
    fn default() -> Self {
        Self::with_gains(2.5, 0.4, 0.5)
    }
}

impl DeviceController for GenericPidController {
    fn step(&mut self, measured: f64, setpoint: &DeviceSetpoint) -> DeviceControlOutput {
        let error = setpoint.target - measured;
        self.integral += error;
        self.integral = self.integral.clamp(-2000.0, 2000.0);
        let derivative = error - self.prev_error;
        self.prev_error = error;

        let output = self.kp * error + self.ki * self.integral + self.kd * derivative;
        let clamped = output.clamp(self.min_output, self.max_output);

        DeviceControlOutput {
            device: setpoint.device,
            primary: clamped,
            secondary: setpoint.nominal_output,
        }
    }
}

/// A multi-loop supervisor that manages N independent control loops. Each loop
/// has its own sensor tag, actuator tags, controller, and setpoint. The
/// supervisor runs one step of each loop per cycle and collects the resulting
/// [`ProposedCommand`] values for the arbiter.
pub struct LoopSupervisor {
    loops: [Option<LoopEntry>; MAX_LOOPS],
    len: usize,
}

const MAX_LOOPS: usize = 8;

struct LoopEntry {
    config: LoopConfig,
    controller: GenericPidController,
}

impl LoopSupervisor {
    pub fn new() -> Self {
        Self {
            loops: Default::default(),
            len: 0,
        }
    }

    /// Register a new control loop. Returns `Err` if at capacity.
    pub fn add_loop(
        &mut self,
        config: LoopConfig,
        controller: GenericPidController,
    ) -> Result<(), &'static str> {
        if self.len >= MAX_LOOPS {
            return Err("max loops reached");
        }
        self.loops[self.len] = Some(LoopEntry { config, controller });
        self.len += 1;
        Ok(())
    }

    /// Number of registered loops.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Run one step of all registered loops. For each loop, calls the
    /// controller with the provided sensor reading and collects the resulting
    /// [`ProposedCommand`]. Returns the commands in loop registration order.
    ///
    /// `sensor_readings` maps `TagId` → measured f64 value. Loops whose
    /// sensor tag is not present in the map skip that cycle.
    pub fn step_all(
        &mut self,
        sensor_readings: &[(TagId, f64)],
    ) -> [Option<ProposedCommand>; MAX_LOOPS] {
        let mut commands: [Option<ProposedCommand>; MAX_LOOPS] = Default::default();
        let readings_map: std::collections::HashMap<TagId, f64> =
            sensor_readings.iter().copied().collect();

        for i in 0..self.len {
            let entry = self.loops[i].as_mut().unwrap();
            if let Some(&value) = readings_map.get(&entry.config.sensor_tag) {
                let out = entry.controller.step(value, &entry.config.setpoint);
                commands[i] = Some(entry.config.output_to_command(&out));
            }
        }
        commands
    }

    /// Get the config for loop at index `i`.
    pub fn loop_config(&self, i: usize) -> &LoopConfig {
        &self.loops[i].as_ref().unwrap().config
    }
}

impl Default for LoopSupervisor {
    fn default() -> Self {
        Self::new()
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

    #[test]
    fn generic_pid_drives_toward_target() {
        let mut c = GenericPidController::with_gains(2.5, 0.4, 0.5);
        let sp = DeviceSetpoint {
            device: DeviceId(1),
            target: 1200.0,
            nominal_output: 1_000_000.0,
        };
        // Cold: should command positive output.
        let out = c.step(900.0, &sp);
        assert!(out.primary > 0.0);
        // At target: output should be near zero.
        let out2 = c.step(1200.0, &sp);
        assert!(out2.primary.abs() < 50.0);
    }

    #[test]
    fn loop_config_output_to_command() {
        let config = LoopConfig {
            device: DeviceId(1),
            sensor_tag: TagId(1),
            actuator_tag: TagId(3),
            secondary_tag: Some(TagId(4)),
            setpoint: DeviceSetpoint {
                device: DeviceId(1),
                target: 1200.0,
                nominal_output: 1_000_000.0,
            },
        };
        let out = DeviceControlOutput {
            device: DeviceId(1),
            primary: 3500.0,
            secondary: 1_000_000.0,
        };
        let cmd = config.output_to_command(&out);
        assert_eq!(cmd.tag, TagId(3));
        assert!(cmd.voltage.is_some());
        assert!(cmd.flow.is_some());
    }

    #[test]
    fn loop_supervisor_runs_multiple_loops() {
        let mut sup = LoopSupervisor::new();
        assert!(sup.is_empty());

        // Loop 1: temperature → voltage
        let config1 = LoopConfig {
            device: DeviceId(1),
            sensor_tag: TagId(1),
            actuator_tag: TagId(3),
            secondary_tag: Some(TagId(4)),
            setpoint: DeviceSetpoint {
                device: DeviceId(1),
                target: 1200.0,
                nominal_output: 1_000_000.0,
            },
        };
        sup.add_loop(config1, GenericPidController::with_gains(2.5, 0.4, 0.5))
            .unwrap();

        // Loop 2: pressure → voltage (different device)
        let config2 = LoopConfig {
            device: DeviceId(2),
            sensor_tag: TagId(2),
            actuator_tag: TagId(5),
            secondary_tag: None,
            setpoint: DeviceSetpoint {
                device: DeviceId(2),
                target: 500.0,
                nominal_output: 0.0,
            },
        };
        sup.add_loop(config2, GenericPidController::with_gains(1.0, 0.1, 0.05))
            .unwrap();

        assert_eq!(sup.len(), 2);

        // Provide sensor readings for both loops.
        let readings = vec![(TagId(1), 900.0), (TagId(2), 400.0)];
        let cmds = sup.step_all(&readings);

        // Both loops should produce commands.
        assert!(cmds[0].is_some());
        assert!(cmds[1].is_some());

        let cmd1 = cmds[0].unwrap();
        assert_eq!(cmd1.tag, TagId(3)); // loop 1's actuator
        assert!(cmd1.voltage.unwrap().as_milli_volt() > 0);

        let cmd2 = cmds[1].unwrap();
        assert_eq!(cmd2.tag, TagId(5)); // loop 2's actuator
    }

    #[test]
    fn loop_supervisor_skips_missing_sensors() {
        let mut sup = LoopSupervisor::new();
        let config = LoopConfig {
            device: DeviceId(1),
            sensor_tag: TagId(1),
            actuator_tag: TagId(3),
            secondary_tag: None,
            setpoint: DeviceSetpoint {
                device: DeviceId(1),
                target: 1200.0,
                nominal_output: 0.0,
            },
        };
        sup.add_loop(config, GenericPidController::default())
            .unwrap();

        // No readings provided — loop should be skipped.
        let cmds = sup.step_all(&[]);
        assert!(cmds[0].is_none());
    }
}
