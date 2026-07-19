#![no_std]
//! Shared vocabulary for FoundryOS: `TagId`, `Timestamp`, `Error`, and the
//! `ProposedCommand` / `SafetyVerdict` / `OverrideDecision` DTOs that cross the
//! safety/control boundary.
//!
//! This crate is `#![no_std]`. `serde` support is behind the (default) `serde`
//! feature so the crate can be used on bare-metal targets without `alloc`.

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use foundryos_units::{MassFlow, Pressure, Temperature, Voltage};

/// Stable identifier for a plant I/O tag (sensor or actuator).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct TagId(pub u32);

/// Monotonic timestamp in milliseconds since plant epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Timestamp(pub u64);

/// A process value tag addressed on the IO bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum TagKind {
    Pressure,
    Temperature,
    MassFlow,
    Voltage,
}

/// Errors shared across the workspace. Plain `no_std`-compatible enum; `Display`
/// is implemented by hand so no `thiserror`/`std` dependency is required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub enum Error {
    /// A value was outside its valid range.
    OutOfRange,
    /// The safety state machine vetoed the requested action.
    SafetyVeto,
    /// IO transport failure.
    Io,
    /// Requested tag is unknown to the backend.
    UnknownTag,
    /// Watchdog timeout: stale command rejected.
    Watchdog,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let s = match self {
            Error::OutOfRange => "value out of range",
            Error::SafetyVeto => "safety veto",
            Error::Io => "io transport error",
            Error::UnknownTag => "unknown tag",
            Error::Watchdog => "watchdog timeout",
        };
        f.write_str(s)
    }
}

impl core::error::Error for Error {}

/// A command the control domain proposes to apply to an actuator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct ProposedCommand {
    pub tag: TagId,
    pub pressure: Option<Pressure>,
    pub temperature: Option<Temperature>,
    pub flow: Option<MassFlow>,
    pub voltage: Option<Voltage>,
}

/// The verdict the safety domain returns for a proposed command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum SafetyVerdict {
    /// Safe to apply as proposed.
    Approve,
    /// Apply but with the contained clamped/limited values.
    ApproveWithLimits(ProposedCommand),
    /// Reject entirely; do not touch hardware.
    Reject,
}

/// The decision the safety domain takes over a valve/actuator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum OverrideDecision {
    /// Allow the control command through.
    Allow,
    /// Lock the actuator in its current/safe state regardless of control intent.
    Lock,
}
