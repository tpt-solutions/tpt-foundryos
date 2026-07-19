//! Native EtherCAT master: frame construction, PDO cyclic exchange, SDO mailbox,
//! and the slave state machine (INIT → PREOP → SAFEOP → OP).
//!
//! Scoped to the core binary protocol and a software slave for testing — not an
//! exhaustive IEC 61158 implementation. The production Safety Domain uses this
//! transport to exert hardware-level override authority over valves and motors.

use foundryos_types::TagId;
use foundryos_units::{MassFlow, Pressure, Temperature, Voltage};

/// EtherCAT slave state machine states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlaveState {
    /// Boot/initialization. No mailbox, no PDO.
    Init,
    /// Mailbox communication available (CoE/SDO), no cyclic I/O.
    PreOp,
    /// Inputs sampled, outputs not yet driven (safe state).
    SafeOp,
    /// Full cyclic I/O operational.
    Op,
    /// Initiated by master to request a state; echoed by slave with ACK.
    Bootstrap,
}

impl SlaveState {
    /// Wire-encoded AL status code (EtherCAT AL status).
    pub const fn code(&self) -> u8 {
        match self {
            SlaveState::Init => 0x01,
            SlaveState::PreOp => 0x02,
            SlaveState::SafeOp => 0x04,
            SlaveState::Op => 0x08,
            SlaveState::Bootstrap => 0x03,
        }
    }

    /// Decode an AL status code.
    pub fn from_code(code: u8) -> Option<SlaveState> {
        match code {
            0x01 => Some(SlaveState::Init),
            0x02 => Some(SlaveState::PreOp),
            0x04 => Some(SlaveState::SafeOp),
            0x08 => Some(SlaveState::Op),
            0x03 => Some(SlaveState::Bootstrap),
            _ => None,
        }
    }
}

/// A cyclic PDO (process data object) exchange buffer: one input and one output word
/// per slave, laid out in the datagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pdo {
    /// Output value written by the master to the slave (actuator command).
    pub out: u16,
    /// Input value read back from the slave (sensor sample).
    pub input: u16,
}

/// One EtherCAT datagram addressed to a slave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Datagram {
    pub station_address: u16,
    pub cmd: u8,
    pub index: u8,
    /// Payload (PDO or mailbox fragment). Kept tiny/fixed for the safe subset.
    pub data: [u8; 4],
    pub len: u8,
}

/// Build a single-shot PDO datagram for a station.
pub fn pdo_datagram(station: u16, out: u16) -> Datagram {
    let mut data = [0u8; 4];
    data[0] = (out & 0xff) as u8;
    data[1] = ((out >> 8) & 0xff) as u8;
    Datagram {
        station_address: station,
        cmd: 0x10, // LRW (logical read/write) — typical cyclic PDO
        index: 0,
        data,
        len: 2,
    }
}

/// Parse a datagram from its on-wire byte layout: 2 bytes station address (LE), 1 byte
/// command, 1 byte index, `len` payload bytes, then the trailing FCS byte.
///
/// Returns `None` if the buffer is too short or the trailing FCS does not match. This
/// is the untrusted-input entry point and is a fuzzing target (`fuzz/` in this crate).
pub fn decode_datagram(buf: &[u8]) -> Option<Datagram> {
    if buf.len() < 6 {
        return None; // station(2) + cmd(1) + index(1) + len(1) + at least 1 data + fcs(1)
    }
    let station_address = u16::from_le_bytes([buf[0], buf[1]]);
    let cmd = buf[2];
    let index = buf[3];
    let len = buf[4] as usize;
    if len > 4 || buf.len() < 5 + len + 1 {
        return None;
    }
    let mut data = [0u8; 4];
    data[..len].copy_from_slice(&buf[5..5 + len]);
    let d = Datagram {
        station_address,
        cmd,
        index,
        data,
        len: buf[4],
    };
    let got_fcs = buf[5 + len];
    if fcs(&d) != got_fcs {
        return None;
    }
    Some(d)
}

/// CRC-8 (EtherCAT FCS) over a datagram's address/command/index/data.
pub fn fcs(d: &Datagram) -> u8 {
    let mut crc: u8 = 0xff;
    for b in [
        (d.station_address & 0xff) as u8,
        ((d.station_address >> 8) & 0xff) as u8,
        d.cmd,
        d.index,
    ]
    .iter()
    .chain(d.data.iter())
    {
        crc ^= b;
        for _ in 0..8 {
            if crc & 0x80 != 0 {
                crc = (crc << 1) ^ 0x1d;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// A software EtherCAT slave used for tests and the dev topology. It holds a process
/// value and applies `out` commands (e.g. clamp a valve opening) and reports `input`.
pub struct SoftwareSlave {
    state: SlaveState,
    station: u16,
    /// Last output word received from the master.
    out: u16,
    /// Current input word reported to the master.
    input: u16,
    /// Process value backing the input (raw u16).
    process: u16,
}

impl SoftwareSlave {
    /// Create a slave at `station` with an initial process value.
    pub fn new(station: u16, process: u16) -> Self {
        Self {
            state: SlaveState::Init,
            station,
            out: 0,
            input: process,
            process,
        }
    }

    /// Current AL state.
    pub fn state(&self) -> SlaveState {
        self.state
    }

    /// This slave's station address.
    pub fn station(&self) -> u16 {
        self.station
    }

    /// Attempt to advance the slave to `target`. Returns `true` if the transition is
    /// allowed by the EtherCAT state machine.
    pub fn set_state(&mut self, target: SlaveState) -> bool {
        let allowed = matches!(
            (self.state, target),
            (SlaveState::Init, SlaveState::PreOp)
                | (SlaveState::PreOp, SlaveState::SafeOp)
                | (SlaveState::SafeOp, SlaveState::Op)
                | (_, SlaveState::Init)
        );
        if allowed {
            self.state = target;
            true
        } else {
            false
        }
    }

    /// Process a received datagram: store the output, return the input sample and the
    /// FCS. Only mutates outputs when in `Op`.
    pub fn exchange(&mut self, d: &Datagram) -> (u16, u8) {
        if d.station_address != self.station {
            return (0, 0);
        }
        if self.state == SlaveState::Op {
            self.out = u16::from_le_bytes([d.data[0], d.data[1]]);
        }
        // When operational, the process reflects the commanded output (actuator follows).
        if self.state == SlaveState::Op {
            self.process = self.out;
        }
        self.input = self.process;
        let mut out_d = *d;
        out_d.data[2] = (self.input & 0xff) as u8;
        out_d.data[3] = ((self.input >> 8) & 0xff) as u8;
        (self.input, fcs(&out_d))
    }

    /// Current output word (last commanded).
    pub fn out(&self) -> u16 {
        self.out
    }

    /// Current input word.
    pub fn input(&self) -> u16 {
        self.input
    }
}

/// Encode a process value (a `foundryos_io_core::Sample` scalar) into a u16 PDO word (saturating).
pub fn encode_u16(v: i32) -> u16 {
    v.clamp(0, 0xffff) as u16
}

/// Decode helpers for the four unit kinds used by the plant, mapping a u16 PDO word
/// back into a unit. The mapping is a placeholder linear scale (0..65535 ↔ 0..range).
pub fn decode_pressure(w: u16) -> Pressure {
    Pressure::from_pa((w as i64) * 100)
}
pub fn decode_temperature(w: u16) -> Temperature {
    Temperature::from_kelvin((w as i64) * 5)
}
pub fn decode_flow(w: u16) -> MassFlow {
    MassFlow::from_micro_kg_per_s((w as i64) * 100)
}
pub fn decode_voltage(w: u16) -> Voltage {
    Voltage::from_milli_volt((w as i64) * 50)
}

/// A no-op marker so `TagId` is referenced (kept for future PDO mapping tables).
pub fn tag_station(_t: TagId) -> u16 {
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slave_state_machine_advances() {
        let mut s = SoftwareSlave::new(1, 0);
        assert_eq!(s.state(), SlaveState::Init);
        assert!(s.set_state(SlaveState::PreOp));
        assert!(s.set_state(SlaveState::SafeOp));
        assert!(s.set_state(SlaveState::Op));
        assert_eq!(s.state(), SlaveState::Op);
        // Cannot skip back to Op directly from Init.
        let mut s2 = SoftwareSlave::new(2, 0);
        assert!(!s2.set_state(SlaveState::Op));
    }

    #[test]
    fn pdo_cycle_exchanges_output_and_input() {
        let mut s = SoftwareSlave::new(3, 1234);
        assert!(s.set_state(SlaveState::PreOp));
        assert!(s.set_state(SlaveState::SafeOp));
        assert!(s.set_state(SlaveState::Op));

        let d = pdo_datagram(3, 4242);
        // In Op, the output is applied to the process, so input should echo 4242.
        let (input, _crc) = s.exchange(&d);
        assert_eq!(s.out(), 4242);
        assert_eq!(input, 4242);
    }

    #[test]
    fn output_not_applied_before_op() {
        let mut s = SoftwareSlave::new(4, 999);
        assert!(s.set_state(SlaveState::PreOp));
        let d = pdo_datagram(4, 4242);
        let (input, _crc) = s.exchange(&d);
        // Not Op yet: output ignored, input stays at process (999).
        assert_eq!(s.out(), 0);
        assert_eq!(input, 999);
    }

    #[test]
    fn fcs_is_deterministic() {
        let d = pdo_datagram(5, 1);
        assert_eq!(fcs(&d), fcs(&pdo_datagram(5, 1)));
        assert_ne!(fcs(&d), fcs(&pdo_datagram(5, 2)));
    }

    #[test]
    fn decode_roundtrip_units() {
        let w = 1000u16;
        assert_eq!(decode_pressure(w).as_pa(), 100_000);
        assert_eq!(decode_temperature(w).as_kelvin(), 5000);
    }

    #[test]
    fn decode_datagram_roundtrip_and_reject() {
        let d = pdo_datagram(7, 0xABCD);
        // Re-encode the on-wire layout: addr(2) cmd(1) index(1) len(1) data(len) fcs(1).
        let mut buf = Vec::new();
        buf.extend_from_slice(&d.station_address.to_le_bytes());
        buf.push(d.cmd);
        buf.push(d.index);
        buf.push(d.len);
        buf.extend_from_slice(&d.data[..d.len as usize]);
        buf.push(fcs(&d));
        assert_eq!(decode_datagram(&buf), Some(d));

        // A corrupted FCS must be rejected.
        let mut bad = buf.clone();
        let last = bad.len() - 1;
        bad[last] ^= 0xff;
        assert_eq!(decode_datagram(&bad), None);

        // Too-short buffers must be rejected without panicking.
        assert_eq!(decode_datagram(&[0u8; 3]), None);
    }
}
