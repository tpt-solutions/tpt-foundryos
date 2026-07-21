//! TOML configuration for FoundryOS.
//!
//! Defines human-readable configuration structs for tags, safety limits, control
//! setpoints, and watchdog timeouts. Deserializes from TOML files and converts
//! into the core domain types at runtime.
//!
//! # Example
//!
//! ```toml
//! # plant.toml
//! [[tags]]
//! id = 1
//! kind = "Temperature"
//! writable = false
//!
//! [[limits]]
//! tag = 1
//! min_pressure_kpa = 50
//! max_pressure_kpa = 900
//! min_temp_k = 200
//! max_temp_k = 2000
//!
//! [setpoint]
//! target_temp_k = 1200
//! nominal_coolant_kg_s = 1.0
//!
//! [watchdog]
//! timeout_ms = 5000
//! ```

use foundryos_control_core::Setpoint;
use foundryos_io_core::TagInfo;
use foundryos_safety_core::{Limit, Limits};
use foundryos_units::{MassFlow, Pressure, Temperature};
use serde::Deserialize;

// ---------------------------------------------------------------------------
// Top-level config
// ---------------------------------------------------------------------------

/// Top-level configuration file structure. Mirrors a `plant.toml` file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlantConfig {
    /// Tag definitions: what sensors/actuators exist in the plant.
    #[serde(default)]
    pub tags: Vec<TagConfig>,

    /// Safety limits: per-tag pressure/temperature bounds.
    #[serde(default)]
    pub limits: Vec<LimitConfig>,

    /// Control setpoint: target temperature and nominal coolant flow.
    #[serde(default = "default_setpoint")]
    pub setpoint: SetpointConfig,

    /// Watchdog configuration.
    #[serde(default = "default_watchdog")]
    pub watchdog: WatchdogConfig,
}

// ---------------------------------------------------------------------------
// Tag config
// ---------------------------------------------------------------------------

/// A single tag (sensor or actuator) definition.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagConfig {
    /// Numeric tag identifier (matches `TagId(n)`).
    pub id: u32,
    /// Kind of measurement: "Pressure", "Temperature", "MassFlow", or "Voltage".
    pub kind: TagKindConfig,
    /// Whether this tag is writable (actuator) or read-only (sensor).
    #[serde(default)]
    pub writable: bool,
}

/// Tag kind as a string for TOML deserialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum TagKindConfig {
    Pressure,
    Temperature,
    MassFlow,
    Voltage,
}

impl From<TagKindConfig> for foundryos_io_core::TagKind {
    fn from(c: TagKindConfig) -> Self {
        match c {
            TagKindConfig::Pressure => foundryos_io_core::TagKind::Pressure,
            TagKindConfig::Temperature => foundryos_io_core::TagKind::Temperature,
            TagKindConfig::MassFlow => foundryos_io_core::TagKind::MassFlow,
            TagKindConfig::Voltage => foundryos_io_core::TagKind::Voltage,
        }
    }
}

// ---------------------------------------------------------------------------
// Limit config
// ---------------------------------------------------------------------------

/// Safety limits for a single tag. Uses human-readable units (kPa, Kelvin).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitConfig {
    /// Tag ID these limits apply to.
    pub tag: u32,
    /// Minimum pressure in kPa.
    pub min_pressure_kpa: i64,
    /// Maximum pressure in kPa.
    pub max_pressure_kpa: i64,
    /// Minimum temperature in Kelvin.
    pub min_temp_k: i64,
    /// Maximum temperature in Kelvin.
    pub max_temp_k: i64,
}

impl From<LimitConfig> for Limit {
    fn from(c: LimitConfig) -> Self {
        Limit {
            tag: foundryos_types::TagId(c.tag),
            min_pressure: Pressure::from_kpa(c.min_pressure_kpa),
            max_pressure: Pressure::from_kpa(c.max_pressure_kpa),
            min_temp: Temperature::from_kelvin(c.min_temp_k),
            max_temp: Temperature::from_kelvin(c.max_temp_k),
        }
    }
}

// ---------------------------------------------------------------------------
// Setpoint config
// ---------------------------------------------------------------------------

/// Control setpoint in human-readable units.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetpointConfig {
    /// Target reactor temperature in Kelvin.
    pub target_temp_k: i64,
    /// Nominal coolant flow rate in kg/s.
    pub nominal_coolant_kg_s: f64,
}

fn default_setpoint() -> SetpointConfig {
    SetpointConfig {
        target_temp_k: 1200,
        nominal_coolant_kg_s: 1.0,
    }
}

impl From<SetpointConfig> for Setpoint {
    fn from(c: SetpointConfig) -> Self {
        let kg_s = c.nominal_coolant_kg_s;
        let whole = kg_s as i64;
        let frac = ((kg_s - whole as f64) * 1_000_000.0) as u32;
        Setpoint {
            target_temp: Temperature::from_kelvin(c.target_temp_k),
            nominal_coolant: MassFlow::from_kg_per_s(whole, frac),
        }
    }
}

// ---------------------------------------------------------------------------
// Watchdog config
// ---------------------------------------------------------------------------

/// Watchdog timer configuration.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchdogConfig {
    /// Timeout in milliseconds. A command older than this is rejected as stale.
    pub timeout_ms: u64,
}

fn default_watchdog() -> WatchdogConfig {
    WatchdogConfig { timeout_ms: 5000 }
}

// ---------------------------------------------------------------------------
// Conversion helpers
// ---------------------------------------------------------------------------

impl PlantConfig {
    /// Convert tag configs into `TagInfo` values.
    pub fn tag_infos(&self) -> Vec<TagInfo> {
        self.tags
            .iter()
            .map(|t| TagInfo {
                id: foundryos_types::TagId(t.id),
                kind: t.kind.into(),
                writable: t.writable,
            })
            .collect()
    }

    /// Convert limit configs into a `Limits` collection.
    /// Skips any limits that fail to add (e.g. duplicate tags, overflow).
    pub fn limits(&self) -> Limits {
        let mut limits = Limits::new();
        for lc in &self.limits {
            let _ = limits.add(lc.clone().into());
        }
        limits
    }

    /// Convert the setpoint config into a `Setpoint`.
    pub fn setpoint(&self) -> Setpoint {
        self.setpoint.clone().into()
    }

    /// Parse a TOML string into a `PlantConfig`.
    pub fn from_toml(toml_str: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(toml_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE_TOML: &str = r#"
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
"#;

    #[test]
    fn parse_example_config() {
        let config = PlantConfig::from_toml(EXAMPLE_TOML).unwrap();
        assert_eq!(config.tags.len(), 4);
        assert_eq!(config.limits.len(), 2);
        assert_eq!(config.setpoint.target_temp_k, 1200);
        assert_eq!(config.watchdog.timeout_ms, 5000);
    }

    #[test]
    fn tag_infos_conversion() {
        let config = PlantConfig::from_toml(EXAMPLE_TOML).unwrap();
        let infos = config.tag_infos();
        assert_eq!(infos.len(), 4);
        assert_eq!(infos[0].id, foundryos_types::TagId(1));
        assert!(!infos[0].writable);
        assert!(infos[2].writable);
    }

    #[test]
    fn limits_conversion() {
        let config = PlantConfig::from_toml(EXAMPLE_TOML).unwrap();
        let limits = config.limits();
        assert_eq!(limits.len(), 2);

        let l1 = limits.get(foundryos_types::TagId(1)).unwrap();
        assert_eq!(l1.max_pressure, Pressure::from_kpa(2000));
        assert_eq!(l1.max_temp, Temperature::from_kelvin(2000));
    }

    #[test]
    fn setpoint_conversion() {
        let config = PlantConfig::from_toml(EXAMPLE_TOML).unwrap();
        let sp = config.setpoint();
        assert_eq!(sp.target_temp, Temperature::from_kelvin(1200));
    }

    #[test]
    fn minimal_config_with_defaults() {
        let toml = r#"
[[tags]]
id = 1
kind = "Temperature"
"#;
        let config = PlantConfig::from_toml(toml).unwrap();
        assert_eq!(config.tags.len(), 1);
        assert!(!config.tags[0].writable);
        // Defaults applied
        assert_eq!(config.setpoint.target_temp_k, 1200);
        assert_eq!(config.watchdog.timeout_ms, 5000);
    }

    #[test]
    fn reject_unknown_fields() {
        let toml = r#"
[[tags]]
id = 1
kind = "Temperature"
bogus = true
"#;
        assert!(PlantConfig::from_toml(toml).is_err());
    }

    #[test]
    fn empty_config_is_valid() {
        let config = PlantConfig::from_toml("").unwrap();
        assert!(config.tags.is_empty());
        assert!(config.limits.is_empty());
    }
}
