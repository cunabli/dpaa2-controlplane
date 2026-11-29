#!/usr/bin/env bash
# archive-board-evidence.sh — tar named results/ dirs into the board-evidence
# archive (openspec change portal-evidence-hardening, design D7, task 4.1;
# convention: models/board/README.md, "archive the sitting's results").
#
# This is the one out-of-workspace write ruled for the evidence archive (bead
# dpaa2-controlplane-ova.4, ruled 2026-11-29). The run record it writes under
# models/board/evidence/ is the committed witness of that write: timestamp,
# invocation, per-dir file counts, tarball path, size, and sha256.
#
# Run from the repo root:
#   scripts/archive-board-evidence.sh <campaign-name> <results-dir-name>...
# Destination: ${DPAA2_EVIDENCE_DIR:-$HOME/dpaa2-board-evidence}. Refuses an
# existing tarball and any named dir that is missing or empty.
set -euo pipefail

if [[ $# -lt 2 ]]; then
  echo "usage: $0 <campaign-name> <results-dir-name>..." >&2
  exit 2
fi
[[ -d results && -d models/board ]] || { echo "refusing: run from the repo root (results/ or models/board/ missing)" >&2; exit 1; }

invocation="$0 $*"
campaign=$1
shift
date=$(date +%F)
dest=${DPAA2_EVIDENCE_DIR:-$HOME/dpaa2-board-evidence}
tarball="$dest/$campaign-$date.tar.gz"
record="models/board/evidence/$campaign-$date.record.txt"

for d in "$@"; do
  [[ -d "results/$d" ]] || { echo "refusing: results/$d is missing" >&2; exit 1; }
  [[ -n "$(ls -A "results/$d")" ]] || { echo "refusing: results/$d is empty" >&2; exit 1; }
done
[[ ! -e "$tarball" ]] || { echo "refusing: $tarball already exists" >&2; exit 1; }

mkdir -p "$dest" "$(dirname "$record")"
tar czf "$tarball" -C results "$@"

{
  echo "timestamp: $(date -u +%FT%TZ)"
  echo "invocation: $invocation"
  echo "dirs:"
  for d in "$@"; do
    echo "  $d $(find "results/$d" -type f | wc -l) files"
  done
  echo "tarball: $tarball"
  echo "size: $(wc -c < "$tarball") bytes"
  echo "sha256: $(sha256sum "$tarball" | cut -d' ' -f1)"
} | tee "$record"
