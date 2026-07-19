# Security & Threat Model — FoundryOS Protocol Stacks

This document records the threat model for the two industrial protocol stacks shipped
in FoundryOS:

- **OPC-UA** (`foundryos-opcua`) — external HMI / supervisory access over binary TCP.
- **EtherCAT** (`foundryos-ethercat`) — the transport the *production* Safety Domain
  uses to drive valves/motors on physically separate hardware.

It complements [`SAFETY.md`](./SAFETY.md) (what is formally proven) and
[`ARCHITECTURE.md`](./ARCHITECTURE.md) (domain boundaries).

---

## 1. Trust boundaries

```
            [ Untrusted network ]
   HMI / SCADA --------- OPC-UA ---------> Supervisor (foundryos-supervisor)
                                                |
                                          arbiter (control -> safety -> IO)
                                                |
            [ Trusted real-time field bus ]     |
   Safety PLC ---- EtherCAT frames ----> Valves / Cell drivers / Motors
```

- **OPC-UA boundary** is *untrusted*: any party that can open a TCP connection to the
  supervisor's OPC-UA server is a potential attacker (spoofed HMI, MITM, malformed
  frames). The supervisor must treat every OPC-UA client as hostile.
- **EtherCAT boundary** is *trusted-but-physical*: the wire is inside the plant and is
  assumed to be integrity-protected by being a dedicated, isolated segment. The threat
  here is *faulty/forged frames from a compromised slave or tapped segment*, not a
  network attacker. EtherCAT provides no cryptographic authentication in this
  implementation; physical/network isolation is the control that backs the trust.

The cardinal rule: **a compromise of the OPC-UA side must never let an attacker move a
valve.** Only the Safety Domain (running `foundryos-safety-core`, ideally on separate
hardware) can authorize an actuator write, and it re-checks the *plant state*, not just
the command. See the veto integration test in `foundryos-arbiter`.

---

## 2. OPC-UA secure channel (`Basic256Sha256`)

### What is implemented
- Asymmetric-free *symmetric* session protection: client/server nonces are exchanged
  during `SecureChannel` creation and a single 32-byte symmetric key is derived as
  `SHA256(client_nonce || server_nonce)`.
- Per-message `Hmac<Sha256>` signature over `(seq, payload)`; the receiver enforces a
  **strictly monotonic receive sequence number** so replays and reordered frames are
  rejected.
- Crypto uses vetted RustCrypto primitives (`sha2`, `hmac`) — there is no hand-rolled
  AES or SHA.

### Threats considered
| Threat | Mitigation | Residual risk |
|---|---|---|
| Message tampering | HMAC over payload+seq; verify fails closed | Low (with secret key) |
| Replay / reorder | Monotonic `accept_recv_seq` | Low |
| Forged signature | Verifier only returns `true` for MACs over known (seq,payload) | Low |
| MITM key extraction | Key = `SHA256(clientNonce || serverNonce)`; nonces must be CSPRNG-quality and confidential | **Medium** — nonce transport/confidentiality is out of scope of this crate |
| Malformed frames / parser bugs | `cargo-fuzz` harness on `verify_message` (see `foundryos-opcua/fuzz`) | Low (fuzzed, never panics) |
| Downgrade to no-security | Not implemented; this crate only offers the secure policy | N/A |

### Explicitly out of scope (documented, not silently missing)
- **Asymmetric cert validation / CSR / key exchange** (no X.509 verification yet). The
  symmetric key derivation assumes the nonces reached the peer confidentially.
- **Message encryption** (confidentiality). Only integrity/authentication is provided
  today; payloads are sent in the clear.
- **Session/user authorization** (no role-based access control above the channel).
- **Chunking / large messages**: single-chunk messages only.

These are tracked as limitations; until asymmetric auth + encryption land, the OPC-UA
server must be placed behind a mutually-authenticated TLS terminator or a VPN in any
real deployment, and the supervisor should bind the OPC-UA port only to management
networks.

---

## 3. EtherCAT field bus (`foundryos-ethercat`)

### What is implemented
- AL state machine `INIT → PREOP → SAFEOP → OP` with illegal-transition rejection.
- Cyclic PDO exchange via `SoftwareSlave::exchange`; outputs are only applied while the
  slave is in `Op`.
- Wire `Datagram` decoder with an 8-bit FCS (CRC-8) over address/cmd/index/data; frames
  with a bad FCS are rejected (`decode_datagram` returns `None`).

### Threats considered
| Threat | Mitigation | Residual risk |
|---|---|---|
| Corrupted frame on the wire | CRC-8 FCS checked before accept | Low (accidental corruption) |
| Forged/impersonated slave | Station-address check in `exchange` | **Medium** — no cryptographic auth |
| Malformed frame / parser bug | `cargo-fuzz` harnesses on `decode_datagram` and `slave_exchange` (see `foundryos-ethercat/fuzz`); decoder rejects undersized/over-length buffers without panicking | Low |
| Illegal state transition | `set_state` rejects non-adjacent jumps | Low |
| Command applied in safe state | `exchange` only drives outputs in `Op` | Low |

### Explicitly out of scope
- **No cryptographic authentication or encryption** of EtherCAT frames. Trust rests on
  the physical isolation of the field bus. A tapped segment is a real (if operationally
  harder) attacker.
- **Distributed clocks / jitter bounds** are a deployment/RTOS concern, not the library's.
- **Real slave CoE/SDO mailbox semantics** are simplified.

---

## 4. Fuzzing

Both stacks ship `fuzz/` crates (libfuzzer) excluded from the default workspace build.
They are the untrusted-input harnesses:

- `foundryos-opcua/fuzz` → `verify_message`: arbitrary seq/payload/signature must never
  panic and must only verify signatures the channel itself produced.
- `foundryos-ethercat/fuzz` → `decode_datagram`, `slave_exchange`: arbitrary bytes must
  never panic and bad-FCS frames must be rejected.

Run under nightly: `cargo +nightly fuzz run <target>` from each `fuzz/` directory.

---

## 5. Reporting

Found a vulnerability? Do **not** open a public issue. File a private report per the
repository security policy and include the threat class from the tables above.
