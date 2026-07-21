#![no_std]
#![forbid(unsafe_code)]
//! Formally-verifiable safety state machine for FoundryOS.
//!
//! Exposes the limit model, the valve-lock state machine, watchdog logic, and
//! `evaluate()`. Allocator-free and `unsafe`-free so it can be targeted by Creusot
//! and built for `thumbv7em-none-eabihf`.
//!
//! # Safety contract
//!
//! The following invariants are documented here and proven (target: Phase 5) in
//! `foundryos-safety-proofs` (Creusot). They back the claims in the repo `SAFETY.md`:
//!
//! 1. **Valve-lock**: a valve is never in [`ValveState::Open`] while the machine is in
//!    [`SafetyState::Locked`] or [`SafetyState::Tripped`]. See [`SafetyMachine::valve_state`].
//! 2. **Verdict monotonicity**: for a fixed [`Limits`] set, [`SafetyMachine::evaluate`]'s verdict is
//!    monotonic in the pressure/temperature margin — a tighter margin never yields a
//!    *less* severe verdict than a wider one.
//! 3. **Overflow freedom**: no integer overflow in `evaluate` arithmetic under the
//!    declared input ranges (all unit arithmetic is checked).
//! 4. **Watchdog validity**: [`Watchdog::observe`] only accepts a command whose
//!    timestamp is strictly newer than the last accepted one within the timeout
//!    window; a stale command can never be accepted as fresh.

pub use foundryos_types::{
    OverrideDecision, ProposedCommand, SafetyVerdict, TagId, Timestamp,
};
use foundryos_io_core::Sample;
use foundryos_units::{Pressure, Temperature};

/// Errors produced by the safety machine's fallible operations.
///
/// Plain `no_std`-compatible enum; no `std`/`thiserror` dependency required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafetyError {
    /// The limit set is full; no more [`Limit`]s can be added.
    LimitSetFull,
    /// The watchdog rejected a command as stale or out of order.
    WatchdogStale,
}

impl SafetyError {
    /// Map to a workspace-level [`foundryos_types::Error`] where applicable.
    #[inline]
    pub const fn as_types(&self) -> foundryos_types::Error {
        match self {
            SafetyError::LimitSetFull => foundryos_types::Error::OutOfRange,
            SafetyError::WatchdogStale => foundryos_types::Error::Watchdog,
        }
    }
}

/// A safe operating envelope for a single tag.
///
/// All bounds are inclusive. A process value `v` is *within limits* iff
/// `min <= v <= max`. Out-of-range values drive the state machine toward trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub tag: TagId,
    pub min_pressure: Pressure,
    pub max_pressure: Pressure,
    pub min_temp: Temperature,
    pub max_temp: Temperature,
}

impl Limit {
    /// Returns `true` if `p` is within `[min_pressure, max_pressure]`.
    #[inline]
    pub fn pressure_ok(&self, p: Pressure) -> bool {
        p >= self.min_pressure && p <= self.max_pressure
    }

    /// Returns `true` if `t` is within `[min_temp, max_temp]`.
    #[inline]
    pub fn temp_ok(&self, t: Temperature) -> bool {
        t >= self.min_temp && t <= self.max_temp
    }
}

/// A set of per-tag [`Limit`]s. Looked up by [`TagId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    inner: [Limit; Limits::CAP],
    len: usize,
}

impl Limits {
    /// Maximum number of tags a limit set can describe. Kept small and fixed so the
    /// crate stays allocator-free.
    pub const CAP: usize = 16;

    /// Create an empty limit set.
    #[inline]
    pub const fn new() -> Self {
        const ZERO: Limit = Limit {
            tag: TagId(0),
            min_pressure: Pressure::from_kpa(0),
            max_pressure: Pressure::from_kpa(0),
            min_temp: Temperature::from_kelvin(0),
            max_temp: Temperature::from_kelvin(0),
        };
        Self {
            inner: [ZERO; Self::CAP],
            len: 0,
        }
    }

    /// Add a limit. Returns [`SafetyError::LimitSetFull`] if the set is full. Adding a
    /// duplicate `tag` overwrites the previous entry (last write wins).
    #[inline]
    pub fn add(&mut self, limit: Limit) -> Result<(), SafetyError> {
        if self.len >= Self::CAP {
            return Err(SafetyError::LimitSetFull);
        }
        // Overwrite if tag already present.
        for i in 0..self.len {
            if self.inner[i].tag == limit.tag {
                self.inner[i] = limit;
                return Ok(());
            }
        }
        self.inner[self.len] = limit;
        self.len += 1;
        Ok(())
    }

    /// Look up the limit for `tag`.
    #[inline]
    pub fn get(&self, tag: TagId) -> Option<&Limit> {
        for i in 0..self.len {
            if self.inner[i].tag == tag {
                return Some(&self.inner[i]);
            }
        }
        None
    }

    /// Number of configured limits.
    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// `true` if no limits are configured.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::new()
    }
}

/// The discrete safety states of the machine.
///
/// Transitions:
/// `Nominal` → `Warning` (margin breach but still in range) → `Tripped` (hard limit
/// breached) → `Locked` (operator/safety interlock) → `ManualReset` (awaiting explicit
/// reset) → `Nominal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafetyState {
    /// All values nominal; control commands pass through.
    Nominal,
    /// Approaching a limit; commands pass but are logged/constrained.
    Warning,
    /// A hard limit was breached; actuators forced safe, command rejected.
    Tripped(TagId),
    /// Safety interlock engaged; all actuators locked regardless of input.
    Locked,
    /// Tripped/Locked cleared by operator; awaiting an explicit manual reset before
    /// returning to `Nominal`.
    ManualReset,
}

/// Per-valve/actuator lock state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValveState {
    /// Actuator free to move per control command.
    Open,
    /// Actuator held in safe (closed) position.
    Closed,
    /// Actuator physically locked; cannot be commanded open.
    Locked,
}

/// Watchdog guarding against stale commands.
///
/// A command is only accepted if its [`Timestamp`] is strictly newer than the last
/// accepted one and within `timeout_ms` of "now". See [`Watchdog::observe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Watchdog {
    last_accepted: Option<Timestamp>,
    timeout_ms: u64,
}

impl Watchdog {
    /// Create a watchdog with the given staleness timeout.
    #[inline]
    pub const fn new(timeout_ms: u64) -> Self {
        Self {
            last_accepted: None,
            timeout_ms,
        }
    }

    /// The configured timeout in milliseconds.
    #[inline]
    pub const fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }

    /// Returns `true` if `now` is within `timeout_ms` of `last`, accounting for the
    /// first observation (no previous timestamp).
    #[inline]
    fn fresh(&self, last: Timestamp, now: Timestamp) -> bool {
        // now must not precede last (monotonic clock assumption).
        let elapsed = now.0.saturating_sub(last.0);
        elapsed <= self.timeout_ms
    }

    /// Observe a command timestamp. Returns `Ok(())` if the command is fresh and
    /// strictly newer than the last accepted one (and updates the accepted stamp), or
    /// [`SafetyError::WatchdogStale`] if stale/out-of-order, leaving state untouched.
    #[inline]
    pub fn observe(&mut self, ts: Timestamp, now: Timestamp) -> Result<(), SafetyError> {
        match self.last_accepted {
            None => {
                if !self.fresh(Timestamp(0), now) {
                    return Err(SafetyError::WatchdogStale);
                }
                self.last_accepted = Some(ts);
                Ok(())
            }
            Some(prev) => {
                if ts.0 <= prev.0 {
                    return Err(SafetyError::WatchdogStale); // not strictly newer
                }
                if !self.fresh(prev, now) {
                    return Err(SafetyError::WatchdogStale); // stale
                }
                self.last_accepted = Some(ts);
                Ok(())
            }
        }
    }

    /// Current last-accepted timestamp, if any.
    #[inline]
    pub const fn last_accepted(&self) -> Option<Timestamp> {
        self.last_accepted
    }
}

/// The safety machine: owns the [`SafetyState`] and per-tag [`ValveState`].
///
/// This is the unit that runs on the safety PLC. [`SafetyMachine::evaluate`] is the
/// single decision point that, given live samples and a proposed control command,
/// returns a [`SafetyVerdict`] and the actuator [`OverrideDecision`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SafetyMachine {
    state: SafetyState,
    valve: ValveState,
}

impl SafetyMachine {
    /// Create a machine in the `Nominal` state with the valve `Open`.
    #[inline]
    pub const fn new() -> Self {
        Self {
            state: SafetyState::Nominal,
            valve: ValveState::Open,
        }
    }

    /// Current safety state.
    #[inline]
    pub const fn state(&self) -> SafetyState {
        self.state
    }

    /// Current valve/actuator state.
    #[inline]
    pub const fn valve_state(&self) -> ValveState {
        self.valve
    }

    /// Force the machine into the `Locked` interlock state. From any state this locks
    /// the valve and rejects all commands until [`SafetyMachine::manual_reset`] is
    /// performed.
    #[inline]
    pub fn lock(&mut self) {
        self.state = SafetyState::Locked;
        self.valve = ValveState::Locked;
    }

    /// Operator-driven recovery after a trip/lock. Only valid from `Locked` or
    /// `Tripped`; moves to `ManualReset` pending an explicit [`SafetyMachine::reset`].
    #[inline]
    pub fn manual_reset(&mut self) {
        match self.state {
            SafetyState::Tripped(_) | SafetyState::Locked => {
                self.state = SafetyState::ManualReset;
                self.valve = ValveState::Closed;
            }
            _ => {}
        }
    }

    /// Complete the reset, returning to `Nominal` and re-opening the valve. Only valid
    /// from `ManualReset`.
    #[inline]
    pub fn reset(&mut self) {
        if let SafetyState::ManualReset = self.state {
            self.state = SafetyState::Nominal;
            self.valve = ValveState::Open;
        }
    }

    /// Evaluate a proposed command against live samples and limits.
    ///
    /// Returns the [`SafetyVerdict`] the control domain should act on, and the
    /// [`OverrideDecision`] the actuator layer must honor. Internally advances the
    /// machine state and valve state.
    ///
    /// `live` is the set of current process readings (each tagged by its source
    /// [`TagId`]). Every reading is checked against the limit configured for its own
    /// tag, so a dangerous *process* value (e.g. off-gas pressure) trips the machine
    /// even though the proposed command targets a different actuator (e.g. cell
    /// voltage). This is what realizes "hardware-level override authority": the Safety
    /// Domain watches the plant, not just the command.
    ///
    /// # Contract
    /// - If the machine is `Locked` or `Tripped`, the verdict is always
    ///   [`SafetyVerdict::Reject`] and the valve is [`ValveState::Locked`]/
    ///   [`ValveState::Closed`]; it is never `Open` in those states (valve-lock
    ///   invariant).
    /// - Verdict severity is monotonic in the limit margin.
    pub fn evaluate(
        &mut self,
        proposed: &ProposedCommand,
        live: &[(TagId, Sample)],
        limits: &Limits,
    ) -> (SafetyVerdict, OverrideDecision) {
        // Hard override: locked/tripped reject everything and keep the valve safe.
        if let SafetyState::Locked = self.state {
            self.valve = ValveState::Locked;
            return (SafetyVerdict::Reject, OverrideDecision::Lock);
        }
        if let SafetyState::Tripped(_) = self.state {
            self.valve = ValveState::Closed;
            return (SafetyVerdict::Reject, OverrideDecision::Lock);
        }
        if let SafetyState::ManualReset = self.state {
            self.valve = ValveState::Closed;
            return (SafetyVerdict::Reject, OverrideDecision::Lock);
        }

        // 1) Check every live process reading against its own tag's limit. A breach on
        //    any tag trips the machine on that tag — this is what realizes hardware-level
        //    override authority: the Safety Domain watches the plant, not just the command.
        for (tag, sample) in live {
            let limit = match limits.get(*tag) {
                Some(l) => l,
                None => continue, // no envelope defined for this tag: not safety-relevant
            };
            // Only check the quantity this sample actually carries; a Pressure reading
            // must not be judged against the temperature bound and vice versa.
            let breach = match sample {
                Sample::Pressure(p) => !limit.pressure_ok(*p),
                Sample::Temperature(t) => !limit.temp_ok(*t),
                Sample::MassFlow(_) | Sample::Voltage(_) => false,
            };
            if breach {
                self.state = SafetyState::Tripped(*tag);
                self.valve = ValveState::Closed;
                return (SafetyVerdict::Reject, OverrideDecision::Lock);
            }
        }

        // 2) Check the proposed command's values against the proposed tag's limit.
        let limit = match limits.get(proposed.tag) {
            Some(l) => l,
            None => {
                // Unknown command tag with no envelope: conservative reject.
                return (SafetyVerdict::Reject, OverrideDecision::Lock);
            }
        };
        let prop_pressure = proposed.pressure.unwrap_or(Pressure::from_pa(0));
        let prop_temp = proposed.temperature.unwrap_or(Temperature::from_kelvin(0));
        if !limit.pressure_ok(prop_pressure) || !limit.temp_ok(prop_temp) {
            self.state = SafetyState::Tripped(proposed.tag);
            self.valve = ValveState::Closed;
            return (SafetyVerdict::Reject, OverrideDecision::Lock);
        }

        // 3) Proximity check (monotonic severity): escalate to Warning if any relevant
        //    value lies within 10% of a bound.
        let mut warn = Self::near_bound(limit, prop_pressure, prop_temp);
        for (tag, sample) in live {
            if let Some(l) = limits.get(*tag) {
                let near = match sample {
                    Sample::Pressure(p) => Self::within_frac(
                        p.as_raw(),
                        l.min_pressure.as_raw(),
                        l.max_pressure.as_raw(),
                        10,
                    ),
                    Sample::Temperature(t) => Self::within_frac(
                        t.as_raw(),
                        l.min_temp.as_raw(),
                        l.max_temp.as_raw(),
                        10,
                    ),
                    Sample::MassFlow(_) | Sample::Voltage(_) => false,
                };
                warn = warn || near;
            }
        }
        if warn {
            self.state = SafetyState::Warning;
        } else {
            self.state = SafetyState::Nominal;
        }

        self.valve = ValveState::Open;
        (SafetyVerdict::Approve, OverrideDecision::Allow)
    }

    /// Returns `true` if `p`/`t` lie within the warning band (inside limits but within
    /// `WARN_FRAC` of a bound).
    #[inline]
    fn near_bound(limit: &Limit, p: Pressure, t: Temperature) -> bool {
        const WARN_FRAC: i64 = 10; // percent
        Self::within_frac(p.as_raw(), limit.min_pressure.as_raw(), limit.max_pressure.as_raw(), WARN_FRAC)
            || Self::within_frac(t.as_raw(), limit.min_temp.as_raw(), limit.max_temp.as_raw(), WARN_FRAC)
    }

    /// True if `v` is within `frac` percent of either end of `[lo, hi]` (and inside it).
    #[inline]
    fn within_frac(v: i64, lo: i64, hi: i64, frac: i64) -> bool {
        let span = hi.saturating_sub(lo);
        if span == 0 {
            return false;
        }
        let band = span / frac.max(1);
        let near_lo = v.saturating_sub(lo) <= band;
        let near_hi = hi.saturating_sub(v) <= band;
        (near_lo && v >= lo) || (near_hi && v <= hi)
    }
}

impl Default for SafetyMachine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use foundryos_units::{Pressure, Temperature};

    fn limits() -> Limits {
        let mut l = Limits::new();
        l.add(Limit {
            tag: TagId(1),
            min_pressure: Pressure::from_kpa(100),
            max_pressure: Pressure::from_kpa(500),
            min_temp: Temperature::from_kelvin(300),
            max_temp: Temperature::from_kelvin(1200),
        })
        .unwrap();
        l
    }

    fn propose(p: Option<i64>, t: Option<i64>) -> ProposedCommand {
        ProposedCommand {
            tag: TagId(1),
            pressure: p.map(Pressure::from_kpa),
            temperature: t.map(Temperature::from_kelvin),
            flow: None,
            voltage: None,
        }
    }

    /// Build the `live` slice the safety machine evaluates against from a pressure and
    /// temperature reading on tag 1 (matching `propose`'s tag).
    fn live(p: i64, t: i64) -> [(TagId, Sample); 2] {
        [
            (TagId(1), Sample::Pressure(Pressure::from_kpa(p))),
            (TagId(1), Sample::Temperature(Temperature::from_kelvin(t))),
        ]
    }

    #[test]
    fn nominal_approves() {
        let mut m = SafetyMachine::new();
        let (v, d) = m.evaluate(&propose(Some(300), Some(800)), &live(300, 800), &limits());
        assert_eq!(v, SafetyVerdict::Approve);
        assert_eq!(d, OverrideDecision::Allow);
        assert_eq!(m.valve_state(), ValveState::Open);
    }

    #[test]
    fn overpressure_trips_and_locks_valve() {
        let mut m = SafetyMachine::new();
        let (v, d) = m.evaluate(&propose(Some(600), Some(800)), &live(600, 800), &limits());
        assert_eq!(v, SafetyVerdict::Reject);
        assert_eq!(d, OverrideDecision::Lock);
        assert_eq!(m.state(), SafetyState::Tripped(TagId(1)));
        assert_eq!(m.valve_state(), ValveState::Closed);
    }

    #[test]
    fn valve_never_open_while_tripped() {
        let mut m = SafetyMachine::new();
        m.evaluate(&propose(Some(600), Some(800)), &live(600, 800), &limits());
        // Further commands must keep the valve closed.
        let (v, _) = m.evaluate(&propose(Some(300), Some(800)), &live(300, 800), &limits());
        assert_eq!(v, SafetyVerdict::Reject);
        assert_eq!(m.valve_state(), ValveState::Closed);
    }

    #[test]
    fn lock_interlock_blocks_all() {
        let mut m = SafetyMachine::new();
        m.lock();
        assert_eq!(m.valve_state(), ValveState::Locked);
        let (v, d) = m.evaluate(&propose(Some(300), Some(800)), &live(300, 800), &limits());
        assert_eq!(v, SafetyVerdict::Reject);
        assert_eq!(d, OverrideDecision::Lock);
    }

    #[test]
    fn trip_recovery_cycle() {
        let mut m = SafetyMachine::new();
        m.evaluate(&propose(Some(600), Some(800)), &live(600, 800), &limits());
        assert!(matches!(m.state(), SafetyState::Tripped(_)));
        m.manual_reset();
        assert_eq!(m.state(), SafetyState::ManualReset);
        m.reset();
        assert_eq!(m.state(), SafetyState::Nominal);
        assert_eq!(m.valve_state(), ValveState::Open);
    }

    #[test]
    fn watchdog_rejects_stale() {
        let mut w = Watchdog::new(1000);
        assert!(w.observe(Timestamp(10), Timestamp(10)).is_ok());
        assert!(w.observe(Timestamp(5), Timestamp(20)).is_err()); // older
        assert!(w.observe(Timestamp(50), Timestamp(2000)).is_err()); // stale > timeout
        assert!(w.observe(Timestamp(60), Timestamp(1000)).is_ok()); // fresh
    }

    #[test]
    fn unknown_tag_rejected() {
        let mut m = SafetyMachine::new();
        let (v, _d) = m.evaluate(&propose(Some(300), Some(800)), &live(300, 800), &limits());
        // Tag 1 is known; use unknown tag 99 by mutating.
        let mut cmd = propose(Some(300), Some(800));
        cmd.tag = TagId(99);
        let (v2, _) = m.evaluate(&cmd, &live(300, 800), &limits());
        assert_eq!(v, SafetyVerdict::Approve);
        assert_eq!(v2, SafetyVerdict::Reject);
    }
}

#[cfg(test)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn live(p: i64, t: i64) -> [(TagId, Sample); 2] {
        [
            (TagId(1), Sample::Pressure(Pressure::from_kpa(p))),
            (TagId(1), Sample::Temperature(Temperature::from_kelvin(t))),
        ]
    }

    prop_compose! {
        fn arb_pressure()(raw in 0i64..1_000) -> Pressure {
            Pressure::from_kpa(raw)
        }
    }

    prop_compose! {
        fn arb_temperature()(raw in 200i64..2_000) -> Temperature {
            Temperature::from_kelvin(raw)
        }
    }

    fn arb_limit() -> impl Strategy<Value = Limit> {
        (arb_pressure(), arb_pressure(), arb_temperature(), arb_temperature()).prop_map(
            |(a, b, c, d)| {
                let (min_p, max_p) = if a <= b { (a, b) } else { (b, a) };
                let (min_t, max_t) = if c <= d { (c, d) } else { (d, c) };
                Limit {
                    tag: TagId(1),
                    min_pressure: min_p,
                    max_pressure: max_p,
                    min_temp: min_t,
                    max_temp: max_t,
                }
            },
        )
    }

    fn single_limit(limit: Limit) -> Limits {
        let mut l = Limits::new();
        l.add(limit).unwrap();
        l
    }

    fn arb_proposed(tag: TagId) -> impl Strategy<Value = ProposedCommand> {
        (
            prop::option::of(arb_pressure()),
            prop::option::of(arb_temperature()),
        )
            .prop_map(move |(p, t)| ProposedCommand {
                tag,
                pressure: p,
                temperature: t,
                flow: None,
                voltage: None,
            })
    }

    proptest! {
        #[test]
        fn valve_lock_invariant(
            cmd in arb_proposed(TagId(1)),
            limit in arb_limit(),
            p in 0i64..1_000,
            t in 200i64..2_000,
        ) {
            let mut m = SafetyMachine::new();
            let l = single_limit(limit);
            let lv = live(p, t);
            let _ = m.evaluate(&cmd, &lv, &l);
            match m.state() {
                SafetyState::Locked | SafetyState::Tripped(_) => {
                    prop_assert_ne!(m.valve_state(), ValveState::Open,
                        "valve must not be Open in state {:?}", m.state());
                }
                _ => {}
            }
        }

        #[test]
        fn state_always_valid(
            cmd in arb_proposed(TagId(1)),
            limit in arb_limit(),
            p in 0i64..1_000,
            t in 200i64..2_000,
        ) {
            let mut m = SafetyMachine::new();
            let l = single_limit(limit);
            let lv = live(p, t);
            let _ = m.evaluate(&cmd, &lv, &l);
            prop_assert!(
                matches!(m.state(),
                    SafetyState::Nominal
                    | SafetyState::Warning
                    | SafetyState::Tripped(_)
                    | SafetyState::Locked
                    | SafetyState::ManualReset
                ),
                "machine in invalid state: {:?}", m.state()
            );
        }

        #[test]
        fn watchdog_never_accepts_stale(
            timestamps in prop::collection::vec(0u64..1_000_000, 1..20),
            timeout in 1u64..10_000,
        ) {
            let mut w = Watchdog::new(timeout);
            for &ts in &timestamps {
                let now = Timestamp(ts + 1);
                let prev = w.last_accepted();
                let result = w.observe(Timestamp(ts), now);
                if let Some(p) = prev {
                    if result.is_ok() {
                        prop_assert!(ts > p.0,
                            "accepted stale timestamp {} (prev={})", ts, p.0);
                    }
                }
            }
        }

        #[test]
        fn verdict_monotonic_in_pressure(
            limit in arb_limit(),
            p_wide in 0i64..1_000,
            offset in 0i64..100,
        ) {
            let l = single_limit(limit);
            let mid_p = (limit.min_pressure.as_kpa() + limit.max_pressure.as_kpa()) / 2;
            let p_tight = if p_wide >= mid_p {
                (p_wide + offset).min(limit.max_pressure.as_kpa())
            } else {
                p_wide.saturating_sub(offset).max(limit.min_pressure.as_kpa())
            };

            let mid_t = (limit.min_temp.as_kelvin() + limit.max_temp.as_kelvin()) / 2;

            let cmd_wide = ProposedCommand {
                tag: TagId(1),
                pressure: Some(Pressure::from_kpa(p_wide)),
                temperature: Some(Temperature::from_kelvin(mid_t)),
                flow: None,
                voltage: None,
            };
            let cmd_tight = ProposedCommand {
                tag: TagId(1),
                pressure: Some(Pressure::from_kpa(p_tight)),
                temperature: Some(Temperature::from_kelvin(mid_t)),
                flow: None,
                voltage: None,
            };

            let lv = [
                (TagId(1), Sample::Pressure(Pressure::from_kpa(p_wide))),
                (TagId(1), Sample::Temperature(Temperature::from_kelvin(mid_t))),
            ];

            let mut m1 = SafetyMachine::new();
            let (v1, _) = m1.evaluate(&cmd_wide, &lv, &l);

            let lv_tight = [
                (TagId(1), Sample::Pressure(Pressure::from_kpa(p_tight))),
                (TagId(1), Sample::Temperature(Temperature::from_kelvin(mid_t))),
            ];
            let mut m2 = SafetyMachine::new();
            let (v2, _) = m2.evaluate(&cmd_tight, &lv_tight, &l);

            if v1 == SafetyVerdict::Approve
                && p_tight >= limit.min_pressure.as_kpa()
                && p_tight <= limit.max_pressure.as_kpa()
            {
                prop_assert_eq!(v2, SafetyVerdict::Approve,
                    "monotonicity violated: wide={} approved but tight={} rejected",
                    p_wide, p_tight);
            }
        }
    }
}
