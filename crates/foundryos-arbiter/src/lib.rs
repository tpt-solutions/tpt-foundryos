//! Dev/sim-topology arbitration: control proposes -> safety evaluates -> approved
//! writes reach IO. The only crate depending on both `safety-core` and `control-core`.
//!
//! In production, safety evaluation happens on separate hardware over EtherCAT; this
//! monolith is a development/CI stand-in.

// Phase 2 implementation landing here.
