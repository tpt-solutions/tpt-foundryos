#![no_std]
#![forbid(unsafe_code)]
//! Formally-verifiable safety state machine for FoundryOS.
//!
//! Exposes the limit model, the valve-lock state machine, watchdog logic, and
//! `evaluate()`. Allocator-free and `unsafe`-free so it can be targeted by Creusot
//! and built for `thumbv7em-none-eabihf`.

// Phase 1 implementation landing here.
