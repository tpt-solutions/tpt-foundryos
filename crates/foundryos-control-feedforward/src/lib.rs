//! Feed-forward controller using digital-twin forecasts to preempt thermal spikes.
//!
//! Because chemical processes have large thermal inertia, feedback alone reacts too
//! late: by the time the sensor shows the reactor is too hot, the exotherm has already
//! committed the plant to a trip. This controller asks the [`foundryos_digital_twin`]
//! what *will* happen if the current command is applied, and pre-emptively raises
//! coolant flow (and trims voltage) so the trajectory never reaches the limit.

use foundryos_control_core::{ControlOutput, Setpoint};
use foundryos_digital_twin::DigitalTwin;
use foundryos_units::{MassFlow, Pressure, Temperature, Voltage};

/// A feed-forward controller that wraps a baseline PID law with a twin-driven,
/// preemptive coolant trim.
pub struct FeedForwardController {
    twin: DigitalTwin,
    /// Forecast horizon (steps) used for the preemptive check.
    horizon: u64,
    /// Extra coolant flow added when the twin predicts a trip.
    trim_coolant: MassFlow,
    /// Voltage reduction (mV) applied when the twin predicts a trip.
    trim_voltage_mv: i64,
    /// Pressure limit used by the twin prediction.
    max_pressure: Pressure,
    /// Temperature limit used by the twin prediction.
    max_temp: Temperature,
    /// Baseline cell voltage when at setpoint (V * 1000).
    nominal_voltage_mv: i64,
}

impl FeedForwardController {
    /// Build a controller with sane defaults for the simulated reactor.
    pub fn new() -> Self {
        Self {
            twin: DigitalTwin::new(),
            horizon: 1000,
            trim_coolant: MassFlow::from_kg_per_s(2, 0),
            trim_voltage_mv: 800,
            max_pressure: Pressure::from_kpa(900),
            max_temp: Temperature::from_kelvin(2000),
            nominal_voltage_mv: 3000,
        }
    }

    /// Keep the internal twin tracking the plant. Call once per cycle with the command
    /// actually applied last cycle (so the twin advances identically to reality).
    pub fn observe(&mut self, applied_voltage: Voltage, applied_coolant: MassFlow) {
        self.twin.advance(applied_voltage, applied_coolant);
    }

    /// Sync the twin to a freshly measured state (e.g. after a long gap or recovery).
    pub fn resync(&mut self, state: foundryos_physics::ReactorState) {
        self.twin.sync(state);
    }

    /// Forecast the peak pressure/temperature (and trip flag) for an arbitrary command
    /// using the controller's internal twin. Exposed for benchmarking/telemetry.
    pub fn peak_for(
        &self,
        voltage: Voltage,
        coolant: MassFlow,
        horizon: u64,
        limit: Pressure,
    ) -> (bool, Temperature, Pressure) {
        self.twin
            .predict_command_outcome(voltage, coolant, horizon, limit, self.max_temp)
    }

    /// Compute the control command. `measured_temp` is the live reactor temperature.
    ///
    /// The baseline voltage is the nominal setpoint voltage (a simple proportional law
    /// on temperature error); coolant is the setpoint nominal plus a preemptive trim
    /// whenever the twin forecasts that the current plan would breach a limit.
    pub fn control(
        &mut self,
        measured_temp: Temperature,
        setpoint: &Setpoint,
    ) -> ControlOutput {
        // Simple proportional baseline: colder than setpoint -> more heat.
        let error = (setpoint.target_temp.as_kelvin() as f64) - (measured_temp.as_kelvin() as f64);
        let baseline_mv = (self.nominal_voltage_mv as f64 + error * 1.5).clamp(0.0, 6000.0) as i64;
        let baseline_v = Voltage::from_milli_volt(baseline_mv);

        // Ask the twin: if we apply the baseline command over the horizon, do we trip?
        let (would_trip, _peak_t, _peak_p) = self.twin.predict_command_outcome(
            baseline_v,
            setpoint.nominal_coolant,
            self.horizon,
            self.max_pressure,
            self.max_temp,
        );

        if would_trip {
            // Preempt: add coolant and shed voltage before the spike materializes.
            let cooled = MassFlow::from_micro_kg_per_s(
                setpoint
                    .nominal_coolant
                    .as_micro_kg_per_s()
                    .saturating_add(self.trim_coolant.as_micro_kg_per_s()),
            );
            let trimmed_mv = (baseline_mv.saturating_sub(self.trim_voltage_mv)).max(0);
            ControlOutput {
                voltage: Voltage::from_milli_volt(trimmed_mv),
                coolant: cooled,
            }
        } else {
            ControlOutput {
                voltage: baseline_v,
                coolant: setpoint.nominal_coolant,
            }
        }
    }
}

impl Default for FeedForwardController {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preempts_when_twin_forecasts_trip() {
        // A cold reactor with an aggressive (high) setpoint needs max voltage; applied
        // over the horizon that exceeds the pressure limit, so the twin forecasts a trip
        // and feed-forward must preemptively boost coolant.
        let mut c = FeedForwardController::new();
        let sp = Setpoint {
            target_temp: Temperature::from_kelvin(2400),
            nominal_coolant: MassFlow::from_kg_per_s(1, 0),
        };
        let out = c.control(Temperature::from_kelvin(400), &sp);
        assert!(
            out.coolant.as_micro_kg_per_s() > sp.nominal_coolant.as_micro_kg_per_s(),
            "feed-forward should preemptively boost coolant when a trip is forecast"
        );
        // And it should shed voltage relative to the naive proportional baseline (6000mV).
        assert!(out.voltage.as_milli_volt() < 6000, "feed-forward should trim voltage");
    }

    #[test]
    fn nominal_case_uses_baseline_coolant() {
        let mut c = FeedForwardController::new();
        let sp = Setpoint::default();
        let out = c.control(Temperature::from_kelvin(1000), &sp);
        assert_eq!(out.coolant, sp.nominal_coolant);
    }

    /// Regression benchmark: on a thermal-inertia scenario (cold reactor driven to an
    /// aggressive setpoint), the naive feedback-only command trips the pressure limit,
    /// while the twin-driven feed-forward command avoids it.
    #[test]
    fn feedforward_avoid_trip_that_feedback_only_misses() {
        let sp = Setpoint {
            target_temp: Temperature::from_kelvin(2400),
            nominal_coolant: MassFlow::from_kg_per_s(1, 0),
        };
        let measured = Temperature::from_kelvin(400);

        // Feedback-only baseline: proportional law identical to the controller's, but
        // with the nominal coolant and no twin-driven trim.
        let error = (sp.target_temp.as_kelvin() as f64) - (measured.as_kelvin() as f64);
        let feedback_v = Voltage::from_milli_volt((3000.0 + error * 1.5).clamp(0.0, 6000.0) as i64);
        let feedback_coolant = sp.nominal_coolant;

        let mut c = FeedForwardController::new();
        let ff = c.control(measured, &sp);

        let limit = Pressure::from_kpa(900);
        let (fb_trip, _fb_t, fb_peak) = c.peak_for(feedback_v, feedback_coolant, 1000, limit);
        let (ff_trip, _ff_t, ff_peak) = c.peak_for(ff.voltage, ff.coolant, 1000, limit);

        assert!(fb_trip, "feedback-only must be predicted to trip on this scenario");
        assert!(!ff_trip, "feed-forward must avoid the predicted trip");
        assert!(
            ff_peak.as_pa() <= fb_peak.as_pa(),
            "feed-forward peak pressure must be no worse ({} vs {})",
            ff_peak.as_pa(),
            fb_peak.as_pa()
        );
    }
}
#[test]
fn debug_forecast() {
    use foundryos_units::Pressure;
    let c = FeedForwardController::new();
    let sp = Setpoint::default();
    let measured = Temperature::from_kelvin(400);
    let error = (sp.target_temp.as_kelvin() as f64) - (measured.as_kelvin() as f64);
    let feedback_v = Voltage::from_milli_volt((3000.0 + error * 1.5).clamp(0.0, 6000.0) as i64);
    let (trip, _t, peak) = c.peak_for(feedback_v, sp.nominal_coolant, 1000, Pressure::from_kpa(900));
    println!("DEBUG feedback_v={}mv trip={} peak_pa={} nominal={}", feedback_v.as_milli_volt(), trip, peak.as_pa(), sp.nominal_coolant.as_micro_kg_per_s());
    let mut c2 = FeedForwardController::new();
    let ff = c2.control(measured, &sp);
    println!("DEBUG ff_v={} ff_coolant_micro={}", ff.voltage.as_milli_volt(), ff.coolant.as_micro_kg_per_s());
}
