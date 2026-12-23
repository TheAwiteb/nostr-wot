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
let node1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
let node2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
let node3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
let node4 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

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

## License

Licensed under the MIT license for more details see `LICENSE` file or <http://opensource.org/licenses/MIT>.

[`flate2`]: https://github.com/rust-lang/flate2-rs
