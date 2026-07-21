# foundryos-config

TOML configuration for FoundryOS tag definitions, safety limits, and control setpoints.

Deserializes human-readable TOML files into the core domain types used by
`foundryos-safety-core`, `foundryos-control-core`, and `foundryos-io-core`.

## Example `plant.toml`

```toml
[[tags]]
id = 1
kind = "Temperature"
writable = false

[[limits]]
tag = 1
min_pressure_kpa = 0
max_pressure_kpa = 900
min_temp_k = 200
max_temp_k = 2000

[setpoint]
target_temp_k = 1200
nominal_coolant_kg_s = 1.0

[watchdog]
timeout_ms = 5000
```

## Usage

```rust
use foundryos_config::PlantConfig;

let toml = std::fs::read_to_string("plant.toml").unwrap();
let config = PlantConfig::from_toml(&toml).unwrap();

let limits = config.limits();
let setpoint = config.setpoint();
let tags = config.tag_infos();
```
