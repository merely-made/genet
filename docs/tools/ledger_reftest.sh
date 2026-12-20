#!/usr/bin/env bash
set -u
cd "$(dirname "$0")/../.." || exit 1
SP="${LEDGER_OUT:-./target/ledger-reftest}"
mkdir -p "$SP"
BIN=./target/release/genet-wpt

DIRS="
css/css-multicol
css/css-tables
css/css-borders
css/css-writing-modes
css/css-flexbox
css/css-position
css/css-backgrounds
css/css-grid
css/CSS2
"

for d in $DIRS; do
  slug=$(echo "$d" | tr '/' '_')
  for r in stylo livery; do
    out="$SP/${slug}_${r}.json"
    [ -s "$out" ] && { echo "SKIP $d [$r] (have)"; continue; }
    echo "=== $d [$r]"
    "$BIN" reftest "$d" --renderer "$r" --write-expectations "$out" 2>&1 | tail -2
  done
done
echo "REFTEST LEDGER COMPLETE"
