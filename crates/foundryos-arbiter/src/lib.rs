//! Dev/sim-topology arbitration: control proposes → safety evaluates → approved
//! writes reach IO. The only crate depending on both `safety-core` and `control-core`.
//!
//! In production, safety evaluation happens on separate hardware over EtherCAT; this
//! monolith is a development/CI stand-in.

use foundryos_control_core::{ControlOutput, Setpoint};
use foundryos_io_core::{IoBackend, IoError, Sample};
use foundryos_safety_core::{Limits, SafetyMachine};
use foundryos_types::{ProposedCommand, SafetyVerdict, TagId};
use foundryos_units::{Pressure, Temperature, Voltage};

/// Tag mapping the arbiter uses to address the plant. Decoupled from any specific
/// backend so the arbiter works against sim or real IO identically.
#[derive(Debug, Clone, Copy)]
pub struct TagMap {
    pub reactor_temp: TagId,
    pub reactor_pressure: TagId,
    pub cell_voltage: TagId,
    pub coolant_flow: TagId,
}

/// Outcome of one arbitration cycle, for telemetry/visibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arbitration {
    /// Command approved and written to IO.
    Approved,
    /// Command rejected by safety; nothing written.
    Vetoed,
    /// Safety machine is locked/interlocked; command rejected.
    Locked,
}

/// The arbiter: owns the safety machine and applies control commands to an IO backend
/// only after the safety domain clears them.
pub struct Arbiter<B: IoBackend> {
    machine: SafetyMachine,
    backend: B,
    limits: Limits,
    tags: TagMap,
}

impl<B: IoBackend> Arbiter<B> {
    /// Create an arbiter wrapping `backend` with the given safety `limits` and `tags`.
    pub fn new(backend: B, limits: Limits, tags: TagMap) -> Self {
        Self {
            machine: SafetyMachine::new(),
            backend,
            limits,
            tags,
        }
    }

    /// Current safety state (for diagnosis/telemetry).
    pub fn safety_state(&self) -> foundryos_safety_core::SafetyState {
        self.machine.state()
    }

    /// Current valve/actuator lock state.
    pub fn valve_state(&self) -> foundryos_safety_core::ValveState {
        self.machine.valve_state()
    }

    /// Force the safety interlock (e.g. operator E-stop).
    pub fn lock(&mut self) {
        self.machine.lock();
    }

    /// Operator recovery after a trip/lock.
    pub fn manual_reset(&mut self) {
        self.machine.manual_reset();
    }

    pub fn reset(&mut self) {
        self.machine.reset();
    }

    /// Read the latest reactor temperature from the backend.
    pub fn read_temp(&self) -> Result<Temperature, IoError> {
        match self.backend.read(self.tags.reactor_temp)? {
            Sample::Temperature(t) => Ok(t),
            _ => Err(IoError::Transport),
        }
    }

    /// Read the latest reactor pressure from the backend.
    pub fn read_pressure(&self) -> Result<Pressure, IoError> {
        match self.backend.read(self.tags.reactor_pressure)? {
            Sample::Pressure(p) => Ok(p),
            _ => Err(IoError::Transport),
        }
    }

    /// Arbitrate a single control output: propose it, evaluate with safety, and write
    /// the approved values to the backend. Returns what happened.
    pub fn apply(&mut self, out: &ControlOutput, setpoint: &Setpoint) -> Arbitration {
        let proposed = ProposedCommand {
            tag: self.tags.cell_voltage,
            pressure: None,
            temperature: None,
            flow: Some(out.coolant),
            voltage: Some(out.voltage),
        };

        // A locked interlock is a distinct outcome from a veto.
        if matches!(self.machine.state(), foundryos_safety_core::SafetyState::Locked) {
            return Arbitration::Locked;
        }

        let sample_pressure = self.read_pressure().unwrap_or(Pressure::from_pa(0));
        let sample_temp = self.read_temp().unwrap_or(Temperature::from_kelvin(0));
        let live = [
            (self.tags.reactor_pressure, Sample::Pressure(sample_pressure)),
            (self.tags.reactor_temp, Sample::Temperature(sample_temp)),
        ];

        let (verdict, _decision) = self.machine.evaluate(&proposed, &live, &self.limits);

        let _ = setpoint;
        match verdict {
            SafetyVerdict::Reject => Arbitration::Vetoed,
            SafetyVerdict::Approve | SafetyVerdict::ApproveWithLimits(_) => {
                let _ = self
                    .backend
                    .write(self.tags.cell_voltage, Sample::Voltage(out.voltage));
                let _ = self
                    .backend
                    .write(self.tags.coolant_flow, Sample::MassFlow(out.coolant));
                Arbitration::Approved
            }
        }
    }

    /// Build a proposed command from a tagged sample (used by callers that go outside
    /// the `ControlOutput` path).
    pub fn propose_raw(&self, tag: TagId, sample: Sample) -> ProposedCommand {
        let mut p = ProposedCommand {
            tag,
            pressure: None,
            temperature: None,
            flow: None,
            voltage: None,
        };
        match sample {
            Sample::Pressure(v) => p.pressure = Some(v),
            Sample::Temperature(v) => p.temperature = Some(v),
            Sample::MassFlow(v) => p.flow = Some(v),
            Sample::Voltage(v) => p.voltage = Some(v),
        }
        p
    }

    /// Read the currently-applied cell voltage from the backend.
    pub fn read_voltage(&self) -> Voltage {
        match self.backend.read(self.tags.cell_voltage) {
            Ok(Sample::Voltage(v)) => v,
            _ => Voltage::from_milli_volt(0),
        }
    }

    /// Mutable access to the underlying IO backend (for the supervisor to advance the
    /// plant physics step).
    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use foundryos_io_core::IoSink;
    use foundryos_safety_core::{Limit, SafetyState};
    use foundryos_sim_plant::{tags as sim_tags, Fault, SimPlant};
    use foundryos_units::MassFlow;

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
            tag: sim_tags::CELL_VOLTAGE,
            min_pressure: Pressure::from_kpa(0),
            max_pressure: Pressure::from_kpa(2000),
            min_temp: Temperature::from_kelvin(0),
            max_temp: Temperature::from_kelvin(2000),
        })
        .unwrap();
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

    #[test]
    fn veto_blocks_write_to_plant() {
        let mut plant = SimPlant::new();
        plant.set_fault(Fault::RunawayHeating, true);
        plant.write(sim_tags::CELL_VOLTAGE, Sample::Voltage(Voltage::from_milli_volt(5000))).unwrap();
        for _ in 0..400 {
            plant.tick();
        }
        let hot = plant.reactor_state().pressure_pa;
        assert!(hot > 900_000.0, "plant should be overpressured, got {} Pa", hot);

        let mut arb = Arbiter::new(plant, limits(), tag_map());
        let out = ControlOutput {
            voltage: Voltage::from_milli_volt(3000),
            coolant: MassFlow::from_kg_per_s(1, 0),
        };
        let result = arb.apply(&out, &Setpoint::default());
        assert_eq!(result, Arbitration::Vetoed);
        assert!(matches!(arb.safety_state(), SafetyState::Tripped(_)));

        let applied = arb.read_voltage();
        assert_ne!(applied, Voltage::from_milli_volt(3000));
    }

    #[test]
    fn normal_cycle_approves_and_writes() {
        let plant = SimPlant::new();
        let mut arb = Arbiter::new(plant, limits(), tag_map());
        let out = ControlOutput {
            voltage: Voltage::from_milli_volt(3000),
            coolant: MassFlow::from_kg_per_s(1, 0),
        };
        let result = arb.apply(&out, &Setpoint::default());
        assert_eq!(result, Arbitration::Approved);
        assert_eq!(arb.read_voltage(), Voltage::from_milli_volt(3000));
    }
}
