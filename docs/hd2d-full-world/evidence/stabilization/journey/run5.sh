#!/bin/bash
# Five consecutive journeys, each on a fresh folder; every result is kept (no reruns).
# Usage (from anywhere): bash run5.sh [out-dir relative to crates/cozy_hd2d, default target/journey_stab]
out=${1:-target/journey_stab}
cd "$(dirname "$0")/../../../../../crates/cozy_hd2d" || exit 1
for i in 1 2 3 4 5; do
  d=$out/run$i
  rm -rf "$d"; mkdir -p "$d"
  start=$(date +%s)
  ./target/release/fazendinha_cozy_hd2d.exe --journey "$d" --width 1600 --height 900 > "$d.log" 2>&1
  code=$?
  end=$(date +%s)
  summary=$(grep -o "journey finished: .*" "$d.log" | tail -1)
  echo "run$i exit=$code secs=$((end-start)) $summary"
done
