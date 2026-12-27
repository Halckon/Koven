#!/usr/bin/env bash
# Build both reference CLIs as the unprivileged user in the Ubuntu 26.04 job.
set -euo pipefail
: "${WORK:?}" "${EVIDENCE:?}"
export LC_ALL=C TZ=UTC
ledger_only=false
if [[ "${1:-}" == "--ledger-only" ]]; then ledger_only=true; fi
mkdir -p "$WORK/upstream/bin" "$WORK/extended/legacy-bin"
cd "$WORK/upstream"
ledger_rev=81c26c7b97cb511a5d274dd4017a289ef820877b
legacy_rev=b4dbe7ec2ac6193c262b49cfdaede31a1af0e5f5
git init -q ledger
git -C ledger fetch -q --depth=1 https://github.com/ledger/ledger.git "$ledger_rev"
git -C ledger checkout -q --detach FETCH_HEAD
test "$(git -C ledger rev-parse HEAD)" = "$ledger_rev"
extras=()
printf 'ledger/ledger\t%s\n' "$ledger_rev" >> "$EVIDENCE/upstream.tsv"
if ! "$ledger_only"; then
    extras+=(libevent-dev)
    git init -q bean-legacy
    git -C bean-legacy fetch -q --depth=1 https://github.com/beanstalkd/beanstalkd.git tag v1.4.6
    git -C bean-legacy checkout -q --detach v1.4.6
    test "$(git -C bean-legacy rev-parse HEAD)" = "$legacy_rev"
    printf 'beanstalkd/beanstalkd@v1.4.6\t%s\n' "$legacy_rev" >> "$EVIDENCE/upstream.tsv"
fi

# Use the signed release pocket only. Download and unpack into WORK without
# installing packages or running the image's system-wide apt cache cleanup.
deps="$WORK/ledger-deps"
prefix="$deps/usr"
libs="$prefix/lib/x86_64-linux-gnu"
(
    mkdir -p "$deps/lists/partial"
    cd "$deps"
    echo 'deb [signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg] https://archive.ubuntu.com/ubuntu resolute main universe' > ubuntu.list
    echo '#clear APT::Update::Post-Invoke;' > apt.conf
    apt=(apt-get -c "$deps/apt.conf" -o Dir::State::lists="$deps/lists" -o Dir::Cache="$deps"
         -o Dir::Etc::sourcelist="$deps/ubuntu.list" -o Dir::Etc::sourceparts=- -o Acquire::Retries=3)
    "${apt[@]}" -o APT::Update::Error-Mode=any update
    "${apt[@]}" download cmake cmake-data libarchive13t64 libjsoncpp26 librhash1 libuv1t64 \
        libboost1.90-dev libboost-{date-time,iostreams,random,regex}1.90-dev \
        libbz2-dev libzstd-dev libicu-dev libicu78 libgmp-dev libmpfr-dev "${extras[@]}"
    sha256sum *.deb > "$EVIDENCE/ledger-legacy-debs.sha256"
    # GNU tar fails to create nested directories on the local amd64 emulator.
    for package in *.deb; do
        dpkg-deb --fsys-tarfile "$package" | python3 -c \
            'import sys, tarfile; tarfile.open(fileobj=sys.stdin.buffer, mode="r|").extractall(filter="data")'
    done
)

if ! "$ledger_only"; then
    legacy="$WORK/extended/legacy-bin/real-1.4.6"
    (
        cd bean-legacy
        version=$(sh version.sh)
        test "$version" = 1.4.6
        # Linux configure.in feature results and Makefile.am sources. Libevent 2
        # moved the callback inside ev_evcallback. Load stdio before the old
        # dprintf macro to avoid conflicting with the glibc declaration.
        printf '#define VERSION "%s"\n' "$version" > config.h
        clang -O2 -std=gnu17 -include stdio.h -DHAVE_STDINT_H=1 -DHAVE_FDATASYNC=1 -DHAVE_POSIX_FALLOCATE=1 \
            -Dev_callback=ev_evcallback.evcb_cb_union.evcb_callback -I"$prefix/include" \
            beanstalkd.c binlog.c conn.c job.c ms.c net.c port.c pq.c primes.c prot.c tube.c util.c \
            "$libs/libevent.a" -o "$legacy"
    )
    test "$("$legacy" -v)" = "beanstalkd 1.4.6"
fi

# The harness strips LD_LIBRARY_PATH. Embed the search path for ICU including
# indirect libicudata, and use the image's own GMP and MPFR runtime libraries.
(
    export PATH="$prefix/bin:$PATH" LD_LIBRARY_PATH="$libs"
    cmake -S ledger -B ledger-build -DCMAKE_C_COMPILER=clang -DCMAKE_CXX_COMPILER=clang++ \
        -DBUILD_LIBRARY=OFF -DBoost_USE_STATIC_LIBS=ON -DCMAKE_PREFIX_PATH="$prefix" \
        -DGMP_LIB=/usr/lib/x86_64-linux-gnu/libgmp.so.10 -DMPFR_LIB=/usr/lib/x86_64-linux-gnu/libmpfr.so.6 \
        -DCMAKE_CXX_FLAGS_RELEASE="-O2 -DNDEBUG" -DCMAKE_EXE_LINKER_FLAGS="-L$libs -Wl,--disable-new-dtags" \
        -DCMAKE_BUILD_RPATH="$libs"
    grep -Fx '#define HAVE_BOOST_REGEX_UNICODE 1' ledger-build/system.hh
    cmake --build ledger-build --parallel 2 --target ledger
)
cp ledger-build/ledger bin/ledger
bin/ledger --version | grep -F 'Ledger 3.4.1-20251025 (Release)'
if "$ledger_only"; then
    (cd "$WORK" && sha256sum upstream/bin/ledger) > "$EVIDENCE/ledger.sha256"
    exit 0
fi
python3 -B ledger/test/RegressTests.py --ledger "$PWD/bin/ledger" --sourcepath "$PWD/ledger" \
    "$PWD/ledger/test/baseline/cmd-accounts.test"
(cd "$WORK" && sha256sum upstream/bin/ledger extended/legacy-bin/real-1.4.6) > "$EVIDENCE/ledger-legacy.sha256"
