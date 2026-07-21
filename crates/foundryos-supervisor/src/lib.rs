//! Composition root for FoundryOS: wires arbiter + control + safety + twin + IO
//! backends into a running process, and hosts the OPC-UA server.
//!
//! The `v0`/`v1` supervisor runs entirely in-process against the permanent simulated
//! plant backend, exercising the control → safety → IO arbitration loop with a
//! digital-twin-driven feed-forward controller.

use foundryos_arbiter::{Arbiter, Arbitration, TagMap};
use foundryos_config::PlantConfig;
use foundryos_control_core::Setpoint;
use foundryos_control_feedforward::FeedForwardController;
use foundryos_safety_core::{Limit, Limits, SafetyState};
use foundryos_sim_plant::{tags as sim_tags, SimPlant};

pub mod opcua_host;
pub use opcua_host::OpcuaHost;

#[cfg(feature = "real-io")]
mod ethercat_backend;
#[cfg(feature = "real-io")]
pub use ethercat_backend::EthercatBackend;

/// Default safety limits for the simulated reactor: bound the off-gas pressure and
/// the commanded cell voltage.
pub fn default_limits() -> Limits {
    let mut l = Limits::new();
    l.add(Limit {
        tag: sim_tags::REACTOR_PRESSURE,
        min_pressure: foundryos_units::Pressure::from_kpa(0),
        max_pressure: foundryos_units::Pressure::from_kpa(900),
        min_temp: foundryos_units::Temperature::from_kelvin(0),
        max_temp: foundryos_units::Temperature::from_kelvin(2000),
    })
    .unwrap();
    l.add(Limit {
        tag: sim_tags::CELL_VOLTAGE,
        min_pressure: foundryos_units::Pressure::from_kpa(0),
        max_pressure: foundryos_units::Pressure::from_kpa(2000),
        min_temp: foundryos_units::Temperature::from_kelvin(0),
        max_temp: foundryos_units::Temperature::from_kelvin(2000),
    })
    .unwrap();
    l
}

/// The supervisor runtime: owns the plant, arbiter, and feed-forward controller, and
/// runs the cyclic control loop with a continuously-updated digital twin.
pub struct Supervisor {
    arbiter: Arbiter<SimPlant>,
    controller: FeedForwardController,
    setpoint: Setpoint,
    cycles: u64,
    last_voltage: foundryos_units::Voltage,
    last_coolant: foundryos_units::MassFlow,
    opcua: OpcuaHost,
}

impl Supervisor {
    /// Construct a supervisor from a TOML configuration file.
    ///
    /// Reads the config, builds limits/setpoint, and wires up the arbiter
    /// with the simulated plant backend.
    pub fn from_config(config: &PlantConfig) -> Self {
        let limits = config.limits();
        let setpoint = config.setpoint();
        let plant = SimPlant::new();
        let arbiter = Arbiter::new(
            plant,
            limits,
            TagMap {
                reactor_temp: sim_tags::REACTOR_TEMP,
                reactor_pressure: sim_tags::REACTOR_PRESSURE,
                cell_voltage: sim_tags::CELL_VOLTAGE,
                coolant_flow: sim_tags::COOLANT_FLOW,
            },
        );
        Self {
            arbiter,
            controller: FeedForwardController::new(),
            setpoint,
            cycles: 0,
            last_voltage: foundryos_units::Voltage::from_milli_volt(0),
            last_coolant: foundryos_units::MassFlow::from_kg_per_s(0, 0),
            opcua: OpcuaHost::new(),
        }
    }

    /// Construct a supervisor driving the simulated plant toward `setpoint`.
    pub fn new(setpoint: Setpoint) -> Self {
        let plant = SimPlant::new();
        let arbiter = Arbiter::new(
            plant,
            default_limits(),
            TagMap {
                reactor_temp: sim_tags::REACTOR_TEMP,
                reactor_pressure: sim_tags::REACTOR_PRESSURE,
                cell_voltage: sim_tags::CELL_VOLTAGE,
                coolant_flow: sim_tags::COOLANT_FLOW,
            },
        );
        Self {
            arbiter,
            controller: FeedForwardController::new(),
            setpoint,
            cycles: 0,
            last_voltage: foundryos_units::Voltage::from_milli_volt(0),
            last_coolant: foundryos_units::MassFlow::from_kg_per_s(0, 0),
            opcua: OpcuaHost::new(),
        }
    }

    /// Current control setpoint.
    pub fn setpoint(&self) -> &Setpoint {
        &self.setpoint
    }

    /// Run one control cycle: read telemetry, run the feed-forward controller (which
    /// updates its twin), arbitrate, advance the plant physics. Returns the outcome.
    pub fn cycle(&mut self) -> Arbitration {
        let temp = self.arbiter.read_temp().unwrap_or(foundryos_units::Temperature::from_kelvin(0));
        let out = self.controller.control(temp, &self.setpoint);
        // Keep the controller's twin tracking reality.
        self.controller.observe(out.voltage, out.coolant);
        let outcome = self.arbiter.apply(&out, &self.setpoint);
        self.last_voltage = out.voltage;
        self.last_coolant = out.coolant;
        // Advance the simulated plant one step to reflect the new actuator command.
        self.arbiter.backend_mut().tick();
        self.cycles += 1;

        // Mirror telemetry into the OPC-UA address space for external HMI.
        let (t, p) = self.read_telemetry_words();
        self.opcua.publish(t, p, out.voltage.as_milli_volt() as u16, safety_state_code(self.safety_state()));
        outcome
    }

    /// Read current reactor temp/pressure as raw u16 PDO words.
    fn read_telemetry_words(&self) -> (u16, u16) {
        let t = self
            .arbiter
            .read_temp()
            .map(|v| (v.as_kelvin().clamp(0, 0xffff)) as u16)
            .unwrap_or(0);
        let p = self
            .arbiter
            .read_pressure()
            .map(|v| (v.as_pa() / 100).clamp(0, 0xffff) as u16)
            .unwrap_or(0);
        (t, p)
    }

    /// Borrow the OPC-UA host (for the network endpoint to serve).
    pub fn opcua_host(&self) -> &OpcuaHost {
        &self.opcua
    }

    /// Run `n` cycles.
    pub fn run(&mut self, n: u64) -> u64 {
        let mut approved = 0u64;
        for _ in 0..n {
            if let Arbitration::Approved = self.cycle() {
                approved += 1;
            }
        }
        approved
    }

    /// Number of cycles executed.
    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    /// Inject a fault into the underlying plant (for scenario tests).
    pub fn inject_fault(&mut self, fault: foundryos_sim_plant::Fault, active: bool) {
        self.arbiter.backend_mut().set_fault(fault, active);
    }

    /// Current safety state.
    pub fn safety_state(&self) -> foundryos_safety_core::SafetyState {
        self.arbiter.safety_state()
    }

    /// Force the safety interlock (operator E-stop equivalent).
    pub fn arbiter_lock(&mut self) {
        self.arbiter.lock();
    }

    /// Operator recovery after a trip/lock.
    pub fn arbiter_manual_reset(&mut self) {
        self.arbiter.manual_reset();
    }

    /// Complete the reset back to Nominal.
    pub fn arbiter_reset(&mut self) {
        self.arbiter.reset();
    }

    /// Resync the controller twin to the live plant state (e.g. after recovery).
    pub fn resync_twin(&mut self) {
        let state = *self.arbiter.backend_mut().reactor_state();
        self.controller.resync(state);
    }

    /// Last applied actuator values (for telemetry/logging).
    pub fn last_command(&self) -> (foundryos_units::Voltage, foundryos_units::MassFlow) {
        (self.last_voltage, self.last_coolant)
    }
}

/// Map a safety state to a stable u16 code for telemetry/HMI.
pub fn safety_state_code(s: SafetyState) -> u16 {
    match s {
        SafetyState::Nominal => 0,
        SafetyState::Warning => 1,
        SafetyState::Tripped(_) => 2,
        SafetyState::Locked => 3,
        SafetyState::ManualReset => 4,
    }
}
