# Root WoT benchmark data

Real Nostr data collected for a root pubkey (the pubkey is present in the
fetched event JSONL files).

## Files

Generated at build/benchmark time (ignored by git):

- `root_wot.nostr_wot` — raw `nostr-wot` graph export.
- `root_wot.nostr_wot.gz` — gzip-compressed export.

Stored in the repository:

- `nak/root_events.jsonl` — latest unencrypted root kind 3/10002 events
  (the root's kind 10000 mute list has encrypted content and is excluded).
- `nak/root_follows.txt` — the root pubkey's 64 followed public keys.
- `nak/relay_lists.jsonl` — latest kind 10002 relay list events for the root
  and its follows.
- `nak/list_events.jsonl` — latest unencrypted kind 3 follow and kind 10000
  mute list events for the root and its follows.
- `nak/relays_to_query.txt` — all relay URLs discovered from kind 10002 events
  plus bootstrap relays.

## Current graph

- 12,718 nodes
- 36,032 `Follow` edges
- 323 `Mute` edges
- Root follows: 64
- Root mutes: 0

Events are deduplicated by event id and reduced to the latest event per
`(kind, pubkey)`. Events whose content is encrypted or opaque are skipped; only
empty, JSON, or URL plaintext content is accepted. The graph export files are
gitignored and built on demand.

## Regenerate

Requires `nak`, `jq`, `perl`, and network access:

```sh
./scripts/fetch_nak_data.sh
./scripts/build_nak_graph.sh
```

The build script creates `root_wot.nostr_wot` and `root_wot.nostr_wot.gz` from
the stored JSONL data without touching the network.

`nak_wot_graph` can also be invoked directly:

```sh
cargo run --release --bin nak_wot_graph -- \
  <root_pubkey_hex> \
  benches/data/root_wot.nostr_wot \
  benches/data/nak/list_events.jsonl \
  benches/data/nak/root_events.jsonl
```

Input files ending in `.gz` are decompressed automatically; output paths ending
in `.gz` are gzip-compressed.

