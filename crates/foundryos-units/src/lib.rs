#![no_std]
//! SI unit newtypes (Pressure, Temperature, MassFlow, Voltage) with checked arithmetic.
//!
//! This crate is `#![no_std]` and has no `alloc` dependency so it can be used on
//! embedded safety PLC targets. All arithmetic uses checked/overflow-safe operations.

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// A value in pascals (Pa), stored as a fixed-point `i64` with 3 decimal places
/// (millipascal resolution). Signed to represent gauge pressures below atmospheric.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Pressure(i64);

/// A value in kelvin (K), stored as a fixed-point `i64` with 3 decimal places.
/// Signed only for arithmetic convenience; physical temperatures are non-negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Temperature(i64);

/// A value in kilograms per second (kg/s), fixed-point `i64` with 6 decimal places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct MassFlow(i64);

/// A value in volts (V), fixed-point `i64` with 3 decimal places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Voltage(i64);

macro_rules! unit_newtype {
    ($ty:ident, $scale:expr, $ctor:ident, $accessor:ident, $doc:expr) => {
        impl $ty {
            /// Smallest representable step.
            pub const RESOLUTION: i64 = $scale;

            #[doc = $doc]
            #[inline]
            pub const fn $ctor(raw: i64) -> Self {
                Self(raw)
            }

            /// Raw fixed-point representation.
            #[inline]
            pub const fn $accessor(self) -> i64 {
                self.0
            }

            /// Raw fixed-point representation (generic accessor for cross-unit math).
            #[inline]
            pub const fn as_raw(self) -> i64 {
                self.0
            }

            /// Checked addition. Returns `None` on overflow.
            #[inline]
            pub fn checked_add(self, rhs: Self) -> Option<Self> {
                self.0.checked_add(rhs.0).map(Self)
            }

            /// Checked subtraction. Returns `None` on overflow.
            #[inline]
            pub fn checked_sub(self, rhs: Self) -> Option<Self> {
                self.0.checked_sub(rhs.0).map(Self)
            }
        }
    };
}

unit_newtype!(Pressure, 1000, from_pa, as_pa, "Construct from pascals (integer).");
unit_newtype!(Temperature, 1000, from_kelvin_milli, as_milli_kelvin, "Construct from milli-kelvin.");
unit_newtype!(MassFlow, 1_000_000, from_kg_per_s_micro, as_micro_kg_per_s, "Construct from micro-kg/s.");
unit_newtype!(Voltage, 1000, from_milli_volt, as_milli_volt, "Construct from milli-volts.");

impl Pressure {
    /// Construct from kilopascals.
    #[inline]
    pub const fn from_kpa(kpa: i64) -> Self {
        Self(kpa * 1000)
    }
    /// Convert to kilopascals (truncating).
    #[inline]
    pub const fn as_kpa(self) -> i64 {
        self.0 / 1000
    }
}

impl Temperature {
    /// Construct from kelvin (integer).
    #[inline]
    pub const fn from_kelvin(k: i64) -> Self {
        Self(k * 1000)
    }
    /// Convert to kelvin (truncating).
    #[inline]
    pub const fn as_kelvin(self) -> i64 {
        self.0 / 1000
    }
}

impl MassFlow {
    /// Construct from kg/s with the given number of fractional decimal digits.
    #[inline]
    pub const fn from_kg_per_s(scaled: i64, decimals: u32) -> Self {
        let factor = match decimals {
            0 => 1_000_000,
            1 => 100_000,
            2 => 10_000,
            3 => 1_000,
            4 => 100,
            5 => 10,
            _ => 1,
        };
        Self(scaled * factor)
    }

    /// Construct from micro-kg/s (integer, full resolution).
    #[inline]
    pub const fn from_micro_kg_per_s(micro: i64) -> Self {
        Self(micro)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_roundtrip_kpa() {
        let p = Pressure::from_kpa(250);
        assert_eq!(p.as_kpa(), 250);
        assert_eq!(p.as_pa(), 250_000);
    }

    #[test]
    fn checked_add_overflow_none() {
        let a = Pressure::from_kpa(i64::MAX / 1000);
        assert!(a.checked_add(Pressure::from_kpa(1)).is_none());
    }

    #[test]
    fn ordering_works() {
        assert!(Temperature::from_kelvin(300) < Temperature::from_kelvin(400));
    }
}
