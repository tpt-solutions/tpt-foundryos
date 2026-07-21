# Your Second Control Loop

This tutorial walks you through building a custom control loop on top of FoundryOS.
It assumes you've already run the hello-world example and are familiar with the basic
concepts of tags, limits, and safety evaluation.

## Prerequisites

- Rust 1.81+ installed
- The `foundryos-cli` crate built: `cargo build -p foundryos-cli`

## Step 1: Create a configuration file

Create a file called `my_plant.toml` in your project root:

```toml
# my_plant.toml — a simple single-reactor configuration

[[tags]]
id = 1
kind = "Temperature"
writable = false

[[tags]]
id = 2
kind = "Pressure"
writable = false

[[tags]]
id = 3
kind = "Voltage"
writable = true

[[tags]]
id = 4
kind = "MassFlow"
writable = true

[[limits]]
tag = 1
min_pressure_kpa = 0
max_pressure_kpa = 2000
min_temp_k = 200
max_temp_k = 2000

[[limits]]
tag = 2
min_pressure_kpa = 50
max_pressure_kpa = 900
min_temp_k = 0
max_temp_k = 2000

[setpoint]
target_temp_k = 1200
nominal_coolant_kg_s = 1.0

[watchdog]
timeout_ms = 5000
```

## Step 2: Validate the configuration

```sh
cargo run -p foundryos-cli -- --config my_plant.toml validate
```

This parses the TOML, converts to domain types, and confirms validity without
running any control cycles.

## Step 3: Inspect the configuration

```sh
cargo run -p foundryos-cli -- --config my_plant.toml config
```

Output shows all loaded tags, limits, setpoint, and watchdog settings.

## Step 4: Run the supervisor

```sh
cargo run -p foundryos-cli -- --config my_plant.toml run --cycles 500
```

The supervisor drives the simulated reactor toward your setpoint for 500 cycles.
Each cycle: read telemetry → run feed-forward controller → safety evaluation →
write actuator commands → advance physics.

## Step 5: Understand the output

```
supervisor: 500 cycles, 500 approved, 0 vetoed/locked
final safety state: Nominal
```

- **approved**: commands that passed safety evaluation
- **vetoed/locked**: commands blocked by the safety machine
- **Nominal**: the safety state machine is in its normal operating state

## Step 6: Try a tighter limit

Edit `my_plant.toml` to set a lower max pressure:

```toml
[[limits]]
tag = 2
min_pressure_kpa = 50
max_pressure_kpa = 300   # much tighter
min_temp_k = 0
max_temp_k = 2000
```

Run again:

```sh
cargo run -p foundryos-cli -- --config my_plant.toml run --cycles 500
```

With tighter limits, some commands will be vetoed as the reactor pressure
oscillates during startup. You'll see fewer approved cycles.

## Step 7: Enable verbose logging

```sh
RUST_LOG=debug cargo run -p foundryos-cli -- -vv --config my_plant.toml run --cycles 100
```

This shows per-cycle telemetry, controller output, and safety decisions.

## Next steps

- Read the per-crate API docs: `cargo doc --workspace --open`
- Add fault injection scenarios (see `foundryos-sim-plant` docs)
- Write custom `IoSource`/`IoSink` implementations for real hardware
- Explore the safety proofs in `foundryos-safety-proofs`
