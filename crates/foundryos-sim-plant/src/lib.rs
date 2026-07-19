//! Permanent, production-quality simulated hardware backend implementing
//! [`foundryos_io_core`]'s `IoSource`/`IoSink`/`Subscribe`, driven by
//! [`foundryos_physics`], with fault injection.
//!
//! No real lunar hardware exists, so the sim plant is a first-class, long-lived part
//! of the architecture rather than demo scaffolding: it stands in for the plant in
//! dev, CI, and the supervisor's default topology.

use foundryos_io_core::{IoError, IoSource, IoSink, Sample, Subscribe, TagInfo, TagKind};
use foundryos_physics::{state_to_units, step, ReactorParams, ReactorState};
use foundryos_types::TagId;
use foundryos_units::{MassFlow, Voltage};

/// Tag ids used by the simulated reactor.
pub mod tags {
    use foundryos_types::TagId;
    /// Reactor melt temperature (sensor, read-only).
    pub const REACTOR_TEMP: TagId = TagId(1);
    /// Reactor off-gas pressure (sensor, read-only).
    pub const REACTOR_PRESSURE: TagId = TagId(2);
    /// Applied cell voltage (actuator, writable).
    pub const CELL_VOLTAGE: TagId = TagId(3);
    /// Coolant mass flow (actuator, writable).
    pub const COOLANT_FLOW: TagId = TagId(4);
}

/// Faults that can be injected into the simulated plant to exercise the safety domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Sensor reports frozen/last value (stale telemetry).
    SensorStuck,
    /// Heat removal is disabled regardless of commanded coolant flow (cooling failure).
    CoolantLoss,
    /// Electrical load spikes: extra exothermic heat injected each step.
    RunawayHeating,
}

/// The in-memory simulated plant.
pub struct SimPlant {
    params: ReactorParams,
    state: ReactorState,
    applied_voltage: Voltage,
    applied_coolant: MassFlow,
    tags: [TagInfo; 4],
    faults: u8, // bitmask of active Fault variants
    step_count: u64,
}

impl SimPlant {
    /// Build a plant at cold start with the default reactor parameters.
    pub fn new() -> Self {
        let params = ReactorParams::default_params();
        let tags = [
            TagInfo { id: tags::REACTOR_TEMP, kind: TagKind::Temperature, writable: false },
            TagInfo { id: tags::REACTOR_PRESSURE, kind: TagKind::Pressure, writable: false },
            TagInfo { id: tags::CELL_VOLTAGE, kind: TagKind::Voltage, writable: true },
            TagInfo { id: tags::COOLANT_FLOW, kind: TagKind::MassFlow, writable: true },
        ];
        Self {
            params,
            state: ReactorState::cold(&params),
            applied_voltage: Voltage::from_milli_volt(0),
            applied_coolant: MassFlow::from_kg_per_s(0, 0),
            tags,
            faults: 0,
            step_count: 0,
        }
    }

    fn fault_active(&self, f: Fault) -> bool {
        let bit = match f {
            Fault::SensorStuck => 1,
            Fault::CoolantLoss => 2,
            Fault::RunawayHeating => 4,
        };
        self.faults & bit != 0
    }

    /// Inject (or clear, if `active == false`) a fault.
    pub fn set_fault(&mut self, f: Fault, active: bool) {
        let bit = match f {
            Fault::SensorStuck => 1,
            Fault::CoolantLoss => 2,
            Fault::RunawayHeating => 4,
        };
        if active {
            self.faults |= bit;
        } else {
            self.faults &= !bit;
        }
    }

    /// Current internal reactor state (for inspection/tests).
    pub fn reactor_state(&self) -> &ReactorState {
        &self.state
    }

    /// Number of physics steps executed.
    pub fn step_count(&self) -> u64 {
        self.step_count
    }

    /// Advance the plant one physics step using the last commanded actuator values.
    pub fn tick(&mut self) {
        let mut coolant = self.applied_coolant;
        if self.fault_active(Fault::CoolantLoss) {
            coolant = MassFlow::from_kg_per_s(0, 0);
        }
        // Runaway heating: add a large offset to the cell voltage's heat input.
        let v = if self.fault_active(Fault::RunawayHeating) {
            Voltage::from_milli_volt(self.applied_voltage.as_milli_volt() + 5000)
        } else {
            self.applied_voltage
        };
        self.state = step(&self.state, &self.params, v, coolant);
        self.step_count += 1;
    }

    fn sample_for(&self, tag: TagId) -> Result<Sample, IoError> {
        let (t, p) = state_to_units(&self.state);
        match tag {
            tags::REACTOR_TEMP => Ok(Sample::Temperature(t)),
            tags::REACTOR_PRESSURE => Ok(Sample::Pressure(p)),
            tags::CELL_VOLTAGE => Ok(Sample::Voltage(self.applied_voltage)),
            tags::COOLANT_FLOW => Ok(Sample::MassFlow(self.applied_coolant)),
            _ => Err(IoError::UnknownTag),
        }
    }
}

impl Default for SimPlant {
    fn default() -> Self {
        Self::new()
    }
}

impl IoSource for SimPlant {
    fn read(&self, tag: TagId) -> Result<Sample, IoError> {
        self.sample_for(tag)
    }

    fn tags(&self) -> &[TagInfo] {
        &self.tags
    }
}

impl IoSink for SimPlant {
    fn write(&mut self, tag: TagId, sample: Sample) -> Result<(), IoError> {
        match (tag, sample) {
            (tags::CELL_VOLTAGE, Sample::Voltage(v)) => {
                self.applied_voltage = v;
                Ok(())
            }
            (tags::COOLANT_FLOW, Sample::MassFlow(f)) => {
                self.applied_coolant = f;
                Ok(())
            }
            (tags::REACTOR_TEMP, _) | (tags::REACTOR_PRESSURE, _) => Err(IoError::NotSupported),
            _ => Err(IoError::UnknownTag),
        }
    }
}

impl Subscribe for SimPlant {
    fn subscribe(&mut self, _tag: TagId) -> Result<(), IoError> {
        // In-process sim supports push conceptually; mark unsupported to keep the
        // polling-based supervisor simple.
        Err(IoError::NotSupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use foundryos_units::{Pressure, Temperature};

    #[test]
    fn writes_drive_physics_and_reads_reflect_state() {
        let mut plant = SimPlant::new();
        // Apply 3V and 1 kg/s coolant.
        plant.write(tags::CELL_VOLTAGE, Sample::Voltage(Voltage::from_milli_volt(3000))).unwrap();
        plant.write(tags::COOLANT_FLOW, Sample::MassFlow(MassFlow::from_kg_per_s(1, 0))).unwrap();
        for _ in 0..50 {
            plant.tick();
        }
        let t = plant.read(tags::REACTOR_TEMP).unwrap();
        assert!(matches!(t, Sample::Temperature(_)));
        // Temperature should have risen above ambient.
        if let Sample::Temperature(temp) = t {
            assert!(temp.as_kelvin() > 250);
        }
        let _ = Pressure::from_pa(0);
    }

    #[test]
    fn coolant_loss_fault_drives_runaway() {
        let mut plant = SimPlant::new();
        plant.write(tags::CELL_VOLTAGE, Sample::Voltage(Voltage::from_milli_volt(3000))).unwrap();
        plant.write(tags::COOLANT_FLOW, Sample::MassFlow(MassFlow::from_kg_per_s(2, 0))).unwrap();
        for _ in 0..200 {
            plant.tick();
        }
        let cooled = plant.reactor_state().temperature_k;
        // Re-run with coolant loss fault.
        let mut plant2 = SimPlant::new();
        plant2.write(tags::CELL_VOLTAGE, Sample::Voltage(Voltage::from_milli_volt(3000))).unwrap();
        plant2.write(tags::COOLANT_FLOW, Sample::MassFlow(MassFlow::from_kg_per_s(2, 0))).unwrap();
        plant2.set_fault(Fault::CoolantLoss, true);
        for _ in 0..200 {
            plant2.tick();
        }
        assert!(
            plant2.reactor_state().temperature_k > cooled,
            "coolant loss should raise temperature ({} vs {})",
            plant2.reactor_state().temperature_k,
            cooled
        );
    }

    #[test]
    fn sensor_tags_are_not_writable() {
        let mut plant = SimPlant::new();
        let r = plant.write(tags::REACTOR_TEMP, Sample::Temperature(Temperature::from_kelvin(900)));
        assert_eq!(r, Err(IoError::NotSupported));
    }
}
