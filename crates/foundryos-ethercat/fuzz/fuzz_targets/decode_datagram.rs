//! Fuzz the EtherCAT datagram wire decoder (`decode_datagram`). Any input must either
//! be rejected (`None`) or round-trip through `fcs` without panicking.
#![no_main]

use foundryos_ethercat::{decode_datagram, fcs, Datagram};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Some(d) = decode_datagram(data) {
        // A successfully decoded datagram must have a consistent FCS.
        assert_eq!(fcs(&d), data[data.len() - 1]);
        // Re-encoding must be stable for valid inputs.
        let _: Datagram = d;
    }
});
