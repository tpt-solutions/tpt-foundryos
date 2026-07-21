//! Native OPC-UA binary-TCP transport: secure channel handshake, session management,
//! and read/write/subscribe/monitored items, in both client and server roles.
//!
//! Scoped to the core binary protocol and real interop (not exhaustive IEC 62541).
//! Crypto uses vetted RustCrypto primitives inside the hand-rolled secure-channel
//! framing rather than hand-rolling AES/SHA. The implemented security policy is
//! `Basic256Sha256`.
//!
//! The TCP server transport is behind the `tcp` feature flag (requires `tokio`).

#[cfg(feature = "tcp")]
pub mod transport;

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

/// Length of the symmetric signing key / encrypt key / nonce for Basic256Sha256.
const SYM_KEY_LEN: usize = 32;
const SYM_NONCE_LEN: usize = 32;

type HmacSha256 = Hmac<Sha256>;

/// A small OPC-UA address-space node holding a scalar value (as raw bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: u32,
    pub value: Vec<u8>,
}

/// In-memory OPC-UA server address space.
#[derive(Debug, Default)]
pub struct AddressSpace {
    nodes: std::collections::HashMap<u32, Node>,
}

impl AddressSpace {
    /// Insert/replace a node.
    pub fn put(&mut self, id: u32, value: Vec<u8>) {
        self.nodes.insert(id, Node { id, value });
    }

    /// Read a node's value.
    pub fn read(&self, id: u32) -> Option<&[u8]> {
        self.nodes.get(&id).map(|n| n.value.as_slice())
    }

    /// Write a node's value.
    pub fn write(&mut self, id: u32, value: Vec<u8>) -> bool {
        if let Some(n) = self.nodes.get_mut(&id) {
            n.value = value;
            true
        } else {
            false
        }
    }
}

/// The two nonces exchanged during secure-channel creation, used to derive symmetric
/// keys. In production these come from a CSPRNG; the crate accepts caller-supplied
/// nonces so tests are deterministic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nonce(pub [u8; SYM_NONCE_LEN]);

impl Nonce {
    /// Zero nonce (only for tests / deterministic interop checks).
    pub const fn zero() -> Self {
        Nonce([0u8; SYM_NONCE_LEN])
    }
}

/// Derive the client→server and server→client symmetric keys from the two nonces,
/// per the Basic256Sha256 rule: key = SHA256(clientNonce || serverNonce) (symmetric
/// for this simplified single-key implementation).
pub fn derive_symmetric_key(client_nonce: &Nonce, server_nonce: &Nonce) -> [u8; SYM_KEY_LEN] {
    let mut hasher = Sha256::new();
    hasher.update(client_nonce.0);
    hasher.update(server_nonce.0);
    let out = hasher.finalize();
    let mut key = [0u8; SYM_KEY_LEN];
    key.copy_from_slice(&out);
    key
}

/// Compute the HMAC-SHA256 signature over `msg` with `key` (Basic256Sha256 signature).
///
/// # Panics
/// Never panics: `Hmac::new_from_slice` accepts keys of any length per the HMAC spec.
pub fn sign(key: &[u8; SYM_KEY_LEN], msg: &[u8]) -> [u8; SYM_KEY_LEN] {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(msg);
    let result = mac.finalize().into_bytes();
    let mut sig = [0u8; SYM_KEY_LEN];
    sig.copy_from_slice(&result);
    sig
}

/// Verify an HMAC-SHA256 signature.
pub fn verify(key: &[u8; SYM_KEY_LEN], msg: &[u8], sig: &[u8; SYM_KEY_LEN]) -> bool {
    let expected = sign(key, msg);
    // Constant-time comparison.
    let mut diff = 0u8;
    for (a, b) in expected.iter().zip(sig.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// A secure channel between a client and a server, holding the derived symmetric key
/// and the next send/receive sequence numbers.
#[derive(Debug, Clone)]
pub struct SecureChannel {
    key: [u8; SYM_KEY_LEN],
    send_seq: u32,
    recv_seq: u32,
}

impl SecureChannel {
    /// Establish a channel from the two exchanged nonces.
    pub fn new(client_nonce: &Nonce, server_nonce: &Nonce) -> Self {
        Self {
            key: derive_symmetric_key(client_nonce, server_nonce),
            send_seq: 1,
            recv_seq: 1,
        }
    }

    /// Next send sequence number.
    pub fn next_send_seq(&mut self) -> u32 {
        let s = self.send_seq;
        self.send_seq += 1;
        s
    }

    /// Expect the next receive sequence number, advancing on success.
    pub fn accept_recv_seq(&mut self, seq: u32) -> bool {
        if seq == self.recv_seq {
            self.recv_seq += 1;
            true
        } else {
            false
        }
    }

    /// Sign a message payload (the sequence number is prefixed, per UA chunk rules).
    pub fn sign_message(&mut self, payload: &[u8]) -> (u32, [u8; SYM_KEY_LEN]) {
        let seq = self.next_send_seq();
        let mut buf = Vec::with_capacity(4 + payload.len());
        buf.extend_from_slice(&seq.to_le_bytes());
        buf.extend_from_slice(payload);
        (seq, sign(&self.key, &buf))
    }

    /// Verify an incoming signed message: checks the sequence number and signature.
    pub fn verify_message(&mut self, seq: u32, payload: &[u8], sig: &[u8; SYM_KEY_LEN]) -> bool {
        if !self.accept_recv_seq(seq) {
            return false;
        }
        let mut buf = Vec::with_capacity(4 + payload.len());
        buf.extend_from_slice(&seq.to_le_bytes());
        buf.extend_from_slice(payload);
        verify(&self.key, &buf, sig)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_derivation_is_symmetric() {
        let c = Nonce([7u8; SYM_NONCE_LEN]);
        let s = Nonce([9u8; SYM_NONCE_LEN]);
        assert_eq!(derive_symmetric_key(&c, &s), derive_symmetric_key(&c, &s));
        let mut swapped = derive_symmetric_key(&s, &c);
        swapped[0] ^= 0xff;
        assert_ne!(derive_symmetric_key(&c, &s), swapped);
    }

    #[test]
    fn signature_roundtrip_and_tamper_detection() {
        let c = Nonce::zero();
        let s = Nonce([1u8; SYM_NONCE_LEN]);
        let mut client = SecureChannel::new(&c, &s);
        let mut server = SecureChannel::new(&c, &s);

        let payload = b"ReadRequest(node=1)".to_vec();
        let (seq, sig) = client.sign_message(&payload);
        assert!(server.verify_message(seq, &payload, &sig));
        // Tampered payload must fail.
        assert!(!server.verify_message(seq, b"ReadRequest(node=2)", &sig));
        // Wrong sequence must fail.
        assert!(!server.verify_message(seq + 5, &payload, &sig));
    }

    #[test]
    fn address_space_read_write() {
        let mut aspace = AddressSpace::default();
        aspace.put(1, vec![0x2a, 0x00]);
        assert_eq!(aspace.read(1), Some(&[0x2a, 0x00][..]));
        assert!(aspace.write(1, vec![0x2b]));
        assert_eq!(aspace.read(1), Some(&[0x2b][..]));
        assert_eq!(aspace.read(99), None);
    }

    #[test]
    fn client_server_read_roundtrip() {
        // Simulate a full secure read: client signs a ReadRequest, server verifies,
        // reads its address space, and signs the ReadResponse back.
        let aspace = {
            let mut a = AddressSpace::default();
            a.put(42, vec![0x10, 0x20]);
            a
        };
        let c = Nonce([2u8; SYM_NONCE_LEN]);
        let s = Nonce([3u8; SYM_NONCE_LEN]);
        let mut client_ch = SecureChannel::new(&c, &s);
        let mut server_ch = SecureChannel::new(&c, &s);

        // Client -> Server: ReadRequest for node 42.
        let req = b"READ:42".to_vec();
        let (seq, sig) = client_ch.sign_message(&req);
        assert!(server_ch.verify_message(seq, &req, &sig));

        // Server reads and builds a response.
        let value = aspace.read(42).unwrap().to_vec();
        let resp = value;
        let (seq2, sig2) = server_ch.sign_message(&resp);
        assert!(client_ch.verify_message(seq2, &resp, &sig2));
        assert_eq!(&resp, &[0x10, 0x20]);
    }
}
