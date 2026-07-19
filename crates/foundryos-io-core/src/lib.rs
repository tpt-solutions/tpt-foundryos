#![no_std]
//! Transport-agnostic IO trait boundary (`IoSource` / `IoSink` / `Subscribe`) that
//! both the simulated and real hardware backends implement.
//!
//! `#![no_std]`, no `alloc`. The `serde` feature (on by default for `std` targets)
//! enables (de)serialization of [`Sample`] and [`TagId`] for wire/HMI transport.

use foundryos_types::TagId;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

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

/// A typed process sample read from, or written to, the plant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum Sample {
    Pressure(foundryos_units::Pressure),
    Temperature(foundryos_units::Temperature),
    MassFlow(foundryos_units::MassFlow),
    Voltage(foundryos_units::Voltage),
}

impl Sample {
    /// Which quantity kind this sample carries.
    #[inline]
    pub const fn kind(&self) -> TagKind {
        match self {
            Sample::Pressure(_) => TagKind::Pressure,
            Sample::Temperature(_) => TagKind::Temperature,
            Sample::MassFlow(_) => TagKind::MassFlow,
            Sample::Voltage(_) => TagKind::Voltage,
        }
    }

    /// Coerce this sample into the type expected by `kind`, if compatible.
    #[inline]
    pub fn matches_kind(&self, kind: TagKind) -> bool {
        self.kind() == kind
    }
}

/// The kind of quantity a tag carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum TagKind {
    Pressure,
    Temperature,
    MassFlow,
    Voltage,
}

/// Metadata describing a plant I/O tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct TagInfo {
    pub id: TagId,
    pub kind: TagKind,
    /// `true` if the tag is an actuator (writable); `false` if read-only sensor.
    pub writable: bool,
}

/// Read-side of the IO boundary: poll plant samples.
pub trait IoSource {
    /// Read the latest sample for `tag`, if available.
    fn read(&self, tag: TagId) -> Result<Sample, IoError>;

    /// Enumerate the tags this backend exposes.
    fn tags(&self) -> &[TagInfo];
}

/// Write-side of the IO boundary: push actuator commands to the plant.
pub trait IoSink {
    /// Write `sample` to the actuator identified by `tag`.
    fn write(&mut self, tag: TagId, sample: Sample) -> Result<(), IoError>;
}

/// Subscription side: register interest in a tag for push notifications.
pub trait Subscribe {
    /// Subscribe to changes on `tag`. Returns [`IoError::UnknownTag`] if the tag is
    /// absent or [`IoError::NotSupported`] if the backend cannot push.
    fn subscribe(&mut self, tag: TagId) -> Result<(), IoError>;
}

/// A backend that is both a source and a sink (the common plant case).
pub trait IoBackend: IoSource + IoSink {}
impl<T: IoSource + IoSink> IoBackend for T {}
