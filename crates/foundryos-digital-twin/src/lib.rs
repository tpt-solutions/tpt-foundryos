//! Continuous forward-prediction of plant state over [`foundryos_physics`].
//!
//! The digital twin integrates the same reactor model as the simulated plant, but
//! runs it *forward in time* from the current estimated state to predict the outcome
//! of control actions before they are applied. This is the basis for feed-forward
//! control: it lets the controller see the thermodynamic trajectory and preempt a
//! thermal spike instead of reacting after the fact.

use foundryos_physics::{state_to_units, step, ReactorParams, ReactorState};
use foundryos_units::{MassFlow, Pressure, Temperature, Voltage};

/// A single predicted sample along the forecast horizon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PredictionPoint {
    /// Steps from "now" this point represents.
    pub step: u64,
    pub temperature: Temperature,
    pub pressure: Pressure,
    /// Raw model temperature (K) for callers that want it.
    pub temperature_k: f64,
}

/// The digital twin: maintains an estimated reactor state and projects it forward.
pub struct DigitalTwin {
    params: ReactorParams,
    state: ReactorState,
}

impl DigitalTwin {
    /// Create a twin at cold start with the default reactor parameters.
    pub fn new() -> Self {
        let params = ReactorParams::default_params();
        Self {
            params,
            state: ReactorState::cold(&params),
        }
    }

    /// Create a twin seeded from a known state (e.g. synced from live telemetry).
    pub fn from_state(state: ReactorState) -> Self {
        Self {
            params: ReactorParams::default_params(),
            state,
        }
    }

    /// Current estimated state.
    pub fn state(&self) -> &ReactorState {
        &self.state
    }

    /// Sync the twin's internal estimate to a freshly observed state.
    pub fn sync(&mut self, state: ReactorState) {
        self.state = state;
    }

    /// Project the plant forward `horizon` steps under a constant command
    /// (`voltage`, `coolant`), without mutating the twin's own state.
    pub fn predict(&self, voltage: Voltage, coolant: MassFlow, horizon: u64) -> Vec<PredictionPoint> {
        let mut s = self.state;
        let mut out = Vec::with_capacity(horizon as usize);
        for step_i in 1..=horizon {
            s = step(&s, &self.params, voltage, coolant);
            let (t, p) = state_to_units(&s);
            out.push(PredictionPoint {
                step: step_i,
                temperature: t,
                pressure: p,
                temperature_k: s.temperature_k,
            });
        }
        out
    }

    /// Predict the outcome of applying `voltage`/`coolant` over `horizon` steps and
    /// report whether the trajectory would breach `max_pressure` or `max_temp`.
    ///
    /// Returns `(would_trip, peak_temperature, peak_pressure)`.
    pub fn predict_command_outcome(
        &self,
        voltage: Voltage,
        coolant: MassFlow,
        horizon: u64,
        max_pressure: Pressure,
        max_temp: Temperature,
    ) -> (bool, Temperature, Pressure) {
        let traj = self.predict(voltage, coolant, horizon);
        let mut would_trip = false;
        let mut peak_t = Temperature::from_kelvin(0);
        let mut peak_p = Pressure::from_pa(0);
        for pt in &traj {
            if pt.temperature > peak_t {
                peak_t = pt.temperature;
            }
            if pt.pressure > peak_p {
                peak_p = pt.pressure;
            }
            if pt.pressure.as_pa() > max_pressure.as_pa() || pt.temperature.as_kelvin() > max_temp.as_kelvin() {
                would_trip = true;
            }
        }
        (would_trip, peak_t, peak_p)
    }

    /// Advance the twin's own estimate one step under the given command (call this each
    /// control cycle to keep the twin tracking reality).
    pub fn advance(&mut self, voltage: Voltage, coolant: MassFlow) {
        self.state = step(&self.state, &self.params, voltage, coolant);
    }
}

impl Default for DigitalTwin {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predict_forecasts_rising_temperature_under_power() {
        let twin = DigitalTwin::new();
        let traj = twin.predict(Voltage::from_milli_volt(3000), MassFlow::from_kg_per_s(0, 0), 200);
        assert_eq!(traj.len(), 200);
        // Temperature should rise monotonically toward steady state.
        assert!(traj[199].temperature_k > traj[0].temperature_k);
    }

    #[test]
    fn predict_command_outcome_flags_trip() {
        let twin = DigitalTwin::new();
        // A huge voltage with no coolant should eventually exceed a 900 kPa limit.
        let (would_trip, _t, _p) = twin.predict_command_outcome(
            Voltage::from_milli_volt(8000),
            MassFlow::from_kg_per_s(0, 0),
            1000,
            Pressure::from_kpa(900),
            Temperature::from_kelvin(5000),
        );
        assert!(would_trip, "high power / no coolant must be predicted to trip");
    }

    #[test]
    fn safe_command_does_not_trip() {
        let twin = DigitalTwin::new();
        let (would_trip, _t, _p) = twin.predict_command_outcome(
            Voltage::from_milli_volt(3000),
            MassFlow::from_kg_per_s(1, 0),
            500,
            Pressure::from_kpa(900),
            Temperature::from_kelvin(5000),
        );
        assert!(!would_trip);
    }
}
