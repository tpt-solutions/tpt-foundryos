# foundryos-cli

Operator CLI for the FoundryOS supervisor. Run the plant, inspect configuration,
and monitor safety state from the command line.

## Usage

```sh
# Run with defaults (no config file)
cargo run -p foundryos-cli -- run

# Run with a config file for 5000 cycles
cargo run -p foundryos-cli -- --config plant.toml run --cycles 5000

# Show the loaded configuration
cargo run -p foundryos-cli -- --config plant.toml config

# Validate a config file without running
cargo run -p foundryos-cli -- --config plant.toml validate

# Enable debug logging
cargo run -p foundryos-cli -- -v --config plant.toml run
```

## Commands

| Command | Description |
|---|---|
| `run` | Run the supervisor for N cycles (default: 1000) |
| `config` | Display the loaded plant configuration |
| `validate` | Validate a config file without running |

## Configuration

Pass a `plant.toml` file with `--config`. See `examples/plant.toml` for the
schema. If no config is specified, built-in defaults are used.
