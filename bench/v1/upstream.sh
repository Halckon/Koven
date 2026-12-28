#!/usr/bin/env bash
# All source checkouts and test output live below the runner's temporary
# directory. No credentials or previously generated executables are needed.
set -euo pipefail
: "${WORK:?}" "${EVIDENCE:?}"
if [[ $# == 0 ]]; then
    result=0
    for phase in go bbolt cron lox goawk vectors hash jq queue extras; do
        printf '::group::%s\n' "$phase"
        bash "$0" "$phase" || result=1
        printf '::endgroup::\n'
    done
    exit "$result"
fi
driver="$PWD/bench/v1/hosted.py"
mkdir -p "$WORK/upstream/bin" "$WORK/extended/ref"
cd "$WORK/upstream"
export LC_ALL=C TZ=UTC GOTOOLCHAIN=local
export GOCACHE="$WORK/gocache" GOMODCACHE="$WORK/gomod"
export PATH="$WORK/go/bin:$PATH"
checkout() {
    git init -q "$1"
    git -C "$1" fetch -q --depth=1 "https://github.com/$2.git" "$3"
    git -C "$1" checkout -q --detach FETCH_HEAD
    test "$(git -C "$1" rev-parse HEAD)" = "$3"
    printf '%s\t%s\n' "$2" "$3" >> "$EVIDENCE/upstream.tsv"
}
archive() {
    curl --retry 3 -fsSL --max-time 180 "$1" -o "$2"
    printf '%s  %s\n' "$3" "$2" | sha256sum --check -
}
case "$1" in
matrix-cli)
checkout plb2 attractivechaos/plb2 1181b3b83fea52ee85a66548845f8bf92e33fb67
clang -O2 plb2/src/c/matmul.c -o bin/matmul
;;
terminal-codec)
checkout kilo antirez/kilo 323d93b29bd89a2cb446de90c4ed4fea1764176e
checkout plb2 attractivechaos/plb2 1181b3b83fea52ee85a66548845f8bf92e33fb67
checkout pigz madler/pigz fe4894f57739e3039a2ffc2a2a360d35e19bacbe
checkout zlib madler/zlib 51b7f2abdade71cd9bb0e7a373ef2610ec6f9daf
clang -O2 -D_DEFAULT_SOURCE kilo/kilo.c -o bin/kilo
clang -O2 plb2/src/c/matmul.c -o bin/matmul
clang -O2 -I plb2/src/c "$GITHUB_WORKSPACE/repair/bench/v1-repairs/matmul_samples.c" -o "$WORK/samples"
(cd zlib && CC=clang CFLAGS="-O2 -fPIC" ./configure --static && make -j2 libz.a &&
    clang -O2 -I. -DHAVE_UNISTD_H test/minigzip.c libz.a -o ../bin/minigzip)
make -C pigz -j2 CC=clang CFLAGS="-O2 -I$WORK/upstream/zlib" LIBS="-lm -lpthread $WORK/upstream/zlib/libz.a" pigz
;;
rg-cli|xsv-cli)
if [[ "$1" == rg-cli ]]; then
    checkout ripgrep BurntSushi/ripgrep 669cb4c755db20b26c3af3d923c042ae224c7496
    dir=ripgrep; name=rg; test_name=integration
else
    checkout xsv BurntSushi/xsv 2b4cbaa0eecf7b507a612632fe00289b1b358c15
    dir=xsv; name=xsv; test_name=tests
fi
(
    cd "$dir"
    # Build the integration executable without running unrelated tests.
    export CARGO_TARGET_DIR="$WORK/rust-$name"
    cargo test --locked --no-run --test "$test_name" --message-format=json > "$WORK/$name-build.jsonl"
    python3 - "$name" "$test_name" "$WORK" <<'PYTHON'
import json, sys, shutil
from pathlib import Path
name, target, work = sys.argv[1:]
events = map(json.loads, (Path(work)/(name+"-build.jsonl")).read_text().splitlines())
binaries = {e["target"]["name"]: e["executable"] for e in events
            if e.get("reason") == "compiler-artifact" and e.get("executable")}
for key, filename in ((name, name), (target, name+"-test")):
    shutil.copy(binaries[key], Path(work)/"upstream/bin"/filename)
PYTHON
    git diff --exit-code HEAD --
)
;;
go)
archive https://go.dev/dl/go1.27.3.linux-amd64.tar.gz "$WORK/go.tar.gz" \
    65efbc80fdc1fa2cd2631cad5b481777a68e8725f34e89f50fc6ac714e379b40
tar -xzf "$WORK/go.tar.gz" -C "$WORK"
go version
;;
bbolt|bbolt-cli)
checkout bbolt etcd-io/bbolt eeed89eccab9a8ebfe00e5f6f18d5bbce20148e5
(cd bbolt && go build -mod=readonly -o ../bin/bbolt ./cmd/bbolt)
if [[ "$1" == bbolt ]]; then python3 "$driver" bbolt 129 bolt_cases; fi
;;
fft-cli)
checkout kissfft mborgerding/kissfft de93ec32a1bed6360d6c37a71bea4d984394bb42
(cd kissfft && clang -O2 -I. tools/fftutil.c kiss_fft.c kiss_fftr.c kiss_fftnd.c kiss_fftndr.c -lm -o ../bin/fftutil)
;;
cron|cron-cli)
checkout supercronic aptible/supercronic f3c366a413c50a240d91f52df125c3d5d2ad2896
mkdir "$WORK/cron"
cp -R supercronic/cronexpr "$WORK/cron/"
(cd "$WORK/cron" && go mod init github.com/aptible/supercronic && go build -o "$WORK/upstream/bin/cronexpr" ./cronexpr/cronexpr/main.go)
if [[ "$1" == cron ]]; then python3 "$driver" cron 70 cron_cases; fi
;;
lox)
checkout craftinginterpreters munificent/craftinginterpreters 71981404a0e283ef6a9981fbc9c71c1e57c8f23b
clang -O2 -std=c99 -Icraftinginterpreters/c craftinginterpreters/c/*.c -o bin/clox
python3 "$driver" lox 246 corpora lox
;;
goawk|goawk-cli)
checkout goawk benhoyt/goawk 3ac14d1fcb42a3a28b7b6d7c855edc33ae757c0c
(cd goawk && go build -mod=readonly -o ../bin/goawk .)
if [[ "$1" == goawk ]]; then python3 "$driver" goawk 464 corpora goawk; fi
;;
vectors)
python3 "$driver" vectors 821 awk_vectors
;;
hash)
checkout blake2 BLAKE2/BLAKE2 ed1974ea83433eba7b2d95c5dcd9ac33cb847913
(cd blake2/b2sum && clang -O2 -I../ref b2sum.c ../ref/blake2{b,s,bp,sp}-ref.c -o ../../bin/b2sum)
checkout BLAKE3 BLAKE3-team/BLAKE3 5598db50296ffeb363f7fe37e81c99fa5eb35121
(cd BLAKE3/b3sum && cargo build --locked --release && cp target/release/b3sum ../../bin/)
python3 "$driver" hash 1236 hash_cases
;;
b3-cli)
checkout BLAKE3 BLAKE3-team/BLAKE3 5598db50296ffeb363f7fe37e81c99fa5eb35121
(
    cd BLAKE3/b3sum
    export CARGO_TARGET_DIR="$WORK/b3-target"
    cargo test --locked --release --test cli_tests --no-run
    cp "$CARGO_TARGET_DIR/release/b3sum" ../../bin/
)
;;
level-cli|png-cli)
# The compiler build image does not include CMake.
archive https://github.com/Kitware/CMake/releases/download/v3.31.8/cmake-3.31.8-linux-x86_64.tar.gz cmake.tar.gz \
    630615d8e98ac33eba7fbe472626dff5c899c85af3c024585ae109166a6909d0
tar -xzf cmake.tar.gz
cmake=./cmake-3.31.8-linux-x86_64/bin/cmake
if [[ "$1" == png-cli ]]; then
    checkout libpng pnggroup/libpng cd08bc1a156bbea2a981977936c7405d985a06f6
    checkout zlib madler/zlib 51b7f2abdade71cd9bb0e7a373ef2610ec6f9daf
    (cd zlib && CC=clang CFLAGS="-O2 -fPIC" ./configure --static && make -j2 libz.a)
    "$cmake" -S libpng -B png-build -DPNG_SHARED=ON -DPNG_STATIC=ON -DPNG_TESTS=ON -DPNG_FRAMEWORK=OFF \
        -DCMAKE_BUILD_TYPE=Release -DCMAKE_C_COMPILER=clang -DZLIB_LIBRARY="$PWD/zlib/libz.a" \
        -DZLIB_INCLUDE_DIR="$PWD/zlib"
    "$cmake" --build png-build --target pngtest png_static -j2
    exit 0
fi
checkout leveldb google/leveldb 29465588d3dfdc80fba5e198037582b8fdb5dd60
"$cmake" -S leveldb -B level-build -DCMAKE_BUILD_TYPE=Release -DLEVELDB_BUILD_TESTS=OFF \
    -DLEVELDB_BUILD_BENCHMARKS=OFF -DHAVE_SNAPPY=OFF -DHAVE_ZSTD=OFF -DHAVE_CRC32C=OFF -DHAVE_TCMALLOC=OFF
"$cmake" --build level-build --target leveldbutil -j 3
;;
jq|jq-cli)
# GCC 15 defaults to C23. Oniguruma in jq 1.7.1 still uses pre-C23
# unspecified parameter lists for its callbacks.
checkout "$WORK/extended/ref/jq" jqlang/jq 71c2ab509a8628dbbad4bc7b3f98a64aa90d3297
archive https://github.com/jqlang/jq/releases/download/jq-1.7.1/jq-1.7.1.tar.gz jq.tar.gz \
    478c9ca129fd2e3443fe27314b455e211e0d8c60bc8ff7df703873deeee580c2
tar -xzf jq.tar.gz
(cd jq-1.7.1 && ./configure --disable-docs --disable-shared --with-oniguruma=builtin \
    --enable-all-static CFLAGS="-O2 -g0 -std=gnu17" && make -j 3 && cp jq ../bin/)
if [[ "$1" == jq ]]; then python3 "$driver" jq 738 corpora jq; fi
;;
queue)
checkout beanstalkd beanstalkd/beanstalkd 25085c5f090031fd7110613a77fd6f816681d801
make -C beanstalkd -j 2 CC=clang USE_SYSTEMD=no CFLAGS="-std=gnu17" beanstalkd
export CC=clang USE_SYSTEMD=no CFLAGS="-std=gnu17"
python3 "$driver" recovery 2 queue_persistence --current
python3 "$driver" queue 8 queue_cases '^binlog_(?!v5$)'
;;
extras|mongoose-cli)
checkout mongoose cesanta/mongoose 96cb3f81d145c30883f141fd2fc7b0963b01a422
make -C mongoose/tutorials/http/http-server CC=clang example
cp mongoose/tutorials/http/http-server/example bin/mongoose
if [[ "$1" == extras ]]; then python3 "$driver" extras; fi
;;
*) exit 2 ;;
esac
