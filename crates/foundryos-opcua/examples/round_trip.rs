//! OPC-UA secure-channel round trip: derive symmetric keys from the exchanged nonces,
//! then sign a message client→server and verify it server→client. Demonstrates the
//! Basic256Sha256 symmetric framing used by `foundryos-opcua`.
//!
//! Run with: `cargo run -p foundryos-opcua --example round_trip`

use foundryos_opcua::{derive_symmetric_key, AddressSpace, Nonce, SecureChannel};

fn main() {
    // 1) Server holds an address space; client will read/write nodes over a channel.
    let mut space = AddressSpace::default();
    space.put(1, b"ambient".to_vec());

    // 2) Establish a secure channel: exchange nonces, derive the symmetric key.
    let client_nonce = Nonce::zero();
    let server_nonce = Nonce([0xab; 32]);
    let key = derive_symmetric_key(&client_nonce, &server_nonce);
    let mut channel = SecureChannel::new(&client_nonce, &server_nonce);

    // 3) Client signs a write request; server verifies sequence + signature.
    let payload = b"write node 1 = online";
    let (seq, sig) = channel.sign_message(payload);
    assert!(channel.verify_message(seq, payload, &sig), "server must accept a fresh, in-order message");

    // 4) Replay / out-of-order is rejected (monotonic receive sequence).
    let replay = channel.verify_message(seq, payload, &sig);
    assert!(!replay, "replayed sequence number must be rejected");
    println!("secure-channel round trip OK (key = {} bytes, seq = {seq})", key.len());

    // 5) Apply the write the client intended.
    space.write(1, b"online".to_vec());
    assert_eq!(space.read(1), Some(&b"online"[..]));
    println!("node 1 now = {:?}", String::from_utf8_lossy(space.read(1).unwrap()));
}
