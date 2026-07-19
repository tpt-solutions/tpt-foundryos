//! EtherCAT loopback: walk a software slave through the AL state machine
//! (INIT → PREOP → SAFEOP → OP) and run a cyclic PDO exchange, checking the frame FCS.
//!
//! Run with: `cargo run -p foundryos-ethercat --example loopback`

use foundryos_ethercat::{pdo_datagram, fcs, SlaveState, SoftwareSlave};

fn main() {
    let mut slave = SoftwareSlave::new(1, 0x1234);

    // Bring the slave up the EtherCAT state machine.
    for target in [SlaveState::PreOp, SlaveState::SafeOp, SlaveState::Op] {
        assert!(slave.set_state(target), "state transition {target:?} must be allowed");
        println!("slave now in {:?}", slave.state());
    }
    assert_eq!(slave.state(), SlaveState::Op);

    // Cyclic PDO exchange: command an output word, read back the input + frame FCS.
    let out: u16 = 0x00FF;
    let dgram = pdo_datagram(slave.station(), out);
    let (input, got_fcs) = slave.exchange(&dgram);
    let expected = {
        let mut d = dgram;
        d.data[2] = (out & 0xff) as u8;
        d.data[3] = ((out >> 8) & 0xff) as u8;
        fcs(&d)
    };
    println!("commanded out = {out:#06x}, slave input = {input:#06x}, fcs = {got_fcs:#04x}");
    assert_eq!(input, out, "in OP the actuator follows the commanded output");
    assert_eq!(got_fcs, expected, "frame FCS must be valid");
    println!("EtherCAT loopback OK");
}
