//! `foundryos-supervisor` entry point (v0).
//!
//! Runs the in-process supervisor against the permanent simulated plant backend for a
//! fixed number of control cycles and reports the outcome. This is the first fully
//! runnable, testable milestone.
//!
//! Usage:
//!   cargo run -p foundryos-supervisor                         # use defaults
//!   cargo run -p foundryos-supervisor -- path/to/plant.toml   # load config file

use foundryos_control_core::Setpoint;
use foundryos_supervisor::Supervisor;

fn main() {
    // Initialize structured logging. Use RUST_LOG env var to control verbosity,
    // e.g. `RUST_LOG=info` or `RUST_LOG=foundryos_supervisor=debug`.
    tracing_subscriber::fmt()
        .with_target(false)
        .with_ansi(true)
        .init();

    // Load config from CLI arg or use defaults.
    let mut sup = match std::env::args().nth(1) {
        Some(path) => {
            tracing::info!(path = %path, "loading plant configuration");
            match std::fs::read_to_string(&path) {
                Ok(toml) => match foundryos_config::PlantConfig::from_toml(&toml) {
                    Ok(config) => {
                        tracing::info!(
                            tags = config.tags.len(),
                            limits = config.limits().len(),
                            "config loaded"
                        );
                        Supervisor::from_config(&config)
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "failed to parse config");
                        std::process::exit(1);
                    }
                },
                Err(e) => {
                    tracing::error!(error = %e, path = %path, "failed to read config file");
                    std::process::exit(1);
                }
            }
        }
        None => {
            tracing::info!("no config file specified, using defaults");
            Supervisor::new(Setpoint::default())
        }
    };

    const CYCLES: u64 = 1_000;
    tracing::info!(cycles = CYCLES, "starting supervisor run");

    let approved = sup.run(CYCLES);

    tracing::info!(
        cycles = CYCLES,
        approved,
        vetoed = CYCLES - approved,
        "supervisor run complete"
    );
    tracing::info!(safety_state = ?sup.safety_state(), "final safety state");

    // Demonstrate the OPC-UA address-space mirror for an external HMI.
    let host = sup.opcua_host();
    tracing::debug!(
        temp = ?host.read(foundryos_supervisor::opcua_host::nodes::REACTOR_TEMP),
        pressure = ?host.read(foundryos_supervisor::opcua_host::nodes::REACTOR_PRESSURE),
        voltage = ?host.read(foundryos_supervisor::opcua_host::nodes::CELL_VOLTAGE),
        safety = ?host.read(foundryos_supervisor::opcua_host::nodes::SAFETY_STATE),
        "opcua address space"
    );

    if approved == 0 {
        tracing::error!("no commands were approved; check plant/safety wiring");
        std::process::exit(1);
    }
}
