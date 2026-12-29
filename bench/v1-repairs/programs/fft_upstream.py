"""Run the pinned testkiss.py unchanged, once per mode, with the same random samples."""
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import numpy


SCRIPT = "f587bd50e542e1ced5cc1492c84de7b8841d1d819745a8ad23adebb7c5305c7d"
SEED = 1449


def replay(driver, exe):
    if sha256(driver.read_bytes()).hexdigest() != SCRIPT:
        raise ValueError("unexpected testkiss.py")
    snr = {}
    # testkiss.py locates the utility by this relative name, with no CLI override.
    with tempfile.TemporaryDirectory() as tmp:
        # testkiss.py waits without checking the utility's exit code. Record
        # each status without intercepting the original input or output.
        tool = Path(tmp)/"fastfilt-float"
        tool.write_text('#!/bin/sh\n"$FFT_UTIL" "$@"\nstatus=$?\necho "$status" >> exits\nexit "$status"\n')
        tool.chmod(0o700)
        exits = Path(tmp)/"exits"
        for mode, flags in (("complex", []), ("real", ["-r"])):
            exits.write_text("")
            code = ("import runpy,sys,numpy; numpy.random.seed(int(sys.argv.pop(1))); "
                    "sys.argv.pop(0); runpy.run_path(sys.argv[0], run_name='__main__')")
            proc = subprocess.run([sys.executable, "-B", "-c", code, str(SEED), driver, *flags],
                                  cwd=tmp, capture_output=True, text=True, timeout=30,
                                  env=dict(os.environ, FFT_UTIL=str(exe), KISSFFT_DATATYPE="float", KISSFFT_OPENMP="0"))
            if exits.read_text().splitlines() != ["0"] * 3:
                raise ValueError((mode, "fftutil exit codes", exits.read_text(), proc.stderr))
            values = re.findall(r"SNR \(compared to NumPy\) : ([0-9.]+)dB", proc.stdout)
            snr[mode] = list(map(float, values))
            if proc.returncode or proc.stderr or len(values) != 3 or min(snr[mode]) < 90:
                raise ValueError((mode, proc.returncode, proc.stdout, proc.stderr))
    return snr


if __name__ == "__main__":
    script, reference, candidate, output = map(Path, sys.argv[1:])
    report = dict(script=SCRIPT, seed=SEED, numpy=numpy.__version__)
    for label, exe in (("reference", reference), ("candidate", candidate)):
        report[label] = replay(script.resolve(), exe.resolve())
        print(label, report[label])
    output.write_text(json.dumps(report, indent=2) + "\n")
