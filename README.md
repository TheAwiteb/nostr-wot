# nostr-wot

A lightweight nostr WoT (Web of Trust) library designed for simplicity and speed.

## Algorithms

Currently, it only supports **dump WoT**, which calculates the difference
between the number of public keys within the source's following hops that
follow the target and the number that mute it.

## Examples

It's straightforward. First, add the public keys and their
relationships, then run the algorithms on them to analyze the Web of Trust
(WoT).

### Dump WoT

```rust
use nostr_wot::{WotGraph, relations::Relation};
use nostr::key::Keys;

let mut graph = WotGraph::new();

// Generate and add public keys as nodes to the graph
// (`Keys::generate` needs the `os-rng` feature of `nostr`)
let node1 = graph.add_node_pkey(Keys::generate().public_key().as_bytes()).unwrap();
let node2 = graph.add_node_pkey(Keys::generate().public_key().as_bytes()).unwrap();
let node3 = graph.add_node_pkey(Keys::generate().public_key().as_bytes()).unwrap();
let node4 = graph.add_node_pkey(Keys::generate().public_key().as_bytes()).unwrap();

// Define the relationships between nodes
graph.add_edge(node1, node2, Relation::Follow).unwrap();
graph.add_edge(node2, node3, Relation::Follow).unwrap();
graph.add_edge(node3, node4, Relation::Follow).unwrap();

// Evaluate the WoT score between node1 and node4 with different hop limits
// With a hop limit of 1, node1 only follows node2 and doesn't reach node4, so the score is 0.
assert_eq!(graph.dump_wot(node1, node4, 1), 0);
// With a hop limit of 2, node2 follows node3, which follows node4, so the score is 1.
assert_eq!(graph.dump_wot(node1, node4, 2), 1);
```

## Import and Export

`nostr-wot` is designed for speed by avoiding a database interface; instead, it
operates directly on the graph structure. In the exported binary format, after
a 32-byte header (nodes capacity, edges capacity, node count and edge count as
little-endian `u64` values), each node is stored as an **8**-byte weight (the
xxHash64 of its public key) and each edge occupies **9** bytes (a **4**-byte
source node index, a **1**-byte relation, and a **4**-byte target node index).

To use `nostr-wot`, you'll need to import your graph into it and export it
for future use. We provide a straightforward API for these operations. While
gzip-compressed bytes are recommended for efficiency, raw bytes are also
supported. The examples below focus on gzip compression for optimal performance.

Note that we leverage [`flate2`]'s Rust-based gzip implementation, ensuring you
don't have to deal with C dependencies, simply compile and run.

### Export

```rust
use std::env::temp_dir;

use nostr_wot::WotGraph;

let graph = WotGraph::new();
let path = temp_dir().join("nostr_wot_export.gz");

// Export the graph as gzip-compressed bytes
let exported_graph = graph.export_gzip().unwrap();
// Export the graph to a gzip-compressed file
graph.export_to_file_gzip(&path).unwrap();

std::fs::remove_file(path).unwrap();
```

### Import

```rust
use std::env::temp_dir;

use nostr_wot::WotGraph;

let path = temp_dir().join("nostr_wot_import.gz");
let exported_graph = WotGraph::new().export_gzip().unwrap();
WotGraph::new().export_to_file_gzip(&path).unwrap();

// Import the graph from gzip-compressed bytes
let graph = WotGraph::import_gzip(&exported_graph).unwrap();
// Import the graph from a gzip-compressed file
let graph = WotGraph::import_from_file_gzip(&path).unwrap();

std::fs::remove_file(path).unwrap();
```

## Benchmark

Criterion benchmarks live in `benches/wot.rs` and run against a graph built
from real Nostr follow and mute list events collected with `nak`.

The data pipeline is:

- `scripts/fetch_nak_data.sh` collects kind 10002 relay list events, discovers
  relays from them, and fetches unencrypted kind 3 follow lists and kind 10000
  mute lists for a root pubkey and its follows into `benches/data/nak/*.jsonl`.
- `scripts/build_nak_graph.sh` uses the `bench-builder` package to build the
  graph from the stored JSONL files into gitignored `.nostr_wot` / `.gz` files.
- `scripts/bench.sh` builds the graph and runs the Criterion benchmarks.

```sh
./scripts/bench.sh
```

### Benchmark graph

- **12,718 users (nodes)**
- **36,355 relations (edges)**: 36,032 `Follow` + 323 `Mute`
- The root follows 64 users.
- **12,653 leaf users**: users with no outgoing follow/mute edges in this
  graph because their lists were not fetched (only the root and its 64 direct
  follows have fetched lists: 65 authors total).
- Memory for the live graph payload:
  - nodes: `12,718 × 16 B = 203,488 B` (~199 KiB)
  - edges: `36,355 × 20 B = 727,100 B` (~710 KiB)
  - total: **930,588 B (~909 KiB)**
- Export header capacities are 16,384 nodes and 65,536 edges, so an imported
  graph reserves about **1.5 MiB** of vector capacity (`16,384 × 16 B` +
  `65,536 × 20 B`) while holding the same 12,718 users and 36,355 relations.
- Export sizes:
  - raw: **428,971 bytes** (~419 KiB)
  - gzip: **186,686 bytes** (~182 KiB)

### Reachability by hop

| Hop | New users reached | Authors with outgoing lists | Leaf users |
|---:|---:|---:|---:|
| 0 (root) | 1 | 1 | 0 |
| 1 | 64 direct follows | 64 | 0 |
| 2 | 12,653 | 0 | 12,653 |
| 3 | 0 | 0 | 12,653 |
| 4 | 0 | 0 | 12,653 |

**Why hops 3 and 4 take the same time as hop 2:** after hop 2, the frontier
contains the 12,653 leaf users, and none has an outgoing follow/mute list in
this graph. Hop 3 scans that leaf frontier and finds no new edges, so the next
frontier is empty and BFS exits; hop 4 never gets any new work. The measured
difference (516.62 µs for hop 2 vs 517.03 µs for hop 4) is within noise.

**Why the graph stops at hop 2:** hop 2 already covers the root's direct
follows plus who those 64 users follow: 12,718 users total. Expanding to hop 3
would mean fetching follow/mute lists for the remaining 12,653 leaf users.
Using the current averages per fetched author (36,032 follows / 65 = ~554.3
follows and 323 mutes / 65 = ~5.0 mutes), that is roughly **7.01M Follow +
62.9k Mute = 7.08M extra relations** before deduplication:

- edge memory alone: `~7.08M × 20 B` ≈ **135 MiB** (vs ~0.9 MiB now)
- raw export alone: `~7.08M × 9 B` ≈ **61 MiB** (vs ~0.4 MiB now)
- hop 4 would add another large expansion on top of that

For most apps, the feed only needs notes from accounts you follow (hop 1) and
accounts your contacts follow (hop 2); that is enough signal for rankings,
recommendations, and WoT scores. Hops 3 and 4 bring in distant
follows-of-follows-of-follows, which are dominated by shared popular accounts,
bot/spam follows, and noisy low-relevance entries while making fetch time,
graph size, import/export, and scoring dramatically more expensive.

### What the benchmarks measure

- `import/raw` — builds the 12,718-user, 36,355-edge graph from the raw
  428,971-byte export.
- `import/gzip` — gunzips the 186,686-byte export and builds the same graph.
- `export/raw` — serializes the same graph into the 428,971-byte raw export.
- `export/gzip` — serializes and gzips the same graph into the 186,686-byte
  export.
- `dump_wot — 1 hop score` — calculates the WoT score (`follows − mutes`) from
  the root to the most-followed target using at most 1 hop; this only walks the
  root's 64 direct follows.
- `dump_wot — 2/3/4 hops score` — same score allowing 2, 3, or 4 following
  hops. At 2 hops it reaches all 12,718 users in the graph; hops 3 and 4 find
  no new outgoing lists because hop-2 users are leaves.
- `neighbors — root's 64 follows` — iterates the root's direct `Follow`
  neighbors.

### Results

Measured on x86_64 Linux with a 12th Gen Intel Core i7-12700H and rustc 1.100.1
(release profile). Times are Criterion's middle estimates. The last column
shows how many times the benchmarked call can complete in one second
(`1 / time`). The benchmark executes each call sequentially on one thread.

| Benchmark | Time | How many times per second (approx.) |
|---|---:|---:|
| `import/raw` | 136.83 µs | ~7,308 |
| `import/gzip` | 2.7324 ms | ~366 |
| `export/raw` | 70.827 µs | ~14,119 |
| `export/gzip` | 21.396 ms | ~46.7 |
| `dump_wot — 1 hop score` | 2.6846 µs | ~372,495 |
| `dump_wot — 2 hops score` | 516.62 µs | ~1,936 |
| `dump_wot — 3 hops score` | 516.72 µs | ~1,935 |
| `dump_wot — 4 hops score` | 517.03 µs | ~1,934 |
| `neighbors — root's 64 follows` | 74.784 ns | ~13.37M |

**AI disclosure:** AI was used to generate the benchmark and to collect the real
data used by it.

## License

Licensed under the MIT license for more details see `LICENSE` file or <http://opensource.org/licenses/MIT>.

[`flate2`]: https://github.com/rust-lang/flate2-rs
