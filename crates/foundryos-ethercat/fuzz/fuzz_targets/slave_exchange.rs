//! Fuzz the software slave's cyclic exchange with arbitrary datagram bytes driven
//! straight through the decoder. Exercises the untrusted-input path end to end.
#![no_main]

use foundryos_ethercat::{decode_datagram, SoftwareSlave};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut slave = SoftwareSlave::new(1, 0x1234);
    // Walk to OP so outputs are applied, then feed fuzzed bytes.
    let _ = slave.set_state(foundryos_ethercat::SlaveState::PreOp);
    let _ = slave.set_state(foundryos_ethercat::SlaveState::SafeOp);
    let _ = slave.set_state(foundryos_ethercat::SlaveState::Op);

    if let Some(d) = decode_datagram(data) {
        let _ = slave.exchange(&d);
    }
});
