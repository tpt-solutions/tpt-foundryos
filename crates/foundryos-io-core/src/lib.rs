#![no_std]
//! Transport-agnostic IO trait boundary (`IoSource` / `IoSink` / `Subscribe`) that
//! both the simulated and real hardware backends implement.
//!
//! `#![no_std]`, no `alloc`. The `std` feature only enables `std::error::Error`
//! impls for the error type.

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use foundryos_types::{Error as FoError, TagId};

/// IO-level errors. Plain `no_std` enum; `Display` implemented by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub enum IoError {
    /// Underlying transport failure.
    Transport,
    /// The requested tag is not present on this backend.
    UnknownTag,
    /// Read/write not supported for this tag direction.
    NotSupported,
}

impl core::fmt::Display for IoError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let s = match self {
            IoError::Transport => "io transport error",
            IoError::UnknownTag => "unknown tag",
            IoError::NotSupported => "operation not supported for tag",
        };
        f.write_str(s)
    }
}

impl core::error::Error for IoError {}

/// A typed process reading from the plant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sample {
    Pressure(foundryos_units::Pressure),
    Temperature(foundryos_units::Temperature),
    MassFlow(foundryos_units::MassFlow),
    Voltage(foundryos_units::Voltage),
}

/// Read-side of the IO boundary: poll or subscribe to plant samples.
pub trait IoSource {
    /// Read the latest sample for `tag`, if available.
    fn read(&self, tag: TagId) -> Result<Sample, IoError>;
}

/// Write-side of the IO boundary: push actuator commands to the plant.
pub trait IoSink {
    /// Write `sample` to the actuator identified by `tag`.
    fn write(&mut self, tag: TagId, sample: Sample) -> Result<(), IoError>;
}

/// Subscription side: register interest in a tag for push notifications.
pub trait Subscribe {
    /// Subscribe to changes on `tag`. Returns `Err` if unsupported or unknown.
    fn subscribe(&mut self, tag: TagId) -> Result<(), IoError>;
}

/// Convenience: fold a workspace `Error` into an `IoError` where appropriate.
#[inline]
pub fn from_fo_error(e: FoError) -> IoError {
    match e {
        FoError::UnknownTag => IoError::UnknownTag,
        _ => IoError::Transport,
    }
}
