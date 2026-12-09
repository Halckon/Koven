#!/usr/bin/env bash
# Conformance probe 矩阵与回归门禁入口：
# 1. 默认兼容模式：每个 probe 分别以单文件模式和单文件 project 模式运行，
#    输出三列 TSV：名称、单文件结果、project 结果。
# 2. 分别保存原始 stdout 与 stderr 字节、退出状态和超时结果（若设置 KOVEN_CONFORMANCE_EVIDENCE
#    则落盘保存每个 probe 的 .single.stdout/.stderr、.project.stdout/.stderr 与 manifest.json）。
# 3. 门禁比较模式：传入 --gate [args...] 时转发给 scripts/conformance_gate.py 执行强 oracle 与回归比对。
#
# 用法（在任意目录执行；相对路径一律按仓库根解释）：
#   KOVENC=target/release/kovenc scripts/conformance_matrix.sh [probe-dir] > matrix.tsv
#   KOVENC=target/release/kovenc KOVEN_CONFORMANCE_EVIDENCE=/tmp/conf-ev scripts/conformance_matrix.sh > matrix.tsv
#   scripts/conformance_matrix.sh --gate --cli target/release/kovenc --evidence /tmp/conf-ev
set -u

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT" || exit 2

if [ "${1:-}" = "--gate" ]; then
  shift
  exec python3 "$ROOT/scripts/conformance_gate.py" "$@"
fi

KOVENC=${KOVENC:-target/release/kovenc}
case "$KOVENC" in
  /*) ;;
  */*) KOVENC="$ROOT/$KOVENC" ;;
esac
PROBES=${1:-conformance/probes}
case "$PROBES" in
  /*) ;;
  *) PROBES="$ROOT/$PROBES" ;;
esac
TIMEOUT=${PROBE_TIMEOUT:-60}
EVIDENCE=${KOVEN_CONFORMANCE_EVIDENCE:-}
if [ -n "$EVIDENCE" ]; then
  case "$EVIDENCE" in
    /*) ;;
    *) EVIDENCE="$ROOT/$EVIDENCE" ;;
  esac
  mkdir -p "$EVIDENCE/raw" || exit 2
fi

if [ ! -d "$PROBES" ]; then
  echo "probe directory not found: $PROBES" >&2
  exit 2
fi

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

# classify_files <exit-code> <stdout-file> <stderr-file>
# 直接读取独立的原始字节文件，避免合并 stdout/stderr 或由命令替换 $(cat ...) 吞掉尾换行。
classify_files() {
  code=$1
  out_file=$2
  err_file=$3
  if [ "$code" -eq 0 ]; then
    if [ -s "$out_file" ]; then echo "OK"; else echo "OK(silent)"; fi
    return
  fi
  if [ "$code" -eq 124 ]; then
    echo "timeout"
    return
  fi
  if [ "$code" -eq 134 ]; then
    first=$(head -n 1 "$err_file" | tr -d '\r')
    case "$first" in
      "abort: "*)
        printf 'abort:%s\n' "${first#abort: }" | tr '\t' ' '
        return
        ;;
    esac
  fi
  c=$(grep -oE "^error\[L[0-9]{4}\]([[:space:]]|:)" "$err_file" 2>/dev/null | head -n 1 | grep -oE "L[0-9]{4}")
  b=$(grep -oE "lowering failed with [A-Za-z]+" "$out_file" "$err_file" 2>/dev/null | head -n 1 | sed 's/^.*lowering failed with //')
  bo=$(grep -oE "native object [A-Za-z]+:" "$out_file" "$err_file" 2>/dev/null | head -n 1 | sed -e 's/^.*native object //' -e 's/:$//')
  o=$(grep -oE "ownership checking failed: [a-z -]+" "$out_file" "$err_file" 2>/dev/null | head -n 1)
  if [ -n "$o" ]; then
    echo "ICE:ownership"
  elif [ -n "$b" ]; then
    echo "BE:$b"
  elif [ -n "$bo" ]; then
    echo "BE:$bo"
  elif [ -n "$c" ]; then
    echo "FE:$c"
  elif [ ! -s "$out_file" ] && [ ! -s "$err_file" ]; then
    echo "abort(exit $code,no msg)"
  else
    echo "ERR"
  fi
}

# run_in <dir> <out-file> <err-file> <status-file> <command...>
run_in() {
  dir=$1
  out_file=$2
  err_file=$3
  status_file=$4
  shift 4
  if command -v timeout >/dev/null 2>&1; then
    (cd "$dir" && timeout -k 5 "$TIMEOUT" "$@") >"$out_file" 2>"$err_file"
    RC=$?
  elif command -v gtimeout >/dev/null 2>&1; then
    (cd "$dir" && gtimeout -k 5 "$TIMEOUT" "$@") >"$out_file" 2>"$err_file"
    RC=$?
  else
    python3 - "$dir" "$TIMEOUT" "$out_file" "$err_file" "$@" <<'PY'
import os, signal, subprocess, sys
cwd, timeout_s, out_p, err_p = sys.argv[1], float(sys.argv[2]), sys.argv[3], sys.argv[4]
argv = sys.argv[5:]
with open(out_p, "wb") as out_f, open(err_p, "wb") as err_f:
    proc = subprocess.Popen(argv, cwd=cwd, stdout=out_f, stderr=err_f, start_new_session=True)
    try:
        rc = proc.wait(timeout=timeout_s)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        proc.wait()
        rc = 124
sys.exit(128 + abs(rc) if rc < 0 else rc)
PY
    RC=$?
  fi
  timed_out=false
  if [ "$RC" -eq 124 ]; then
    timed_out=true
  fi
  printf '{"exit":%d,"timed_out":%s}\n' "$RC" "$timed_out" >"$status_file"
}

if [ -n "$EVIDENCE" ]; then
  : >"$EVIDENCE/matrix.tsv"
fi
PROBE_COUNT=0

for path in "$PROBES"/*.ko; do
  [ -e "$path" ] || continue
  file=$(basename "$path")
  name=${file%.ko}
  PROBE_COUNT=$((PROBE_COUNT + 1))

  if [ -n "$EVIDENCE" ]; then
    s_out="$EVIDENCE/raw/$name.single.stdout"
    s_err="$EVIDENCE/raw/$name.single.stderr"
    s_st="$EVIDENCE/raw/$name.single.status.json"
    p_out="$EVIDENCE/raw/$name.project.stdout"
    p_err="$EVIDENCE/raw/$name.project.stderr"
    p_st="$EVIDENCE/raw/$name.project.status.json"
  else
    s_out="$WORK/single.stdout"
    s_err="$WORK/single.stderr"
    s_st="$WORK/single.status.json"
    p_out="$WORK/project.stdout"
    p_err="$WORK/project.stderr"
    p_st="$WORK/project.status.json"
  fi

  single_dir="$WORK/single-$name"
  mkdir -p "$single_dir"
  cp "$path" "$single_dir/$file"
  run_in "$single_dir" "$s_out" "$s_err" "$s_st" "$KOVENC" run "$file"
  single=$(classify_files "$RC" "$s_out" "$s_err")
  rm -rf "$single_dir"

  project="$WORK/$name"
  mkdir -p "$project/src/app"
  printf 'schema = "koven.project"\nversion = 1\n\n[project]\nlanguage-version = "1"\nname = "probe"\nsource-roots = ["src"]\n' \
    >"$project/project.toml"
  { printf 'package app\n'; cat "$path"; } >"$project/src/app/main.ko"
  run_in "$project" "$p_out" "$p_err" "$p_st" "$KOVENC" run --project project.toml --entry app.main
  unit=$(classify_files "$RC" "$p_out" "$p_err")
  rm -rf "$project"

  printf '%s\t%s\t%s\n' "$name" "$single" "$unit"
  if [ -n "$EVIDENCE" ]; then
    printf '%s\t%s\t%s\n' "$name" "$single" "$unit" >>"$EVIDENCE/matrix.tsv"
  fi
done

if [ -n "$EVIDENCE" ]; then
  python3 - "$EVIDENCE/manifest.json" "$KOVENC" "$PROBES" "$PROBE_COUNT" <<'PY'
import json, sys
out_path, kovenc_p, probes_p, count_s = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
manifest = {
    "schema": "koven.conformance-matrix-manifest.v1",
    "kovenc": kovenc_p,
    "probes_dir": probes_p,
    "probe_count": count_s,
    "matrix_file": "matrix.tsv",
    "raw_dir": "raw",
}
with open(out_path, "w", encoding="utf-8") as fh:
    json.dump(manifest, fh, ensure_ascii=True, indent=2)
    fh.write("\n")
PY
fi
