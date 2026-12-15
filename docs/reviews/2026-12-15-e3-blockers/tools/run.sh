#!/bin/bash
# 用法：tools/run.sh <kovenc> <输出目录> <程序.ko...>
# 逐个构建；构建成功的在 strace 下运行，并核对每个 socket/accept fd 的 close 次数。
set -u
K=$1; OUT=$2; shift 2
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT"
for p in "$@"; do
  n=$(basename "$(dirname "$p")")-$(basename "$p" .ko)
  echo "### $n"
  if ! "$K" build "$p" -o "$OUT/$n" > "$OUT/$n.build.log" 2>&1; then
    echo "BUILD FAIL: $(grep -m1 -i 'error' "$OUT/$n.build.log")"; continue
  fi
  timeout 60 strace -f -e trace=socket,accept,accept4,close -o "$OUT/$n.strace" "$OUT/$n" > "$OUT/$n.stdout" 2> "$OUT/$n.stderr"
  echo "EXIT $?; stdout: $(tr '\n' '|' < "$OUT/$n.stdout")"
  python3 -I "$HERE/fdcheck.py" "$OUT/$n.strace"
done
