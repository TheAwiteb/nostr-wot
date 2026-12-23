#!/usr/bin/env bash
set -euo pipefail

ROOT_PUBKEY="${1:-00000001505e7e48927046e9bbaa728b1f3b511227e2200c578d6e6bb0c77eb9}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
OUT_DIR="${2:-${REPO_DIR}/benches/data/nak}"
MAX_RELAYS="${MAX_RELAYS:-0}"
NAK_TIMEOUT="${NAK_TIMEOUT:-15}"
RELAY_JOBS="${RELAY_JOBS:-8}"

mkdir -p "${OUT_DIR}"
: > "${OUT_DIR}/nak.log"

BOOTSTRAP_RELAYS=(
    "wss://nos.lol"
    "wss://relay.primal.net"
    "wss://nostr.4rs.nl"
    "wss://nostr.mom"
    "wss://nostr.oxtr.dev"
    "wss://pyramid.fiatjaf.com"
    "wss://relay.damus.io"
)

normalize_relays() {
    grep -E '^wss://' \
        | sed -E 's#/+$##' \
        | grep -viE '(\.onion|localhost|127\.0\.0\.1)(:|/|$)' \
        | sort -u
}

dedupe_jsonl() {
    local file="$1"
    [ -s "${file}" ] || return 0

    local raw
    raw="$(mktemp "${OUT_DIR}/.dedupe.XXXXXX")"
    perl -ne 'if (/"id":"([0-9a-f]{64})"/) { print unless $seen{$1}++ } else { print }' \
        "${file}" > "${raw}"
    jq -c -s '
        group_by([.kind, .pubkey])
        | map(max_by(.created_at))
        | map(select(
            (.kind != 3 and .kind != 10000)
            or ((.content // "")
                | gsub("^\\s+|\\s+$"; "")
                | (length == 0 or startswith("{") or startswith("[") or contains("://")))
        ))
        | .[]
    ' "${raw}" > "${file}.latest"
    mv "${file}.latest" "${file}"
    rm -f "${raw}"
}

fetch_many() {
    local output="$1"
    local stage_dir="$2"
    local relay_file="$3"
    shift 3

    mkdir -p "${stage_dir}"
    rm -f "${stage_dir}"/*.jsonl
    local running=0
    local index=0

    while IFS= read -r relay; do
        [ -z "${relay}" ] && continue
        index=$((index + 1))
        local part
        part="$(printf '%s/%05d.jsonl' "${stage_dir}" "${index}")"
        echo "  ${relay}" >&2
        (
            local tmp
            tmp="$(mktemp "${OUT_DIR}/.nak.XXXXXX")"
            if timeout "${NAK_TIMEOUT}" nak req "$@" "${relay}" \
                < /dev/null > "${tmp}" 2>> "${OUT_DIR}/nak.log"; then
                cat "${tmp}" > "${part}"
            else
                grep -E '^\{.*\}$' "${tmp}" > "${part}" || true
            fi
            rm -f "${tmp}"
        ) &
        running=$((running + 1))
        if [ "${running}" -ge "${RELAY_JOBS}" ]; then
            wait -n || true
            running=$((running - 1))
        fi
    done < "${relay_file}"

    wait || true
    : > "${output}"
    cat "${stage_dir}"/*.jsonl >> "${output}" 2>/dev/null || true
    rm -rf "${stage_dir}"
}

echo "Fetching root events..." >&2
printf '%s\n' "${BOOTSTRAP_RELAYS[@]}" > "${OUT_DIR}/relay_file.tmp"
fetch_many "${OUT_DIR}/root_events.jsonl" "${OUT_DIR}/parts/root" \
    "${OUT_DIR}/relay_file.tmp" \
    -a "${ROOT_PUBKEY}" -k 3 -k 10000 -k 10002 -l 10
dedupe_jsonl "${OUT_DIR}/root_events.jsonl"

jq -s -r '
    map(select(
        .kind == 3
        and ((.content // "")
            | gsub("^\\s+|\\s+$"; "")
            | (length == 0 or startswith("{") or startswith("[") or contains("://")))
    ))
    | sort_by(.created_at)
    | last
    | .tags[]
    | select(.[0] == "p")
    | .[1]
' "${OUT_DIR}/root_events.jsonl" \
    | grep -E '^[0-9a-f]{64}$' \
    | sort -u > "${OUT_DIR}/root_follows.txt"

jq -r '
    select(.kind == 10002 and ((.content // "") | length) == 0)
    | .tags[]
    | select(.[0] == "r")
    | .[1]
' "${OUT_DIR}/root_events.jsonl" \
    | normalize_relays > "${OUT_DIR}/root_relays.txt"

echo "Root follows: $(wc -l < "${OUT_DIR}/root_follows.txt")" >&2

authors=("${ROOT_PUBKEY}")
while IFS= read -r pubkey; do
    [ -n "${pubkey}" ] && authors+=("${pubkey}")
done < "${OUT_DIR}/root_follows.txt"

author_args=()
for pubkey in "${authors[@]}"; do
    author_args+=(-a "${pubkey}")
done

echo "Fetching relay lists for root + follows..." >&2
{
    printf '%s\n' "${BOOTSTRAP_RELAYS[@]}"
    cat "${OUT_DIR}/root_relays.txt"
} | normalize_relays > "${OUT_DIR}/seed_relays.txt"

fetch_many "${OUT_DIR}/relay_lists.jsonl" "${OUT_DIR}/parts/relay_lists" \
    "${OUT_DIR}/seed_relays.txt" \
    -k 10002 "${author_args[@]}" -l 1000
dedupe_jsonl "${OUT_DIR}/relay_lists.jsonl"

echo "Ranking relays from kind 10002..." >&2
cat "${OUT_DIR}/root_events.jsonl" "${OUT_DIR}/relay_lists.jsonl" \
    | jq -r '
        select(.kind == 10002 and ((.content // "") | length) == 0)
        | .tags[]
        | select(.[0] == "r")
        | .[1]
    ' \
    | normalize_relays \
    | sort \
    | uniq -c \
    | sort -nr \
    | awk '{print $2}' > "${OUT_DIR}/relays_ranked.txt"

{
    printf '%s\n' "${BOOTSTRAP_RELAYS[@]}"
    cat "${OUT_DIR}/root_relays.txt" "${OUT_DIR}/relays_ranked.txt"
} | normalize_relays > "${OUT_DIR}/relays_all.txt"

if [ "${MAX_RELAYS}" -gt 0 ]; then
    head -n "${MAX_RELAYS}" "${OUT_DIR}/relays_all.txt" > "${OUT_DIR}/relays_to_query.txt"
else
    cp "${OUT_DIR}/relays_all.txt" "${OUT_DIR}/relays_to_query.txt"
fi

echo "Fetching follow (kind 3) and mute (kind 10000) lists from $(wc -l < "${OUT_DIR}/relays_to_query.txt") relays..." >&2
fetch_many "${OUT_DIR}/list_events.jsonl" "${OUT_DIR}/parts/lists" \
    "${OUT_DIR}/relays_to_query.txt" \
    -k 3 -k 10000 "${author_args[@]}" -l 1000
dedupe_jsonl "${OUT_DIR}/list_events.jsonl"

rm -f "${OUT_DIR}/relay_file.tmp"
rm -rf "${OUT_DIR}/parts"

echo >&2
echo "Done." >&2
echo "  root events: $(wc -l < "${OUT_DIR}/root_events.jsonl") lines" >&2
echo "  relay list events: $(wc -l < "${OUT_DIR}/relay_lists.jsonl") lines" >&2
echo "  follow/mute events: $(wc -l < "${OUT_DIR}/list_events.jsonl") lines" >&2
echo "  relays queried: $(wc -l < "${OUT_DIR}/relays_to_query.txt")" >&2
echo "  files in: ${OUT_DIR}" >&2
