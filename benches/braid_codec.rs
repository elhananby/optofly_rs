use criterion::{Criterion, criterion_group, criterion_main};

use optofly_rs::braid_publisher::sse::BraidMessage;

use std::hint::black_box;

fn braid_codec(c: &mut Criterion) {
    let json = r#"{"Update":{"obj_id":42,"timestamp":1734351120.105,"frame":10500,"x":0.124,"y":-0.083,"z":0.312,"xvel":0.45,"yvel":-0.12,"zvel":0.03,"n_cameras":4}}"#;

    c.bench_function("decode Update", |b| {
        b.iter(|| serde_json::from_str::<BraidMessage>(black_box(json)).unwrap());
    });
}

criterion_group!(benches, braid_codec);
criterion_main!(benches);
