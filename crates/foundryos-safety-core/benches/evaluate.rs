//! Benchmark the latency of a single `SafetyMachine::evaluate()` decision.
//!
//! Run with: `cargo bench -p foundryos-safety-core`

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use foundryos_io_core::Sample;
use foundryos_safety_core::{Limit, Limits, SafetyMachine};
use foundryos_types::{ProposedCommand, TagId};
use foundryos_units::{Pressure, Temperature, Voltage};

fn bench_evaluate(c: &mut Criterion) {
    let mut limits = Limits::new();
    limits
        .add(Limit {
            tag: TagId(1),
            min_pressure: Pressure::from_kpa(0),
            max_pressure: Pressure::from_kpa(2000),
            min_temp: Temperature::from_kelvin(0),
            max_temp: Temperature::from_kelvin(2000),
        })
        .unwrap();

    let mut machine = SafetyMachine::new();
    let proposed = ProposedCommand {
        tag: TagId(1),
        pressure: None,
        temperature: None,
        flow: None,
        voltage: Some(Voltage::from_milli_volt(3000)),
    };
    let live = [
        (TagId(1), Sample::Pressure(Pressure::from_kpa(300))),
        (TagId(1), Sample::Temperature(Temperature::from_kelvin(800))),
    ];

    c.bench_function("evaluate", |b| {
        b.iter(|| {
            let (v, d) = machine.evaluate(black_box(&proposed), black_box(&live), black_box(&limits));
            black_box((v, d));
        })
    });
}

criterion_group!(benches, bench_evaluate);
criterion_main!(benches);
