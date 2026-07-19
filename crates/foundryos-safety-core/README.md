# foundryos-safety-core

The formally-verifiable safety state machine: limit model, valve-lock state machine,
watchdog, and `evaluate()`. `#![no_std]`, `#![forbid(unsafe_code)]`, allocator-free.
This is the crate with hardware-level override authority. Proven invariants live in
`foundryos-safety-proofs` (Creusot) and are summarized in the repo `SAFETY.md`.
