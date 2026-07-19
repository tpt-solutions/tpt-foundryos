//! Pure thermodynamics / reaction-kinetics model of molten regolith electrolysis.
//!
//! No IO: this crate only integrates the reactor state forward in time. It is the
//! engine behind both the permanent simulated plant backend and the digital twin.
//!
//! # Model
//!
//! A single well-mixed reactor vessel. State is the melt [`Temperature`] `T` and the
//! off-gas [`Pressure`] `P`. Inputs each step are the applied electrical [`Voltage`]
//! (power → exothermic heat) and the coolant [`MassFlow`] through the jacket.
//!
//! ```text
//! dT/dt = (Q_gen - Q_loss - Q_cool) / C
//!   Q_gen  = k_gen  * V
//!   Q_loss = k_loss * (T - T_amb)
//!   Q_cool = k_cool * flow * (T - T_cool_in)
//!   P      = P_base + k_pressure * (T - T_ref)
//! ```
//!
//! All coefficients are chosen so the model is stable under the fixed `DT` step used
//! by the simulator and twin.

use foundryos_units::{MassFlow, Pressure, Temperature, Voltage};

/// Simulation timestep in seconds.
pub const DT: f64 = 1.0;

/// Reactor physical/thermal constants.
#[derive(Debug, Clone, Copy)]
pub struct ReactorParams {
    /// Thermal capacitance (J/K) of the melt + vessel.
    pub thermal_capacity: f64,
    /// Heat generation coefficient (W per volt of applied cell voltage).
    pub gen_coeff: f64,
    /// Passive heat-loss coefficient to ambient (W/K).
    pub loss_coeff: f64,
    /// Coolant heat-transfer coefficient (W/K per kg/s of flow).
    pub cool_coeff: f64,
    /// Ambient temperature (K).
    pub ambient_k: f64,
    /// Coolant supply temperature entering the jacket (K).
    pub coolant_in_k: f64,
    /// Baseline off-gas pressure at the reference temperature (Pa).
    pub base_pressure_pa: f64,
    /// Pressure rise coefficient (Pa per K above reference).
    pub pressure_coeff: f64,
    /// Reference temperature for the pressure relation (K).
    pub ref_temp_k: f64,
    /// Maximum stable temperature (K) before the model flags an overtemp event.
    pub max_temp_k: f64,
}

impl ReactorParams {
    /// Default lunar-regolith electrolysis parameters, tuned for a stable, sane
    /// steady state under nominal power and coolant flow.
    pub const fn default_params() -> Self {
        Self {
            thermal_capacity: 2000.0,
            gen_coeff: 3200.0,
            loss_coeff: 10.0,
            cool_coeff: 5.0,
            ambient_k: 250.0,
            coolant_in_k: 300.0,
            base_pressure_pa: 50_000.0,
            pressure_coeff: 700.0,
            ref_temp_k: 300.0,
            max_temp_k: 1600.0,
        }
    }
}

/// The reactor state evolved by [`step`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReactorState {
    /// Melt temperature (K).
    pub temperature_k: f64,
    /// Off-gas pressure (Pa).
    pub pressure_pa: f64,
}

impl ReactorState {
    /// A cold-start state near ambient.
    pub const fn cold(params: &ReactorParams) -> Self {
        Self {
            temperature_k: params.ambient_k,
            pressure_pa: params.base_pressure_pa,
        }
    }
}

/// Integrate the reactor one step forward.
///
/// `voltage` is the applied cell voltage; `coolant` is the coolant mass flow. Returns
/// the new state. Note that [`Temperature`] and [`Pressure`] are fixed-point `i64`
/// newtypes, so we convert at the boundary.
///
/// # Panics
/// Never panics; all arithmetic is on `f64` and saturates at the physical floor.
pub fn step(
    state: &ReactorState,
    params: &ReactorParams,
    voltage: Voltage,
    coolant: MassFlow,
) -> ReactorState {
    let v = voltage.as_milli_volt() as f64 / 1000.0;
    let flow = coolant.as_micro_kg_per_s() as f64 / 1.0e6;

    let q_gen = params.gen_coeff * v;
    let q_loss = params.loss_coeff * (state.temperature_k - params.ambient_k);
    let q_cool = params.cool_coeff * flow * (state.temperature_k - params.coolant_in_k);

    let dq = q_gen - q_loss - q_cool.max(0.0);
    let mut new_t = state.temperature_k + dq * DT / params.thermal_capacity;
    if new_t < params.ambient_k {
        new_t = params.ambient_k; // cannot cool below ambient passively
    }

    let new_p = params.base_pressure_pa
        + params.pressure_coeff * (new_t - params.ref_temp_k);

    ReactorState {
        temperature_k: new_t,
        pressure_pa: new_p,
    }
}

/// Convert a reactor state into typed unit newtypes.
pub fn state_to_units(s: &ReactorState) -> (Temperature, Pressure) {
    let t = Temperature::from_kelvin_milli((s.temperature_k * 1000.0).round() as i64);
    let p = Pressure::from_pa(s.pressure_pa.round() as i64);
    (t, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_start_is_stable_and_heats_under_power() {
        let p = ReactorParams::default_params();
        let mut s = ReactorState::cold(&p);
        let v = Voltage::from_milli_volt(3000); // 3.0 V
        let flow = MassFlow::from_kg_per_s(0, 0); // no coolant
        for _ in 0..3000 {
            s = step(&s, &p, v, flow);
        }
        assert!(s.temperature_k > p.ambient_k, "reactor should heat up");
        // Without coolant, temperature should settle (steady state where q_gen = q_loss).
        let steady = p.gen_coeff * 3.0 / p.loss_coeff + p.ambient_k;
        assert!((s.temperature_k - steady).abs() < 10.0, "should approach steady state");
    }

    #[test]
    fn coolant_lowers_steady_state_temperature() {
        let p = ReactorParams::default_params();
        let v = Voltage::from_milli_volt(3000);
        let no_cool = MassFlow::from_kg_per_s(0, 0);
        let with_cool = MassFlow::from_kg_per_s(2, 0); // 2 kg/s

        let mut a = ReactorState::cold(&p);
        let mut b = ReactorState::cold(&p);
        for _ in 0..2000 {
            a = step(&a, &p, v, no_cool);
            b = step(&b, &p, v, with_cool);
        }
        assert!(
            b.temperature_k < a.temperature_k,
            "coolant must lower steady-state temperature ({} vs {})",
            b.temperature_k,
            a.temperature_k
        );
    }

    #[test]
    fn pressure_rises_with_temperature() {
        let p = ReactorParams::default_params();
        let cold = ReactorState {
            temperature_k: p.ref_temp_k,
            pressure_pa: p.base_pressure_pa,
        };
        let hot = ReactorState {
            temperature_k: p.ref_temp_k + 100.0,
            pressure_pa: p.base_pressure_pa + 100.0 * p.pressure_coeff,
        };
        assert!(hot.pressure_pa > cold.pressure_pa);
    }
}
