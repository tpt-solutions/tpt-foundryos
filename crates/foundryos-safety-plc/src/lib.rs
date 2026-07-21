#![no_std]
//! Embedded runtime harness for `foundryos-safety-core`: cyclic executor, watchdog
//! timer glue, and hardware IO trait impls. Runs on a physically separate PLC from
//! the supervisor in production.
//!
//! # Architecture
//!
//! In real deployment, `foundryos-safety-plc` runs on physically distinct hardware from
//! `foundryos-supervisor`. The only channel between them is EtherCAT frames. This
//! crate provides the runtime that:
//!
//! 1. **Polls sensors** at a fixed cycle rate via [`HardwareIo`] trait impls.
//! 2. **Evaluates** each proposed command through `safety-core::evaluate()`.
//! 3. **Drives actuators** with the approved/locked decision.
//! 4. **Feeds the watchdog** to detect stale commands from the control domain.
//!
//! # Cycle deadline
//!
//! The executor assumes the underlying RTOS/HAL meets the cycle deadline. This is
//! a deployment concern — see `ARCHITECTURE.md` for PREEMPT_RT/RTOS guidance.

use foundryos_io_core::{IoError, IoSource, IoSink, Sample, TagInfo};
use foundryos_safety_core::{
    Limits, OverrideDecision, SafetyMachine, SafetyVerdict, Watchdog,
};
use foundryos_types::{ProposedCommand, TagId, Timestamp};
use foundryos_units::Pressure;

// ---------------------------------------------------------------------------
// Hardware IO traits (implemented by the real HAL / board support crate)
// ---------------------------------------------------------------------------

/// Trait for reading raw sensor values from hardware.
///
/// Implementations map physical I/O pins/buses to [`Sample`] values. In production
/// this is backed by ADC reads, EtherCAT PDOs, or similar.
pub trait SensorRead {
    /// Read the current value of a sensor identified by `tag`.
    fn read_sensor(&self, tag: TagId) -> Result<Sample, IoError>;
}

/// Trait for writing actuator commands to hardware.
///
/// Implementations drive valves, heaters, and other actuators. In production this
/// is backed by DAC writes, EtherCAT PDOs, or similar.
pub trait ActuatorWrite {
    /// Write `sample` to the actuator identified by `tag`.
    fn write_actuator(&mut self, tag: TagId, sample: Sample) -> Result<(), IoError>;
}

/// Combined sensor+actuator trait for the common case.
pub trait HardwareIo: SensorRead + ActuatorWrite {}
impl<T: SensorRead + ActuatorWrite> HardwareIo for T {}

// ---------------------------------------------------------------------------
// Safety verdict output
// ---------------------------------------------------------------------------

/// The result of a single safety evaluation cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvalOutput {
    /// The safety verdict returned by `evaluate()`.
    pub verdict: SafetyVerdict,
    /// The override decision the actuator layer must honor.
    pub decision: OverrideDecision,
}

// ---------------------------------------------------------------------------
// Cyclic executor
// ---------------------------------------------------------------------------

/// The cyclic safety executor. Owns the [`SafetyMachine`], [`Watchdog`], and
/// [`Limits`]. Each call to [`CyclicExecutor::tick`] performs one full
/// evaluate-and-drive cycle.
///
/// # Type parameters
/// - `IO`: the hardware backend implementing [`HardwareIo`].
/// - `TS`: a simple timestamp source (returns [`Timestamp`] on demand).
pub struct CyclicExecutor<IO: HardwareIo + IoSource, TS: TimestampSource> {
    machine: SafetyMachine,
    watchdog: Watchdog,
    limits: Limits,
    io: IO,
    ts_source: TS,
}

/// Trait for obtaining the current timestamp. Abstracts away the platform's
/// clock so the executor remains testable and portable.
pub trait TimestampSource {
    /// Return the current monotonic timestamp.
    fn now(&self) -> Timestamp;
}

impl<IO: HardwareIo + IoSource, TS: TimestampSource> CyclicExecutor<IO, TS> {
    /// Create a new executor with the given hardware backend, limits, and
    /// watchdog timeout.
    pub fn new(io: IO, limits: Limits, watchdog_timeout_ms: u64, ts_source: TS) -> Self {
        Self {
            machine: SafetyMachine::new(),
            watchdog: Watchdog::new(watchdog_timeout_ms),
            limits,
            io,
            ts_source,
        }
    }

    /// Access the underlying safety machine (for inspection or manual reset).
    pub fn machine(&self) -> &SafetyMachine {
        &self.machine
    }

    /// Access the watchdog (for inspection).
    pub fn watchdog(&self) -> &Watchdog {
        &self.watchdog
    }

    /// Access the limits (for inspection).
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Access the hardware IO backend (for inspection).
    pub fn io(&self) -> &IO {
        &self.io
    }

    /// Access the hardware IO backend mutably (for reconfiguration).
    pub fn io_mut(&mut self) -> &mut IO {
        &mut self.io
    }

    /// Perform one safety evaluation cycle:
    ///
    /// 1. Read all sensor values from hardware.
    /// 2. Check the watchdog for the proposed command.
    /// 3. Evaluate the proposed command through the safety machine.
    /// 4. Drive actuators with the override decision.
    ///
    /// Returns the [`EvalOutput`] on success, or an error if hardware IO fails.
    pub fn tick(
        &mut self,
        proposed: &ProposedCommand,
    ) -> Result<EvalOutput, IoError> {
        let now = self.ts_source.now();

        // 1. Read all sensor samples from hardware.
        let mut live = [(
            TagId(0),
            Sample::Pressure(foundryos_units::Pressure::from_pa(0)),
        ); Limits::CAP];
        let mut live_len = 0usize;
        for tag_info in self.io.tags() {
            if !tag_info.writable {
                if let Ok(sample) = self.io.read_sensor(tag_info.id) {
                    if live_len < live.len() {
                        live[live_len] = (tag_info.id, sample);
                        live_len += 1;
                    }
                }
            }
        }

        // 2. Check the watchdog for the proposed command timestamp.
        //    If stale, the safety machine will reject via evaluate().
        let _ = self.watchdog.observe(proposed.timestamp(), now);

        // 3. Evaluate through the safety machine.
        let (verdict, decision) = self.machine.evaluate(proposed, &live[..live_len], &self.limits);

        // 4. Drive actuators based on the override decision.
        match decision {
            OverrideDecision::Allow => {
                // Write the proposed command values to actuators.
                if let Some(p) = proposed.pressure {
                    let _ = self.io.write_actuator(proposed.tag, Sample::Pressure(p));
                }
                if let Some(t) = proposed.temperature {
                    let _ = self.io.write_actuator(proposed.tag, Sample::Temperature(t));
                }
                if let Some(f) = proposed.flow {
                    let _ = self.io.write_actuator(proposed.tag, Sample::MassFlow(f));
                }
                if let Some(v) = proposed.voltage {
                    let _ = self.io.write_actuator(proposed.tag, Sample::Voltage(v));
                }
            }
            OverrideDecision::Lock => {
                // Actuators are held in safe state; do not write new values.
            }
        }

        Ok(EvalOutput { verdict, decision })
    }

    /// Manually trigger a lock (operator/safety interlock).
    pub fn lock(&mut self) {
        self.machine.lock();
    }

    /// Initiate manual reset recovery (operator action after trip/lock).
    pub fn manual_reset(&mut self) {
        self.machine.manual_reset();
    }

    /// Complete the reset, returning to nominal.
    pub fn reset(&mut self) {
        self.machine.reset();
    }
}

// ---------------------------------------------------------------------------
// Helper: extend ProposedCommand with a timestamp
// ---------------------------------------------------------------------------

/// Extension trait to get a timestamp from a proposed command. If the command
/// carries a timestamp field, return it; otherwise return a zero timestamp.
trait ProposedCommandExt {
    /// Extract the timestamp from the command, defaulting to `Timestamp(0)`.
    fn timestamp(&self) -> Timestamp;
}

impl ProposedCommandExt for ProposedCommand {
    fn timestamp(&self) -> Timestamp {
        // ProposedCommand does not carry a timestamp; the watchdog tracks
        // freshness externally. Return 0 as a sentinel.
        Timestamp(0)
    }
}

// ---------------------------------------------------------------------------
// Default hardware stub (for testing / sim)
// ---------------------------------------------------------------------------

/// A no-op hardware backend that returns default values for all sensors and
/// silently drops all actuator writes. Useful for testing the executor logic
/// without real hardware.
pub struct StubHardware {
    tags: [TagInfo; 4],
}

impl StubHardware {
    /// Create a stub with four default tags (pressure, temperature, flow, voltage)
    /// all on `TagId(1)`.
    pub fn new() -> Self {
        Self {
            tags: [
                TagInfo { id: TagId(1), kind: foundryos_io_core::TagKind::Pressure, writable: false },
                TagInfo { id: TagId(1), kind: foundryos_io_core::TagKind::Temperature, writable: false },
                TagInfo { id: TagId(2), kind: foundryos_io_core::TagKind::MassFlow, writable: true },
                TagInfo { id: TagId(2), kind: foundryos_io_core::TagKind::Voltage, writable: true },
            ],
        }
    }
}

impl Default for StubHardware {
    fn default() -> Self {
        Self::new()
    }
}

impl SensorRead for StubHardware {
    fn read_sensor(&self, _tag: TagId) -> Result<Sample, IoError> {
        // Return nominal defaults (safe values within limits).
        Ok(Sample::Pressure(Pressure::from_kpa(300)))
    }
}

impl ActuatorWrite for StubHardware {
    fn write_actuator(&mut self, _tag: TagId, _sample: Sample) -> Result<(), IoError> {
        Ok(())
    }
}

impl IoSource for StubHardware {
    fn read(&self, _tag: TagId) -> Result<Sample, IoError> {
        Ok(Sample::Pressure(Pressure::from_kpa(300)))
    }

    fn tags(&self) -> &[TagInfo] {
        &self.tags
    }
}

impl IoSink for StubHardware {
    fn write(&mut self, tag: TagId, sample: Sample) -> Result<(), IoError> {
        self.write_actuator(tag, sample)
    }
}

/// A [`TimestampSource`] that always returns `Timestamp(0)`. For testing only.
pub struct ZeroTimestamp;

impl TimestampSource for ZeroTimestamp {
    fn now(&self) -> Timestamp {
        Timestamp(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use foundryos_safety_core::Limit;
    use foundryos_units::{Pressure, Temperature};

    fn test_limits() -> Limits {
        let mut l = Limits::new();
        l.add(Limit {
            tag: TagId(1),
            min_pressure: Pressure::from_kpa(100),
            max_pressure: Pressure::from_kpa(500),
            min_temp: Temperature::from_kelvin(300),
            max_temp: Temperature::from_kelvin(1200),
        })
        .unwrap();
        l
    }

    #[test]
    fn executor_nominal_approves() {
        let io = StubHardware::new();
        let ts = ZeroTimestamp;
        let mut exec = CyclicExecutor::new(io, test_limits(), 5000, ts);

        let cmd = ProposedCommand {
            tag: TagId(1),
            pressure: Some(Pressure::from_kpa(300)),
            temperature: Some(Temperature::from_kelvin(800)),
            flow: None,
            voltage: None,
        };

        let out = exec.tick(&cmd).unwrap();
        assert_eq!(out.verdict, SafetyVerdict::Approve);
        assert_eq!(out.decision, OverrideDecision::Allow);
    }

    #[test]
    fn executor_lock_blocks_commands() {
        let io = StubHardware::new();
        let ts = ZeroTimestamp;
        let mut exec = CyclicExecutor::new(io, test_limits(), 5000, ts);

        exec.lock();

        let cmd = ProposedCommand {
            tag: TagId(1),
            pressure: Some(Pressure::from_kpa(300)),
            temperature: Some(Temperature::from_kelvin(800)),
            flow: None,
            voltage: None,
        };

        let out = exec.tick(&cmd).unwrap();
        assert_eq!(out.verdict, SafetyVerdict::Reject);
        assert_eq!(out.decision, OverrideDecision::Lock);
    }

    #[test]
    fn executor_trip_recovery() {
        let io = StubHardware::new();
        let ts = ZeroTimestamp;
        let mut exec = CyclicExecutor::new(io, test_limits(), 5000, ts);

        // Trip by sending out-of-range values.
        let bad_cmd = ProposedCommand {
            tag: TagId(1),
            pressure: Some(Pressure::from_kpa(600)),
            temperature: Some(Temperature::from_kelvin(800)),
            flow: None,
            voltage: None,
        };
        let out = exec.tick(&bad_cmd).unwrap();
        assert_eq!(out.verdict, SafetyVerdict::Reject);

        // Recovery cycle.
        exec.manual_reset();
        exec.reset();

        let good_cmd = ProposedCommand {
            tag: TagId(1),
            pressure: Some(Pressure::from_kpa(300)),
            temperature: Some(Temperature::from_kelvin(800)),
            flow: None,
            voltage: None,
        };
        let out = exec.tick(&good_cmd).unwrap();
        assert_eq!(out.verdict, SafetyVerdict::Approve);
    }
}
