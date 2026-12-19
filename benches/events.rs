use criterion::{Criterion, criterion_group, criterion_main};
use hmac::{Hmac, Mac};
use instaflow::prelude::*;
use sha2::Sha256;
use std::hint::black_box;
fn bench(c: &mut Criterion) {
    let api = InstaFlow::new("v27.0", "10", "test").unwrap();
    let b=br#"{"object":"instagram","entry":[{"id":"10","changes":[{"field":"comments","value":{"id":"99","from":{"id":"20"},"text":"QUERO!"}}]}]}"#;
    let mut h = Hmac::<Sha256>::new_from_slice(b"test").unwrap();
    h.update(b);
    let sig = format!("sha256={}", hex::encode(h.finalize().into_bytes()));
    let event = api.events("test", &sig, b).unwrap().remove(0);
    c.bench_function("json", |x| {
        x.iter(|| serde_json::from_slice::<serde_json::Value>(black_box(b)).unwrap())
    });
    c.bench_function("verify_parse_dispatch", |x| {
        x.iter(|| api.events("test", &sig, black_box(b)).unwrap())
    });
    c.bench_function("keyword", |x| x.iter(|| event.matches(black_box("quero"))));
    c.bench_function("rule_decode_validate", |x| {
        x.iter(|| {
            Automation::from_json(black_box(include_str!("../examples/catalog.json"))).unwrap()
        })
    });
}
criterion_group!(benches, bench);
criterion_main!(benches);
