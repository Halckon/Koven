#!/usr/bin/env bash
# Unpack only the signed Ubuntu release packages inside the job directory.
set -euo pipefail
deps="$WORK/numpy-deps"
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
    "${apt[@]}" download python3-numpy libblas3 liblapack3 libgfortran5 libquadmath0
    sha256sum *.deb > "$EVIDENCE/numpy-debs.sha256"
    for f in *.deb; do dpkg-deb -x "$f" "$deps"; done
)
export PYTHONPATH="$prefix/lib/python3/dist-packages"
export LD_LIBRARY_PATH="$libs/blas:$libs/lapack:$libs"
python3 -B "$P/fft_upstream.py" "$WORK/upstream/kissfft/test/testkiss.py" \
    "$WORK/upstream/bin/fftutil" "$WORK/fft" "$EVIDENCE/testkiss.json"
