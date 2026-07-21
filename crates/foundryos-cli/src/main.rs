//! `foundryos-cli` — operator interface for the FoundryOS supervisor.
//!
//! Provides commands to run the supervisor, stream telemetry, inspect safety
//! state, and issue manual-reset commands.

use clap::{Parser, Subcommand};
use foundryos_config::PlantConfig;

#[derive(Parser)]
#[command(
    name = "foundryos",
    version,
    about = "Operator CLI for FoundryOS — lunar ISRU plant control",
    long_about = None
)]
struct Cli {
    /// Path to a plant.toml configuration file. If omitted, uses defaults.
    #[arg(global = true, short, long)]
    config: Option<String>,

    /// Enable verbose logging. Repeat for more verbosity (-v, -vv, -vvv).
    #[arg(global = true, short, long, action = clap::ArgAction::Count)]
    verbose: u8,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run the supervisor for a fixed number of cycles.
    Run {
        /// Number of control cycles to execute.
        #[arg(short, long, default_value_t = 1000)]
        cycles: u64,
    },

    /// Show the current plant configuration.
    Config,

    /// Validate a plant.toml file without running.
    Validate,
}

fn main() {
    let cli = Cli::parse();

    // Initialize logging based on verbosity level.
    let level = match cli.verbose {
        0 => "info",
        1 => "debug",
        _ => "trace",
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(level)),
        )
        .with_target(false)
        .with_ansi(true)
        .init();

    // Load config.
    let config = match &cli.config {
        Some(path) => {
            let toml = std::fs::read_to_string(path).unwrap_or_else(|e| {
                tracing::error!(error = %e, path = %path, "failed to read config");
                std::process::exit(1);
            });
            PlantConfig::from_toml(&toml).unwrap_or_else(|e| {
                tracing::error!(error = %e, "failed to parse config");
                std::process::exit(1);
            })
        }
        None => {
            // No config file — use a sensible default.
            tracing::info!("no config file specified, using built-in defaults");
            PlantConfig::from_toml("").unwrap()
        }
    };

    match cli.command {
        Commands::Run { cycles } => {
            tracing::info!(
                config = cli.config.as_deref().unwrap_or("(defaults)"),
                cycles,
                "starting supervisor"
            );

            let mut sup = foundryos_supervisor::Supervisor::from_config(&config);
            let approved = sup.run(cycles);

            println!(
                "supervisor: {cycles} cycles, {approved} approved, {} vetoed/locked",
                cycles - approved
            );
            println!("final safety state: {:?}", sup.safety_state());

            let host = sup.opcua_host();
            tracing::debug!(
                temp = ?host.read(foundryos_supervisor::opcua_host::nodes::REACTOR_TEMP),
                pressure = ?host.read(foundryos_supervisor::opcua_host::nodes::REACTOR_PRESSURE),
                voltage = ?host.read(foundryos_supervisor::opcua_host::nodes::CELL_VOLTAGE),
                safety = ?host.read(foundryos_supervisor::opcua_host::nodes::SAFETY_STATE),
                "opcua address space"
            );

            if approved == 0 {
                tracing::error!("no commands approved — check limits and setpoint");
                std::process::exit(1);
            }
        }

        Commands::Config => {
            println!("Plant configuration:");
            println!("  Tags:    {}", config.tags.len());
            for t in &config.tags {
                let role = if t.writable { "actuator" } else { "sensor" };
                println!("    TagId({}) {:?} [{}]", t.id, t.kind, role);
            }
            println!("  Limits:  {}", config.limits.len());
            for l in &config.limits {
                println!(
                    "    TagId({}): {}-{} kPa, {}-{} K",
                    l.tag, l.min_pressure_kpa, l.max_pressure_kpa, l.min_temp_k, l.max_temp_k
                );
            }
            println!(
                "  Setpoint: target={} K, coolant={} kg/s",
                config.setpoint.target_temp_k, config.setpoint.nominal_coolant_kg_s
            );
            println!("  Watchdog: {} ms", config.watchdog.timeout_ms);
        }

        Commands::Validate => {
            println!("Configuration is valid.");
            println!(
                "  {} tags, {} limits, watchdog {} ms",
                config.tags.len(),
                config.limits.len(),
                config.watchdog.timeout_ms
            );
        }
    }
}
