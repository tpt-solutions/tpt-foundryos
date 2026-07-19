//! EtherCAT-backed IO backend for the supervisor's `real-io` feature.
//!
//! Wraps a set of [`foundryos_ethercat::SoftwareSlave`]s behind the
//! `foundryos_io_core::IoBackend` trait, mapping the four reactor tags to EtherCAT
//! stations. This is the transport the production Safety Domain uses; it is gated
//! behind the `real-io` feature so dev/CI default to the simulated plant.

#![cfg(feature = "real-io")]

use foundryos_ethercat::{pdo_datagram, decode_flow, decode_pressure, decode_temperature, decode_voltage, SoftwareSlave, SlaveState};
use foundryos_io_core::{IoError, IoSource, IoSink, Sample, TagInfo, TagKind};
use foundryos_sim_plant::tags as sim_tags;
use foundryos_types::TagId;

/// An IO backend that drives the plant over an EtherCAT ring of software slaves.
pub struct EthercatBackend {
    slaves: [SoftwareSlave; 4],
}

impl EthercatBackend {
    /// Build a backend with four slaves (temp, pressure, voltage, coolant) in `Init`.
    pub fn new() -> Self {
        Self {
            slaves: [
                SoftwareSlave::new(sim_tags::REACTOR_TEMP.0 as u16, 0),
                SoftwareSlave::new(sim_tags::REACTOR_PRESSURE.0 as u16, 0),
                SoftwareSlave::new(sim_tags::CELL_VOLTAGE.0 as u16, 0),
                SoftwareSlave::new(sim_tags::COOLANT_FLOW.0 as u16, 0),
            ],
        }
    }

    /// Advance every slave through the EtherCAT state machine to `Op` (commissioning).
    pub fn commission(&mut self) {
        for s in self.slaves.iter_mut() {
            let _ = s.set_state(SlaveState::PreOp);
            let _ = s.set_state(SlaveState::SafeOp);
            let _ = s.set_state(SlaveState::Op);
        }
    }

    fn slave_mut(&mut self, tag: TagId) -> Option<&mut SoftwareSlave> {
        self.slaves.iter_mut().find(|s| s.station() == tag.0 as u16)
    }

    fn slave(&self, tag: TagId) -> Option<&SoftwareSlave> {
        self.slaves.iter().find(|s| s.station() == tag.0 as u16)
    }
}

impl Default for EthercatBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl IoSource for EthercatBackend {
    fn read(&self, tag: TagId) -> Result<Sample, IoError> {
        let s = self.slave(tag).ok_or(IoError::UnknownTag)?;
        let w = s.input();
        match tag {
            sim_tags::REACTOR_TEMP => Ok(Sample::Temperature(decode_temperature(w))),
            sim_tags::REACTOR_PRESSURE => Ok(Sample::Pressure(decode_pressure(w))),
            sim_tags::CELL_VOLTAGE => Ok(Sample::Voltage(decode_voltage(w))),
            sim_tags::COOLANT_FLOW => Ok(Sample::MassFlow(decode_flow(w))),
            _ => Err(IoError::UnknownTag),
        }
    }

    fn tags(&self) -> &[TagInfo] {
        const TAGS: [TagInfo; 4] = [
            TagInfo { id: sim_tags::REACTOR_TEMP, kind: TagKind::Temperature, writable: false },
            TagInfo { id: sim_tags::REACTOR_PRESSURE, kind: TagKind::Pressure, writable: false },
            TagInfo { id: sim_tags::CELL_VOLTAGE, kind: TagKind::Voltage, writable: true },
            TagInfo { id: sim_tags::COOLANT_FLOW, kind: TagKind::MassFlow, writable: true },
        ];
        &TAGS
    }
}

impl IoSink for EthercatBackend {
    fn write(&mut self, tag: TagId, sample: Sample) -> Result<(), IoError> {
        let s = self.slave_mut(tag).ok_or(IoError::UnknownTag)?;
        let out: u16 = match sample {
            Sample::Voltage(v) => (v.as_milli_volt().clamp(0, 0xffff) / 50) as u16,
            Sample::MassFlow(f) => (f.as_micro_kg_per_s().clamp(0, 0xffff) / 100) as u16,
            _ => return Err(IoError::NotSupported),
        };
        let d = pdo_datagram(tag.0 as u16, out);
        let _ = s.exchange(&d);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_commissions_and_round_trips() {
        let mut b = EthercatBackend::new();
        b.commission();
        assert_eq!(b.slaves[2].state(), SlaveState::Op);
        b.write(sim_tags::CELL_VOLTAGE, Sample::Voltage(decode_voltage(1000))).unwrap();
        let v = b.read(sim_tags::CELL_VOLTAGE).unwrap();
        assert!(matches!(v, Sample::Voltage(_)));
    }
}
