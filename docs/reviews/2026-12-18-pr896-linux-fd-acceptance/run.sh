#!/bin/bash
# usage: run.sh <kovenc> <outdir>  — 26 originals x {single, project}, strace per-gen check
set -u
K=$1; OUT=$2; HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT"
for p in "$HERE"/probes/*.ko; do
  n=$(basename "$p" .ko)
  [ "$n" = "pr879-check-a2_when" ] && continue   # byte-identical alias of pr855-recheck-a2_when
  for entry in single project; do
    w="$OUT/$n.$entry"; rm -rf "$w"; mkdir -p "$w"
    if [ $entry = single ]; then
      cp "$p" "$w/single.ko"
      "$K" build "$w/single.ko" -o "$w/bin" > "$w/build.log" 2>&1; b=$?
    else
      mkdir -p "$w/src/app"; { echo "package app"; cat "$p"; } > "$w/src/app/Main.ko"
      printf 'schema = "koven.project"\nversion = 1\n[project]\nlanguage-version = "1"\nname = "fd896"\nsource-roots = ["src"]\n' > "$w/project.toml"
      "$K" build --project "$w/project.toml" --entry app.main -o "$w/bin" > "$w/build.log" 2>&1; b=$?
    fi
    if [ $b -ne 0 ]; then echo "$n $entry BUILD_FAIL $(grep -m1 -i error "$w/build.log")"; continue; fi
    timeout 60 strace -f -e trace=socket,accept,accept4,close,dup,dup2,dup3,fcntl -o "$w/strace" "$w/bin" > "$w/stdout" 2> "$w/stderr"; e=$?
    echo "$n $entry EXIT=$e STDOUT=$(tr '\n' '|' < "$w/stdout") STDERR_BYTES=$(wc -c < "$w/stderr") FD=$(python3 -I "$HERE/fdgen.py" "$w/strace")"
  done
done
