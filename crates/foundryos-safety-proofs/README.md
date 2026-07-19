# foundryos-safety-proofs

Creusot contracts and proofs over `foundryos-safety-core`'s public API. This crate is
**nightly-only** and **never published** (`publish = false`); it is excluded from the
workspace default-members so it never blocks stable-Rust builds or CI for the rest of
the workspace. The proven invariants (valve-lock, verdict monotonicity, overflow
freedom, watchdog validity) are summarized in the repo `SAFETY.md`.
