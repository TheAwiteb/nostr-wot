use nostr::key::Keys;
use petgraph::{Direction, graph::NodeIndex};

use crate::{WotGraph, relations::Relation};

mod export_import {
    use std::io::{self, Cursor, Read};

    use super::*;

    #[test]
    fn empty() {
        let graph = WotGraph::new();
        let exported_graph = graph.export().unwrap();
        drop(graph);

        let graph = WotGraph::import(&exported_graph).unwrap();
        let capacity = graph.inner.capacity();
        assert_eq!(capacity.0, 0);
        assert_eq!(capacity.1, 0);
    }

    #[test]
    fn empty_gzip() {
        let graph = WotGraph::new();
        let exported_graph = graph.export_gzip().unwrap();
        drop(graph);

        let graph = WotGraph::import_gzip(&exported_graph).unwrap();
        let capacity = graph.inner.capacity();
        assert_eq!(capacity.0, 0);
        assert_eq!(capacity.1, 0);
    }

    #[test]
    fn single() {
        let mut graph = WotGraph::new();
        graph.add_node(1).unwrap();
        let exported_graph = graph.export().unwrap();
        drop(graph);

        let graph = WotGraph::import(&exported_graph).unwrap();
        assert_eq!(graph.inner.raw_nodes().len(), 1);
        assert_eq!(graph.inner.raw_edges().len(), 0);
    }

    #[test]
    fn multi_node() {
        let mut graph = WotGraph::new();
        graph.add_node(1).unwrap();
        graph.add_node(2).unwrap();
        graph.add_node(3).unwrap();
        let exported_graph = graph.export().unwrap();
        drop(graph);

        let graph = WotGraph::import(&exported_graph).unwrap();
        assert_eq!(graph.inner.raw_nodes().len(), 3);
        assert_eq!(graph.inner.raw_edges().len(), 0);
    }

    #[test]
    fn with_edges() {
        let mut graph = WotGraph::new();
        graph.add_node(1).unwrap();
        graph.add_node(2).unwrap();
        graph
            .add_edge(node_idx(&graph, 1), node_idx(&graph, 2), Relation::Follow)
            .unwrap();
        let exported_graph = graph.export().unwrap();
        assert_eq!(exported_graph.len(), 32 + 2 * 8 + 9);
        drop(graph);

        let graph = WotGraph::import(&exported_graph).unwrap();
        assert_eq!(graph.inner.raw_nodes().len(), 2);
        assert_eq!(graph.inner.raw_edges().len(), 1);
    }

    #[test]
    fn huge_serialized_capacities_are_bounded() {
        let data = encoded_header(u64::MAX, u64::MAX, 0, 0);
        let graph = WotGraph::import(&data).unwrap();

        assert_eq!(graph.inner.raw_nodes().len(), 0);
        assert_eq!(graph.inner.raw_edges().len(), 0);
        let max_capacity = crate::parser::MAX_PREALLOCATED_CAPACITY;
        assert_eq!(graph.inner.capacity(), (max_capacity, max_capacity));
    }

    #[test]
    fn small_serialized_capacities_are_used_for_preallocation() {
        let data = encoded_header(16, 32, 0, 0);
        let graph = WotGraph::import(&data).unwrap();

        assert_eq!(graph.inner.capacity(), (16, 32));
    }

    #[test]
    fn invalid_relation_is_rejected() {
        let mut data = encoded_header(0, 0, 1, 1);
        data.extend_from_slice(&7u64.to_le_bytes()); // node weight
        data.extend_from_slice(&0u32.to_le_bytes()); // source index
        data.push(u8::MAX); // invalid relation
        data.extend_from_slice(&0u32.to_le_bytes()); // target index

        let err = match WotGraph::import(&data) {
            Ok(_) => panic!("invalid relation should be rejected"),
            Err(err) => err,
        };
        assert!(matches!(
            err,
            crate::error::Error::GraphSerializationError(
                crate::error::GraphSerializationError::InvalidRelation(value)
            ) if value == u8::MAX
        ));
    }

    #[test]
    fn valid_relations_are_imported() {
        for relation in [Relation::Follow, Relation::Mute] {
            let mut data = encoded_header(0, 0, 1, 1);
            data.extend_from_slice(&7u64.to_le_bytes()); // node weight
            data.extend_from_slice(&0u32.to_le_bytes()); // source index
            data.push(relation as u8);
            data.extend_from_slice(&0u32.to_le_bytes()); // target index

            let graph = WotGraph::import(&data).unwrap();
            assert_eq!(graph.inner.raw_edges()[0].weight, relation as u8);
        }
    }

    #[test]
    fn out_of_range_edge_index_is_rejected() {
        let mut data = encoded_header(0, 0, 1, 1);
        data.extend_from_slice(&7u64.to_le_bytes()); // node weight
        data.extend_from_slice(&1u32.to_le_bytes()); // source index out of range
        data.push(Relation::Follow as u8);
        data.extend_from_slice(&0u32.to_le_bytes()); // target index

        let err = match WotGraph::import(&data) {
            Ok(_) => panic!("out-of-range edge index should be rejected"),
            Err(err) => err,
        };

        assert!(matches!(
            err,
            crate::error::Error::GraphSerializationError(
                crate::error::GraphSerializationError::NodeNotFound(1)
            )
        ));
    }

    #[test]
    fn overflowing_counts_are_rejected() {
        let data = encoded_header(0, 0, u64::MAX, u64::MAX);

        assert!(WotGraph::import(&data).is_err());
    }

    #[test]
    fn invalid_data() {
        let invalid_data = [3; 30]; // Not a valid exported graph
        assert!(WotGraph::import(&invalid_data).is_err());
    }

    #[test]
    fn invalid_gzip() {
        let invalid_data = [7; 60]; // Not a valid gzipped graph
        assert!(WotGraph::import_gzip(&invalid_data).is_err());
    }

    #[test]
    fn header_io_error_is_not_masked_as_insufficient_data() {
        let err = match crate::parser::import_graph(FailingReader) {
            Ok(_) => panic!("I/O error should fail the import"),
            Err(err) => err,
        };

        assert!(matches!(
            err,
            crate::error::Error::Io(err) if err.kind() == io::ErrorKind::BrokenPipe
        ));
    }

    #[test]
    fn body_io_error_is_not_masked_as_insufficient_data() {
        let reader = HeaderThenErrorReader(Cursor::new(encoded_header(0, 0, 1, 0)));
        let err = match crate::parser::import_graph(reader) {
            Ok(_) => panic!("I/O error should fail the import"),
            Err(err) => err,
        };

        assert!(matches!(
            err,
            crate::error::Error::Io(err) if err.kind() == io::ErrorKind::BrokenPipe
        ));
    }

    #[test]
    fn truncated_node_data_returns_insufficient_data() {
        let data = encoded_header(0, 0, 1, 0);
        let err = match WotGraph::import(data.as_slice()) {
            Ok(_) => panic!("truncated graph should fail"),
            Err(err) => err,
        };

        assert!(matches!(
            err,
            crate::error::Error::GraphSerializationError(
                crate::error::GraphSerializationError::InsufficientData(40)
            )
        ));
    }

    struct FailingReader;

    impl Read for FailingReader {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "simulated error"))
        }
    }

    struct HeaderThenErrorReader(Cursor<Vec<u8>>);

    impl Read for HeaderThenErrorReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.read(buf)? {
                0 => Err(io::Error::new(io::ErrorKind::BrokenPipe, "simulated error")),
                read => Ok(read),
            }
        }
    }

    #[test]
    fn duplicate_node_weights_round_trip() {
        let mut graph = WotGraph::new();
        let node1 = graph.add_node(7).unwrap();
        let node2 = graph.add_node(7).unwrap();
        let node3 = graph.add_node(8).unwrap();
        graph.add_edge(node1, node3, Relation::Follow).unwrap();
        graph.add_edge(node2, node3, Relation::Mute).unwrap();

        let exported = graph.export().unwrap();
        let imported = WotGraph::import(&exported).unwrap();

        let nodes = |graph: &WotGraph| {
            graph
                .inner
                .raw_nodes()
                .iter()
                .map(|node| node.weight)
                .collect::<Vec<_>>()
        };
        let edges = |graph: &WotGraph| {
            graph
                .inner
                .raw_edges()
                .iter()
                .map(|edge| (edge.source().index(), edge.target().index(), edge.weight))
                .collect::<Vec<_>>()
        };

        assert_eq!(nodes(&imported), nodes(&graph));
        assert_eq!(edges(&imported), edges(&graph));
    }

    #[test]
    fn removed_edges_are_not_exported() {
        let mut graph = WotGraph::new();
        let first = graph.add_node(10).unwrap();
        let second = graph.add_node(20).unwrap();
        let third = graph.add_node(30).unwrap();
        let _ = graph.add_edge(first, second, Relation::Follow).unwrap();
        let removed_edge = graph.add_edge(second, third, Relation::Mute).unwrap();
        let _ = graph.add_edge(third, first, Relation::Follow).unwrap();

        graph.inner_mut().remove_edge(removed_edge);
        assert_eq!(graph.inner().raw_edges().len(), 2);

        let exported = graph.export().unwrap();
        assert_eq!(exported.len(), 32 + 3 * 8 + 2 * 9);

        let imported = WotGraph::import(&exported).unwrap();
        let edges: Vec<_> = imported
            .inner()
            .raw_edges()
            .iter()
            .map(|edge| {
                (
                    imported.inner()[edge.source()],
                    edge.weight,
                    imported.inner()[edge.target()],
                )
            })
            .collect();

        assert_eq!(edges.len(), 2);
        assert!(edges.contains(&(10, Relation::Follow as u8, 20)));
        assert!(edges.contains(&(30, Relation::Follow as u8, 10)));
        assert!(!edges.contains(&(20, Relation::Mute as u8, 30)));
    }

    #[test]
    fn removed_nodes_are_not_exported() {
        let mut graph = WotGraph::new();
        let first = graph.add_node(10).unwrap();
        let removed = graph.add_node(20).unwrap();
        let last = graph.add_node(30).unwrap();
        let _ = graph.add_edge(first, last, Relation::Follow).unwrap();
        let _ = graph.add_edge(last, removed, Relation::Mute).unwrap();

        graph.inner_mut().remove_node(removed);
        assert_eq!(graph.inner().raw_nodes().len(), 2);
        assert_eq!(graph.inner().raw_edges().len(), 1);

        let exported = graph.export().unwrap();
        assert_eq!(exported.len(), 32 + 2 * 8 + 9);

        let imported = WotGraph::import(&exported).unwrap();
        let nodes: Vec<u64> = imported
            .inner()
            .raw_nodes()
            .iter()
            .map(|node| node.weight)
            .collect();
        assert_eq!(nodes, vec![10, 30]);

        let edges = imported.inner().raw_edges();
        assert_eq!(edges.len(), 1);
        assert_eq!(imported.inner()[edges[0].source()], 10);
        assert_eq!(imported.inner()[edges[0].target()], 30);
        assert_eq!(edges[0].weight, Relation::Follow as u8);
    }

    #[test]
    fn roundtrip_complex_graph() {
        let mut graph = WotGraph::new();
        // Add multiple nodes and edges
        for i in 1..=10 {
            graph.add_node(i).unwrap();
        }
        for i in 1..10 {
            graph
                .add_edge(
                    node_idx(&graph, i),
                    node_idx(&graph, i + 1),
                    Relation::Follow,
                )
                .unwrap();
        }

        let exported = graph.export().unwrap();
        let imported = WotGraph::import(&exported).unwrap();

        assert_eq!(
            graph.inner.raw_nodes().len(),
            imported.inner.raw_nodes().len()
        );
        assert_eq!(
            graph.inner.raw_edges().len(),
            imported.inner.raw_edges().len()
        );
    }

    #[test]
    fn roundtrip_gzip_complex_graph() {
        let mut graph = WotGraph::new();
        // Add multiple nodes and edges
        for i in 1..=10 {
            graph.add_node(i).unwrap();
        }
        for i in 1..10 {
            graph
                .add_edge(
                    node_idx(&graph, i),
                    node_idx(&graph, i + 1),
                    Relation::Follow,
                )
                .unwrap();
        }

        let exported = graph.export_gzip().unwrap();
        let imported = WotGraph::import_gzip(&exported).unwrap();

        assert_eq!(
            graph.inner.raw_nodes().len(),
            imported.inner.raw_nodes().len()
        );
        assert_eq!(
            graph.inner.raw_edges().len(),
            imported.inner.raw_edges().len()
        );
    }

    fn encoded_header(
        nodes_capacity: u64,
        edges_capacity: u64,
        num_nodes: u64,
        num_edges: u64,
    ) -> Vec<u8> {
        [nodes_capacity, edges_capacity, num_nodes, num_edges]
            .into_iter()
            .flat_map(u64::to_le_bytes)
            .collect()
    }
}

mod basic_operations {
    use super::*;

    #[test]
    fn neighbors_no_outgoing() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p2, p1, Relation::Follow);
        graph.add_edge(p2, p3, Relation::Follow);
        graph.add_edge(p3, p2, Relation::Follow);

        let p2_neig = graph.neighbors(p1, Relation::Follow, Direction::Outgoing);
        assert_eq!(p2_neig.count(), 0);
    }

    #[test]
    fn neighbors_outgoing() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p2, p1, Relation::Follow);
        graph.add_edge(p2, p3, Relation::Follow);
        graph.add_edge(p3, p2, Relation::Follow);

        let neighbors = graph
            .neighbors(p2, Relation::Follow, Direction::Outgoing)
            .collect::<Vec<_>>();
        assert_eq!(neighbors.len(), 2);
        assert!(neighbors.contains(&p1));
        assert!(neighbors.contains(&p3));
    }

    #[test]
    fn neighbors_incoming() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p2, p1, Relation::Follow);
        graph.add_edge(p3, p1, Relation::Follow);
        graph.add_edge(p1, p2, Relation::Follow);

        let neighbors = graph
            .neighbors(p1, Relation::Follow, Direction::Incoming)
            .collect::<Vec<_>>();
        assert_eq!(neighbors.len(), 2);
        assert!(neighbors.contains(&p2));
        assert!(neighbors.contains(&p3));
    }

    #[test]
    fn neighbors_no_incoming() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p1, p3, Relation::Follow);
        graph.add_edge(p2, p3, Relation::Follow);

        // p1 has no incoming 'Follow' relations
        let p1_incoming_neig = graph.neighbors(p1, Relation::Follow, Direction::Incoming);
        assert_eq!(p1_incoming_neig.count(), 0);
    }

    #[test]
    fn no_neighbors_in_hops() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p4 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();


        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p2, p1, Relation::Follow);
        graph.add_edge(p3, p4, Relation::Follow);
        graph.add_edge(p4, p2, Relation::Follow);

        assert_eq!(
            graph.count_neighbors_in_hops(p1, p4, Relation::Follow, 2),
            0
        );
    }

    #[test]
    fn no_incoming_neighbors_in_hops() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p4 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();


        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p2, p1, Relation::Follow);
        graph.add_edge(p3, p2, Relation::Follow);
        graph.add_edge(p4, p2, Relation::Follow);

        assert_eq!(
            graph.count_neighbors_in_hops(p1, p4, Relation::Follow, 2),
            0
        );
    }

    #[test]
    fn no_outgoing_neighbors_in_hops() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p4 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();


        graph.add_edge(p2, p1, Relation::Follow);
        graph.add_edge(p3, p2, Relation::Follow);
        graph.add_edge(p3, p1, Relation::Follow);
        graph.add_edge(p4, p3, Relation::Follow);

        assert_eq!(
            graph.count_neighbors_in_hops(p1, p4, Relation::Follow, 2),
            0
        );
    }

    #[test]
    fn one_neighbors_in_hops() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p4 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();


        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p2, p4, Relation::Follow);
        graph.add_edge(p3, p2, Relation::Follow);
        graph.add_edge(p3, p4, Relation::Follow);

        assert_eq!(
            graph.count_neighbors_in_hops(p1, p4, Relation::Follow, 2),
            1
        );
    }

    #[test]
    fn two_hops_neighbors() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p4 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();


        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p2, p4, Relation::Follow);
        graph.add_edge(p4, p3, Relation::Follow);
        graph.add_edge(p3, p2, Relation::Follow);

        assert_eq!(
            graph.count_neighbors_in_hops(p1, p3, Relation::Follow, 2),
            1
        );
        assert_eq!(
            graph.count_neighbors_in_hops(p1, p3, Relation::Follow, 1),
            0
        );
    }

    #[test]
    fn three_hops_neighbors() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p4 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p5 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        // p1 -> p2 -> p3 -> p4 -> p5
        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p2, p3, Relation::Follow);
        graph.add_edge(p3, p4, Relation::Follow);
        graph.add_edge(p4, p5, Relation::Follow);

        // p1 -> p2 -> p5
        graph.add_edge(p2, p5, Relation::Follow);

        // p1 -> p2 -> p3 -> p5
        graph.add_edge(p3, p5, Relation::Follow);

        assert_eq!(
            graph.count_neighbors_in_hops(p1, p5, Relation::Follow, 1),
            1
        );
        assert_eq!(
            graph.count_neighbors_in_hops(p1, p5, Relation::Follow, 2),
            2
        );
        assert_eq!(
            graph.count_neighbors_in_hops(p1, p5, Relation::Follow, 3),
            3
        );
    }

    #[test]
    fn hop_count_ignores_removed_edges() {
        let mut graph = WotGraph::new();
        let source = graph.add_node(1).unwrap();
        let middle = graph.add_node(2).unwrap();
        let target = graph.add_node(3).unwrap();
        let _ = graph.add_edge(source, middle, Relation::Follow).unwrap();
        let removed_edge = graph.add_edge(middle, target, Relation::Follow).unwrap();

        assert_eq!(
            graph.count_neighbors_in_hops(source, target, Relation::Follow, 2),
            1
        );

        graph.inner_mut().remove_edge(removed_edge);
        assert_eq!(
            graph.count_neighbors_in_hops(source, target, Relation::Follow, 2),
            0
        );
    }

    #[test]
    fn hop_count_returns_zero_for_removed_nodes() {
        let mut graph = WotGraph::new();
        let source = graph.add_node(1).unwrap();
        let target = graph.add_node(2).unwrap();
        let _ = graph.add_edge(source, target, Relation::Follow).unwrap();

        graph.inner_mut().remove_node(target);
        assert_eq!(
            graph.count_neighbors_in_hops(source, target, Relation::Follow, 1),
            0
        );

        let mut graph = WotGraph::new();
        let target = graph.add_node(1).unwrap();
        let source = graph.add_node(2).unwrap();
        let _ = graph.add_edge(source, target, Relation::Follow).unwrap();

        graph.inner_mut().remove_node(source);
        assert_eq!(
            graph.count_neighbors_in_hops(source, target, Relation::Follow, 1),
            0
        );
    }

    #[test]
    fn hop_count_deduplicates_frontier_on_parallel_edges() {
        const LAYERS: usize = 15;
        const BACK_EDGES: usize = 1000;

        let mut graph = WotGraph::new();
        let source = graph.add_node(0).unwrap();
        let mut current = source;
        for layer in 1..=LAYERS {
            let next = graph.add_node(layer as u64).unwrap();
            graph.add_edge(current, next, Relation::Follow).unwrap();
            graph.add_edge(current, next, Relation::Follow).unwrap();
            current = next;
        }
        let target = graph.add_node(100).unwrap();
        graph.add_edge(current, target, Relation::Follow).unwrap();

        for layer in 1..=LAYERS {
            let node = node_idx(&graph, layer as u64);
            for _ in 0..BACK_EDGES {
                graph.add_edge(node, source, Relation::Follow).unwrap();
            }
        }

        let started = std::time::Instant::now();
        let count = graph.count_neighbors_in_hops(source, target, Relation::Follow, LAYERS as u8);
        let elapsed = started.elapsed();

        assert_eq!(count, 1);
        assert!(
            elapsed < std::time::Duration::from_millis(500),
            "BFS frontier contains duplicates (took {elapsed:?})"
        );
    }
}

mod dump_wot {
    use super::*;

    #[test]
    fn direct_follow_no_mute() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p1, p2, Relation::Follow);

        assert_eq!(graph.dump_wot(p1, p2, 1), 1);
        assert_eq!(graph.dump_wot(p1, p2, 2), 1);
    }

    #[test]
    fn direct_mute_no_follow() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p1, p2, Relation::Mute);

        assert_eq!(graph.dump_wot(p1, p2, 1), -1);
        assert_eq!(graph.dump_wot(p1, p2, 2), -1);
    }

    #[test]
    fn direct_follow_and_mute_from_source_should_not_count() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p1, p2, Relation::Mute);

        assert_eq!(graph.dump_wot(p1, p2, 1), 0);
        assert_eq!(graph.dump_wot(p1, p2, 2), 0);
    }

    #[test]
    fn indirect_follow_no_mute() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p2, p3, Relation::Follow);

        assert_eq!(graph.dump_wot(p1, p3, 0), 0);
        assert_eq!(graph.dump_wot(p1, p3, 1), 1);
        assert_eq!(graph.dump_wot(p1, p3, 2), 1);
    }

    #[test]
    fn indirect_mute_no_follow() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p2, p3, Relation::Mute);

        assert_eq!(graph.dump_wot(p1, p3, 0), 0);
        assert_eq!(graph.dump_wot(p1, p3, 1), -1);
        assert_eq!(graph.dump_wot(p1, p3, 2), -1);
    }

    #[test]
    fn mixed_follow_and_mute_within_hops() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p4 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p5 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p2, p5, Relation::Follow);

        graph.add_edge(p1, p3, Relation::Follow);
        graph.add_edge(p3, p5, Relation::Mute);

        graph.add_edge(p1, p4, Relation::Follow);
        graph.add_edge(p4, p5, Relation::Follow);

        assert_eq!(graph.dump_wot(p1, p5, 0), 0);
        assert_eq!(graph.dump_wot(p1, p5, 1), 1);
        assert_eq!(graph.dump_wot(p1, p5, 2), 1);
        assert_eq!(graph.dump_wot(p1, p5, 3), 1);
    }

    #[test]
    fn multiple_paths_to_same_intermediate_node() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p4 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p1, p3, Relation::Follow);
        graph.add_edge(p3, p2, Relation::Follow);
        graph.add_edge(p2, p4, Relation::Follow);

        assert_eq!(graph.dump_wot(p1, p4, 0), 0);
        assert_eq!(graph.dump_wot(p1, p4, 1), 1);
        assert_eq!(graph.dump_wot(p1, p4, 2), 1);
        assert_eq!(graph.dump_wot(p1, p4, 3), 1);
    }

    #[test]
    fn no_path_between_source_and_target() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p3, p2, Relation::Follow);
        graph.add_edge(p3, p1, Relation::Follow);
        graph.add_edge(p2, p1, Relation::Follow);

        assert_eq!(graph.dump_wot(p1, p2, 1), 0);
        assert_eq!(graph.dump_wot(p1, p2, 2), 0);
        assert_eq!(graph.dump_wot(p1, p2, 5), 0);
    }

    #[test]
    fn max_hops_zero() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p3, p2, Relation::Follow);

        assert_eq!(graph.dump_wot(p1, p2, 0), 1);
    }

    #[test]
    fn multiple_paths_different_relations() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p4 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p5 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p6 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p7 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p2, p5, Relation::Follow); // +1
        graph.add_edge(p2, p3, Relation::Follow);
        graph.add_edge(p3, p5, Relation::Mute); // -1
        graph.add_edge(p3, p4, Relation::Follow);
        graph.add_edge(p4, p5, Relation::Follow); // +1
        graph.add_edge(p4, p6, Relation::Follow);
        graph.add_edge(p6, p5, Relation::Mute); // -1
        graph.add_edge(p4, p7, Relation::Follow);
        graph.add_edge(p7, p5, Relation::Mute); // -1

        assert_eq!(graph.dump_wot(p1, p5, 1), 1); // (+1)
        assert_eq!(graph.dump_wot(p1, p5, 2), 0); // (+1) (-1)
        assert_eq!(graph.dump_wot(p1, p5, 3), 1); // (+1) (-1) (+1)
        assert_eq!(graph.dump_wot(p1, p5, 4), -1); // (+1) (-1) (+1) (-2)
    }

    #[test]
    fn complex_multiple_hops() {
        let mut graph = WotGraph::new();

        let p1 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p2 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p3 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p4 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p5 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p6 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();
        let p7 = graph.add_node_pkey(&Keys::generate().public_key()).unwrap();

        graph.add_edge(p1, p2, Relation::Follow);
        graph.add_edge(p2, p7, Relation::Follow); // +1

        graph.add_edge(p1, p3, Relation::Follow);
        graph.add_edge(p3, p4, Relation::Follow);
        graph.add_edge(p4, p7, Relation::Mute); // -1

        graph.add_edge(p1, p5, Relation::Follow);
        graph.add_edge(p5, p7, Relation::Follow); // +1
        graph.add_edge(p5, p6, Relation::Follow);
        graph.add_edge(p6, p7, Relation::Follow); // +1

        assert_eq!(graph.dump_wot(p1, p7, 1), 2);
        assert_eq!(graph.dump_wot(p1, p7, 2), 2);
        assert_eq!(graph.dump_wot(p1, p7, 3), 2);
    }
}
fn node_idx(graph: &WotGraph, number: u64) -> NodeIndex {
    let inner = &graph.inner;
    inner.node_indices().find(|i| inner[*i] == number).unwrap()
}
