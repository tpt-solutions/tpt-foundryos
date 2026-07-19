//! Benchmark the per-step cost of the reactor physics integration.
//!
//! Run with: `cargo bench -p foundryos-physics`

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use foundryos_physics::{step, ReactorParams, ReactorState};
use foundryos_units::{MassFlow, Voltage};

fn bench_physics_step(c: &mut Criterion) {
    let params = ReactorParams::default_params();
    let state = ReactorState::cold(&params);
    let v = Voltage::from_milli_volt(3000);
    let flow = MassFlow::from_kg_per_s(1, 0);

    c.bench_function("reactor_step", |b| {
        b.iter(|| {
            let s = step(black_box(&state), black_box(&params), black_box(v), black_box(flow));
            black_box(s);
        })
    });
}

criterion_group!(benches, bench_physics_step);
criterion_main!(benches);
