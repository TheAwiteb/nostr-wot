use std::{
    fs,
    hint::black_box,
    path::{Path, PathBuf},
};

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use nostr_wot::{WotGraph, relations::Relation};
use petgraph::{Direction, graph::NodeIndex};

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("benches/data")
}

fn read_fixture(name: &str) -> Vec<u8> {
    let path = data_dir().join(name);
    fs::read(&path).unwrap_or_else(|err| {
        panic!(
            "failed to read {}: {err}. Run `./scripts/build_nak_graph.sh` first",
            path.display()
        )
    })
}

fn load_graph() -> WotGraph {
    WotGraph::import(&read_fixture("root_wot.nostr_wot")).expect("valid benchmark graph")
}

fn bench_import(c: &mut Criterion) {
    let raw = read_fixture("root_wot.nostr_wot");
    let gzip = read_fixture("root_wot.nostr_wot.gz");

    let mut group = c.benchmark_group("import");
    group.bench_function("raw", |b| {
        b.iter(|| {
            black_box(WotGraph::import(black_box(&raw)).expect("valid benchmark graph"));
        });
    });
    group.bench_function("gzip", |b| {
        b.iter(|| {
            black_box(WotGraph::import_gzip(black_box(&gzip)).expect("valid benchmark graph"));
        });
    });
    group.finish();
}

fn bench_export(c: &mut Criterion) {
    let graph = load_graph();

    let mut group = c.benchmark_group("export");
    group.bench_function("raw", |b| {
        b.iter(|| black_box(graph.export().expect("export succeeds")));
    });
    group.bench_function("gzip", |b| {
        b.iter(|| black_box(graph.export_gzip().expect("gzip export succeeds")));
    });
    group.finish();
}

fn bench_dump_wot(c: &mut Criterion) {
    let graph = load_graph();
    let source = NodeIndex::new(0);

    let target = {
        let inner = graph.inner();
        let mut follower_counts = vec![0usize; inner.node_count()];
        for edge in inner.raw_edges() {
            if edge.weight == Relation::Follow as u8 {
                follower_counts[edge.target().index()] += 1;
            }
        }
        follower_counts
            .iter()
            .enumerate()
            .max_by_key(|(_, count)| **count)
            .map(|(index, _)| index)
            .expect("graph has nodes")
    };
    let target = NodeIndex::new(target);

    let mut group = c.benchmark_group("dump_wot");
    for max_hops in [1u8, 2, 3, 4] {
        let label = if max_hops == 1 {
            "1_hop_score".to_owned()
        } else {
            format!("{max_hops}_hops_score")
        };
        group.bench_with_input(
            BenchmarkId::from_parameter(label),
            &max_hops,
            |b, &max_hops| {
                b.iter(|| black_box(graph.dump_wot(source, target, max_hops)));
            },
        );
    }
    group.finish();
}

fn bench_neighbors(c: &mut Criterion) {
    let graph = load_graph();
    let source = NodeIndex::new(0);

    let mut group = c.benchmark_group("neighbors");
    group.bench_function("root_follows", |b| {
        b.iter(|| {
            let count = graph
                .neighbors(source, Relation::Follow, Direction::Outgoing)
                .count();
            black_box(count)
        });
    });
    group.finish();
}

criterion_group!(
    benches,
    bench_import,
    bench_export,
    bench_dump_wot,
    bench_neighbors
);
criterion_main!(benches);
