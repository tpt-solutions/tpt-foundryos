//! Benchmark the EtherCAT cyclic PDO exchange cost (the hot path of the master loop).
//!
//! Run with: `cargo bench -p foundryos-ethercat`

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use foundryos_ethercat::{decode_datagram, pdo_datagram, fcs, SlaveState, SoftwareSlave};

fn bench_cycle(c: &mut Criterion) {
    let mut slave = SoftwareSlave::new(1, 0x1234);
    let _ = slave.set_state(SlaveState::PreOp);
    let _ = slave.set_state(SlaveState::SafeOp);
    let _ = slave.set_state(SlaveState::Op);
    let dgram = pdo_datagram(1, 0x00FF);

    c.bench_function("slave_exchange", |b| {
        b.iter(|| {
            let (input, crc) = slave.exchange(black_box(&dgram));
            black_box((input, crc));
        })
    });
}

fn bench_decode(c: &mut Criterion) {
    let d = pdo_datagram(1, 0x00FF);
    let mut buf = Vec::new();
    buf.extend_from_slice(&d.station_address.to_le_bytes());
    buf.push(d.cmd);
    buf.push(d.index);
    buf.push(d.len);
    buf.extend_from_slice(&d.data[..d.len as usize]);
    buf.push(fcs(&d));

    c.bench_function("decode_datagram", |b| {
        b.iter(|| {
            let d = decode_datagram(black_box(&buf));
            black_box(d);
        })
    });
}

criterion_group!(benches, bench_cycle, bench_decode);
criterion_main!(benches);
