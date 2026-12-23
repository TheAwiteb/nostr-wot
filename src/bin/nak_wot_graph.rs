use std::{
    collections::{HashMap, HashSet},
    env,
    fs::{self, File},
    io::{self, BufRead, BufReader},
    path::Path,
};

use flate2::read::GzDecoder;
use nostr::{
    event::{Event, Kind},
    key::PublicKey,
};
use nostr_wot::{WotGraph, relations::Relation, utils};
use petgraph::{Direction, graph::NodeIndex};

#[derive(Clone)]
struct ListEvent {
    kind:       u64,
    author:     [u8; 32],
    created_at: u64,
    targets:    Vec<[u8; 32]>,
}

/// Plaintext list content is empty, JSON, or relay URL text. Anything else is
/// treated as encrypted/opaque content and skipped.
fn content_is_unencrypted(content: &str) -> bool {
    let content = content.trim();
    content.is_empty()
        || content.starts_with('{')
        || content.starts_with('[')
        || content.contains("://")
}

fn open_reader(path: &str) -> io::Result<Box<dyn BufRead>> {
    let file = File::open(path)?;
    if path.ends_with(".gz") {
        Ok(Box::new(BufReader::new(GzDecoder::new(file))))
    } else {
        Ok(Box::new(BufReader::new(file)))
    }
}

fn get_or_add(
    graph: &mut WotGraph,
    node_map: &mut HashMap<[u8; 32], NodeIndex>,
    pubkey: [u8; 32],
) -> NodeIndex {
    if let Some(index) = node_map.get(&pubkey) {
        return *index;
    }

    let weight = utils::hash_bytes(&pubkey);
    let index = graph.add_node(weight).expect("graph is full");
    node_map.insert(pubkey, index);
    index
}

fn target_pubkeys(event: &Event) -> Vec<[u8; 32]> {
    let targets: HashSet<[u8; 32]> = event
        .tags
        .public_keys()
        .map(|pubkey| *pubkey.as_bytes())
        .collect();
    let mut targets: Vec<_> = targets.into_iter().collect();
    targets.sort_unstable();
    targets
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let root_hex = args
        .next()
        .ok_or("usage: nak_wot_graph <root_pubkey_hex> <output_file> <events.jsonl>...")?;
    let output_path = args
        .next()
        .ok_or("usage: nak_wot_graph <root_pubkey_hex> <output_file> <events.jsonl>...")?;
    let input_paths: Vec<_> = args.collect();
    if input_paths.is_empty() {
        return Err(
            "usage: nak_wot_graph <root_pubkey_hex> <output_file> <events.jsonl>...".into(),
        );
    }

    let root = *PublicKey::from_hex(&root_hex)?.as_bytes();

    let mut latest_events: HashMap<(u64, [u8; 32]), ListEvent> = HashMap::new();
    let mut lines_scanned = 0usize;
    let mut encrypted_skipped = 0usize;
    let mut invalid_skipped = 0usize;

    for path in &input_paths {
        let reader = open_reader(path)?;
        for line in reader.lines() {
            let line = line?;
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            lines_scanned += 1;

            let event: Event = match Event::from_json(line) {
                Ok(event) => event,
                Err(_) => {
                    invalid_skipped += 1;
                    continue;
                }
            };

            let kind = match event.kind {
                Kind::ContactList => 3u64,
                Kind::MuteList => 10000u64,
                _ => continue,
            };

            if !content_is_unencrypted(&event.content) {
                encrypted_skipped += 1;
                continue;
            }

            let author = *event.pubkey.as_bytes();
            let created_at = event.created_at.as_secs();
            let targets = target_pubkeys(&event);

            let key = (kind, author);
            let replace = latest_events
                .get(&key)
                .is_none_or(|previous| created_at > previous.created_at);
            if replace {
                latest_events.insert(
                    key,
                    ListEvent {
                        kind,
                        author,
                        created_at,
                        targets,
                    },
                );
            }
        }
    }

    let mut events: Vec<_> = latest_events.into_values().collect();
    events.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| left.author.cmp(&right.author))
    });

    let mut graph = WotGraph::new();
    let mut node_map = HashMap::new();
    get_or_add(&mut graph, &mut node_map, root);

    let mut follow_edges = 0usize;
    let mut mute_edges = 0usize;
    for event in &events {
        let source = get_or_add(&mut graph, &mut node_map, event.author);
        let relation = if event.kind == 3 {
            Relation::Follow
        } else {
            Relation::Mute
        };

        for &target in &event.targets {
            let target = get_or_add(&mut graph, &mut node_map, target);
            graph
                .add_edge(source, target, relation)
                .expect("graph is full");
            match relation {
                Relation::Follow => follow_edges += 1,
                Relation::Mute => mute_edges += 1,
            }
        }
    }

    let output_path = Path::new(&output_path);
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = if output_path.extension().and_then(|ext| ext.to_str()) == Some("gz") {
        graph.export_gzip()?
    } else {
        graph.export()?
    };
    fs::write(output_path, &bytes)?;

    let root_index = *node_map.get(&root).expect("root node is always added");
    let root_follows = graph
        .neighbors(root_index, Relation::Follow, Direction::Outgoing)
        .count();
    let root_mutes = graph
        .neighbors(root_index, Relation::Mute, Direction::Outgoing)
        .count();

    eprintln!("lines scanned: {lines_scanned}");
    eprintln!("list events kept: {}", events.len());
    eprintln!("encrypted events skipped: {encrypted_skipped}");
    eprintln!("invalid events skipped: {invalid_skipped}");
    eprintln!("nodes: {}", node_map.len());
    eprintln!("follow edges: {follow_edges}");
    eprintln!("mute edges: {mute_edges}");
    eprintln!("root follows: {root_follows}");
    eprintln!("root mutes: {root_mutes}");
    eprintln!("wrote {} ({} bytes)", output_path.display(), bytes.len());

    Ok(())
}
