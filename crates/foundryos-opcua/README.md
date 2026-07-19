# foundryos-opcua

A native Rust OPC-UA binary-TCP transport: secure channel handshake, session
management, and read/write/subscribe/monitored items, in both client and server roles.
The supervisor hosts an OPC-UA server for external HMI. Scoped to the core binary
protocol + real interop, not exhaustive IEC 62541 coverage. Crypto uses vetted
RustCrypto primitives inside the hand-rolled secure-channel framing.
