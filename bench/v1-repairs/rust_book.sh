#!/usr/bin/env bash
# Tests use loopback only. The Rust Book server binds 127.0.0.1:7878.
set -euo pipefail
: "${WORK:?}" "${K:?}" "${P:?}" "${EVIDENCE:?}" "${BOOK:?}"
bin="$WORK/book-bin"
mkdir "$bin"
rev=0dc9b6b273e51160f839868c1b8287a4e4221cec
test "$(git -C "$BOOK" rev-parse HEAD)" = "$rev"
echo "$rev" > "$EVIDENCE/book-revision.txt"
compile() {
    local name=$1
    local listing=$2
    rustc --edition=2024 --crate-name "$name" --crate-type=rlib "$listing/src/lib.rs" -o "$bin/lib$name.rlib"
    rustc --edition=2024 --extern "$name=$bin/lib$name.rlib" "$listing/src/main.rs" -o "$bin/$name"
}
search="$BOOK/listings/ch12-an-io-project/listing-12-24"
web="$BOOK/listings/ch21-web-server/no-listing-07-final-code"
rustc --edition=2024 --test "$search/src/lib.rs" -o "$bin/tests"
"$bin/tests" | tee "$EVIDENCE/book-unit.txt"
grep -F '2 passed; 0 failed; 0 ignored' "$EVIDENCE/book-unit.txt"
compile minigrep "$search"
compile hello "$web"
python3 -B "$(dirname "$0")/book_probes.py" "$K" "$EVIDENCE/book-probes.json"
"$K" build --project "$P/network/project.toml" --entry server.pool -o "$bin/pool"
python3 -B "$P/pool_checks.py" "$BOOK" "$bin/hello" "$bin/pool" "$EVIDENCE/pool.json"
for entry in book testInsensitive run; do
    "$K" build --project "$P/text/project.toml" --entry "minigrep.$entry" -o "$bin/$entry"
done
python3 -B "$P/minigrep_checks.py" "$BOOK" "$bin/minigrep" "$bin/book" "$bin/testInsensitive" "$bin/run" "$EVIDENCE/mini.json"
(cd "$bin" && sha256sum minigrep hello book testInsensitive run pool) > "$EVIDENCE/book-binaries.sha256"
