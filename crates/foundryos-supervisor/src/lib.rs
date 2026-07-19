//! Composition root for FoundryOS: wires arbiter + control + safety + twin + IO
//! backends into a running process, and hosts the OPC-UA server.
//!
//! The `v0` supervisor runs entirely in-process against the permanent simulated plant
//! backend, exercising the control → safety → IO arbitration loop. Later phases add
//! the digital twin, feed-forward control, and real/protocol IO backends.

use foundryos_arbiter::{Arbiter, Arbitration, TagMap};
use foundryos_control_core::{Controller, PidController, Setpoint};
use foundryos_safety_core::{Limit, Limits};
use foundryos_sim_plant::{tags as sim_tags, SimPlant};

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

/// The supervisor runtime: owns the plant, arbiter, and controller, and runs the
/// cyclic control loop.
pub struct Supervisor {
    arbiter: Arbiter<SimPlant>,
    controller: PidController,
    setpoint: Setpoint,
    cycles: u64,
}

impl Supervisor {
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
            controller: PidController::new(),
            setpoint,
            cycles: 0,
        }
    }

    /// Current control setpoint.
    pub fn setpoint(&self) -> &Setpoint {
        &self.setpoint
    }

    /// Run one control cycle: read telemetry, run the controller, arbitrate, advance
    /// the plant physics. Returns the arbitration outcome.
    pub fn cycle(&mut self) -> Arbitration {
        let temp = self.arbiter.read_temp().unwrap_or(foundryos_units::Temperature::from_kelvin(0));
        let out = self.controller.step(temp, &self.setpoint);
        let outcome = self.arbiter.apply(&out, &self.setpoint);
        // Advance the simulated plant one step to reflect the new actuator command.
        self.arbiter.backend_mut().tick();
        self.cycles += 1;
        outcome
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
}
