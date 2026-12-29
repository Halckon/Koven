#!/usr/bin/env bash
# Absolute paths, fresh output directory. Build against the same checkout as leveldbutil.
set -euo pipefail
: "${K:?}" "${P:?}" "${UP:?}" "${GT:?}" "${OUT:?}"
dir="$(cd "$(dirname "$0")" && pwd)"
src="$UP/leveldb"
build="$UP/level-build"
test "$(git -C "$src" rev-parse HEAD)" = 29465588d3dfdc80fba5e198037582b8fdb5dd60
test "$(git -C "$src" rev-parse HEAD:third_party/googletest)" = "$(git -C "$GT" rev-parse HEAD)"
for repo in "$src" "$GT"; do
    test -z "$(git -C "$repo" status --porcelain)"
done
home=$(sed -n 's/^CMAKE_HOME_DIRECTORY:INTERNAL=//p' "$build/CMakeCache.txt")
test "$home" -ef "$src"
mkdir -m 700 "$OUT"
cd "$OUT"
mkdir receipts
(cd "$build" && sha256sum libleveldb.a leveldbutil) > receipts/level-build.sha256
for name in dump write restore snapshot; do
    "$K" build --project "$P/storage/project.toml" --entry "logfile.$name" -o "$name"
done
python3 -B "$dir/../book_probes.py" "$K" receipts/leveldb-probes.json --leveldb
python3 -B "$dir/../book_probes.py" "$K" receipts/nested.json --nested
for name in level_ref level_fixture db_fixture table_fixture; do
    input="$dir/$name.cc"
    if [[ $name == level_fixture ]]; then input="$dir/../level_fixture.cc"; fi
    c++ -std=c++17 -O2 -fno-rtti -Wall -Wextra -Werror -I"$src" -I"$src/include" "$input" \
        "$build/libleveldb.a" -pthread -o "$name"
done
python3 -B "$dir/check_reference.py" level_ref | tee receipts/reference.txt
python3 -B "$P/level_checks.py" dump "$build/leveldbutil" --create level_fixture --evidence legacy
(cd legacy && sha256sum *) > receipts/legacy.sha256
python3 -B "$P/level_write_checks.py" write receipts/frames.json
for suite in level_roundtrip level_recovery; do
    python3 -B "$P/$suite.py" level_ref write dump restore "$build/leveldbutil" "receipts/$suite.json"
done

python3 -B "$P/level_db_checks.py" db_fixture snapshot receipts/db.json
python3 -B "$P/level_directory.py" snapshot receipts/manifest.json
python3 -B "$P/level_table_checks.py" level_fixture table_fixture snapshot dump "$build/leveldbutil" receipts/tables.json

gt="$GT/googletest"
(cd "$src" && sha256sum db/log_test.cc db/write_batch_test.cc db/filename_test.cc db/version_edit_test.cc) > receipts/upstream.sha256
c++ -std=c++17 -O1 -fno-rtti -DLEVELDB_PLATFORM_POSIX=1 -I"$src" -I"$src/include" -I"$build/include" \
    -I"$gt" -I"$gt/include" "$src/db/log_test.cc" "$src/db/write_batch_test.cc" \
    "$src/db/filename_test.cc" "$src/db/version_edit_test.cc" \
    "$gt/src/gtest-all.cc" "$gt/src/gtest_main.cc" "$build/libleveldb.a" -pthread -o logtests
./logtests --gtest_color=no > gtest.log
grep -F '[  PASSED  ] 46 tests.' gtest.log
grep -F '[ RUN      ]' gtest.log > receipts/upstream-tests.txt
test "$(wc -l < receipts/upstream-tests.txt)" -eq 46
sha256sum dump write restore snapshot level_ref level_fixture table_fixture db_fixture logtests > receipts/executables.sha256
