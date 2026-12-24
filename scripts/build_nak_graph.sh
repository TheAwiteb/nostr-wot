#!/usr/bin/env bash
set -euo pipefail

ROOT_PUBKEY="${1:-00000001505e7e48927046e9bbaa728b1f3b511227e2200c578d6e6bb0c77eb9}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

cd "${REPO_DIR}"

cargo run --release --package bench-builder -- \
    "${ROOT_PUBKEY}" \
    "benches/data/root_wot.nostr_wot" \
    "benches/data/nak/list_events.jsonl" \
    "benches/data/nak/root_events.jsonl"

cargo run --release --package bench-builder -- \
    "${ROOT_PUBKEY}" \
    "benches/data/root_wot.nostr_wot.gz" \
    "benches/data/nak/list_events.jsonl" \
    "benches/data/nak/root_events.jsonl"
