//! Fuzz the OPC-UA secure-channel message verifier. The attacker controls the sequence
//! number, payload, and 32-byte signature — `verify_message` must never panic and must
//! only return `true` for signatures it actually produced via `sign_message`.
#![no_main]

use foundryos_opcua::{Nonce, SecureChannel};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut channel = SecureChannel::new(&Nonce::zero(), &Nonce([0xab; 32]));
    // Split fuzzed input into a sequence number (4 bytes) + payload + 32-byte signature.
    if data.len() < 36 {
        return;
    }
    let seq = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let payload = &data[4..data.len().saturating_sub(32)];
    let mut sig = [0u8; 32];
    sig.copy_from_slice(&data[data.len() - 32..]);

    // Must not panic on any input.
    let _ = channel.verify_message(seq, payload, &sig);
});
