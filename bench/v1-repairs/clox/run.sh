#!/usr/bin/env bash
# K, P and SRC are absolute paths. OUT must not exist.
set -euo pipefail
: "${K:?}" "${P:?}" "${SRC:?}" "${OUT:?}"
dir="$(cd "$(dirname "$0")" && pwd)"
test "$(git -C "$SRC" rev-parse HEAD)" = 71981404a0e283ef6a9981fbc9c71c1e57c8f23b
test -z "$(git -C "$SRC" status --porcelain)"
mkdir -m 700 "$OUT"
cd "$OUT"
mkdir bin receipts
ln -s "$SRC" craftinginterpreters
clang -O2 -std=c99 -I"$SRC/c" "$SRC"/c/*.c -o bin/clox
"$K" build --project "$P/text/project.toml" --entry lox.run -o bin/candidate
"$K" build --project "$P/text/project.toml" --entry lox.replay -o bin/replay
"$K" build "$dir/read_line.ko" -o bin/read-line
sha256sum bin/*lox bin/candidate bin/replay bin/read-line > receipts/executables.sha256
python3 -B "$dir/../book_probes.py" "$K" receipts/clox-probes.json --clox
python3 -B "$P/lox_checks.py" "$OUT" bin/candidate receipts/clox.json
python3 -B "$dir/session.py" bin/clox bin/candidate bin/read-line receipts/session.json
python3 -B "$dir/recording.py" "$P" "$SRC" bin/clox bin/candidate bin/replay receipts/recording.json
python3 -B "$dir/captures.py" bin/clox bin/candidate bin/replay receipts/captures.json
python3 -B "$dir/inactive.py" bin/clox bin/candidate bin/replay receipts/inactive.json
python3 -B "$dir/../book_probes.py" "$K" receipts/map-remove.json --map-remove
