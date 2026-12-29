"""Replay pinned libpng samples and two CTests through an explicit png.run output."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import sys
import zlib


REVISION = "cd08bc1a156bbea2a981977936c7405d985a06f6"
IMAGES = {
    "pngtest": ("pngtest.png", "b7a468324556bf6924058acb0fb477320355da0d864728e614be83ffa6966148"),
    "pngtest-png-3": ("contrib/testpngs/png-3/cicp-display-p3_reencoded.png",
                      "e162b7af4677c088f8ae584d1f0cbc852901e020fdfa0f41b54b4e001b7a2d23"),
    "rgba16": ("contrib/testpngs/rgb-alpha-16.png",
               "3ad2152ee0de2aaa8745757a9ff5e90a30b6e84365bd90f450286eb2734bd78a"),
    "gray1": ("contrib/testpngs/gray-1-tRNS.png",
              "2e31d68e0073b66c8077f5db7cbde1dc7edcf0a66839b1330b9cc972f4f7a604"),
}
CTESTS = ("pngtest", "pngtest-png-3")
PROBE_CONTROLS = ("same", "relative", "absolute", "symlink", "hardlink", "option")
# A second path requests output from png.run. Only the adapter must reject it.
ADAPTER_CONTROLS = (*PROBE_CONTROLS, "option-pair")
SIGNATURE = b"\x89PNG\r\n\x1a\n"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def run(cwd, *args):
    p = subprocess.run(args, cwd=cwd, capture_output=True, timeout=40)
    if p.returncode or p.stderr:
        raise ValueError((args, p.returncode, p.stderr, p.stdout[-1000:]))
    return p.stdout


def inflate(data):
    dec = zlib.decompressobj()
    raw = dec.decompress(data) + dec.flush()
    if not dec.eof or dec.unused_data or dec.unconsumed_tail:
        raise ValueError("expected a single complete zlib stream")
    return raw


def stream(data):
    """Check chunk framing and compare iTXt content across compression choices."""
    if data[:8] != SIGNATURE:
        raise ValueError("PNG signature")
    pos = 8
    metadata, idats = [], []
    while pos < len(data):
        n, kind = struct.unpack_from(">I4s", data, pos)
        body = data[pos+8:pos+8+n]
        if zlib.crc32(kind+body) != struct.unpack_from(">I", data, pos+8+n)[0]:
            raise ValueError(("CRC", kind))
        if pos == 8:
            if kind != b"IHDR" or n != 13:
                raise ValueError("IHDR")
            metadata.append(("IHDR", body.hex()))
        elif kind == b"IDAT":
            if idats and metadata[-1][0] != "IDAT":
                raise ValueError("split IDAT run")
            if not idats:
                metadata.append(("IDAT", ""))
            idats.append(body)
        else:
            if kind == b"iTXt":
                key, rest = body.split(b"\0", 1)
                lang, title, text = rest[2:].split(b"\0", 2)
                if rest[:2] not in (b"\x01\0", b"\0\0"):
                    raise ValueError("iTXt compression")
                body = b"\0".join([key, lang, title, inflate(text) if rest[0] else text])
            metadata.append((kind.decode(), digest(body)))
        pos += n+12
        if kind == b"IEND" and not n and pos == len(data):
            return metadata, inflate(b"".join(idats))
    raise ValueError("missing IEND")


def expected(data, samples):
    """Compute all residuals independently. First minimum wins both ties."""
    width, height, depth, color = struct.unpack_from(">IIBB", data, 16)
    bits = depth * {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[color]
    step, stride = (bits+7)//8, (width*bits+7)//8
    if len(samples) != height*stride:
        raise ValueError("sample length")
    if not data[28]:
        return residuals(samples, height, stride, step)
    # Adam7 as a repeating 8x8 tile. Select the samples assigned to each
    # pass independently of the Koven start/step calculation.
    tile = ("16462646", "77777777", "56565656", "77777777",
            "36463646", "77777777", "56565656", "77777777")
    out = bytearray()
    for phase in "1234567":
        rows = []
        for y in range(height):
            xs = [x for x in range(width) if tile[y % 8][x % 8] == phase]
            if not xs:
                continue
            row = samples[y*stride:(y+1)*stride]
            if bits >= 8:
                rows.append(b"".join(row[x*step:(x+1)*step] for x in xs))
            else:
                packed = bytearray((len(xs)*bits+7)//8)
                for i, x in enumerate(xs):
                    val = row[x*bits//8] >> (8-bits-x*bits%8)
                    packed[i*bits//8] |= (val & ((1 << bits)-1)) << (8-bits-i*bits%8)
                rows.append(bytes(packed))
        if rows:
            out.extend(residuals(b"".join(rows), len(rows), len(rows[0]), step))
    return bytes(out)


def residuals(samples, height, stride, step):
    out = bytearray()
    for y in range(height):
        rows = [bytearray() for _ in range(5)]
        for x in range(stride):
            i = y*stride+x
            a = samples[i-step] if x >= step else 0
            b = samples[i-stride] if y else 0
            c = samples[i-stride-step] if y and x >= step else 0
            paeth = min((a, b, c), key=lambda n: abs(n-(a+b-c)))
            for row, pred in zip(rows, (0, a, b, (a+b)//2, paeth)):
                row.append((samples[i]-pred) & 255)
        best = min(range(5), key=lambda f: sum(min(v, 256-v) for v in rows[f]))
        out.append(best)
        out.extend(rows[best])
    return bytes(out)


def fixture(rows, mode=0):
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind+body))

    header = struct.pack(">IIBBBBB", len(rows[0]), len(rows), 8, 0, 0, 0, 0)
    scanlines = b"".join(bytes([mode])+row for row in rows)
    return SIGNATURE + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(scanlines)) + chunk(b"IEND", b"")


def controls(exe, root, source, adapter=False):
    for case in ADAPTER_CONTROLS if adapter else PROBE_CONTROLS:
        cwd = root / case
        cwd.mkdir()
        default = cwd / "pngout.png"
        src = cwd / "image.png" if case in ("symlink", "hardlink", "option-pair") else default
        src.write_bytes(source)
        args = [src.name]
        if case == "relative":
            args = ["./pngout.png"]
        if case == "absolute":
            args = [str(src)]
        if case == "symlink":
            default.symlink_to(src.name)
        if case == "hardlink":
            os.link(src, default)
        if case.startswith("option"):
            (cwd / "-m").write_bytes(source)
            args = ["-m"] if case == "option" else ["-m", src.name]

        def snapshot():
            return {p.name: (p.read_bytes(), p.lstat().st_ino, p.stat().st_mtime_ns) for p in cwd.iterdir()}

        before = snapshot()
        p = subprocess.run([exe, *args], cwd=cwd, capture_output=True, timeout=20)
        want = (2, b"", b"unsupported replay arguments\n") if adapter else (0, b"91 69\n", b"")
        if (p.returncode, p.stdout, p.stderr) != want or before != snapshot():
            raise ValueError(("read-only control", case, adapter))


def replay(args, name, src, side, program):
    # Preserve the generated scripts and test arguments. Only the executable
    # in a private CTest registration changes. Both programs read private copies.
    tree = src.parent / side
    tree.mkdir()
    cache = dict(line.strip().split(":INTERNAL=", 1) for line in
                 (args.ctest_build / "CMakeCache.txt").read_text().splitlines() if ":INTERNAL=" in line)
    build = Path(cache["CMAKE_CACHEFILE_DIR"])
    repo = Path(cache["CMAKE_HOME_DIRECTORY"])
    original = repo / IMAGES[name][0]
    registration = (args.ctest_build / "CTestTestfile.cmake").read_text()
    old = f'-DTEST_COMMAND={build}/pngtest"'
    bridge = tree / "bridge"
    if (build.resolve() != args.ctest_build.resolve() or repo.resolve() != args.libpng_repo.resolve()
            or registration.count(old) != len(CTESTS)):
        raise ValueError("expected the pinned, single-configuration libpng CTest build")
    (tree / "CTestTestfile.cmake").write_text(registration.replace(old, '-DTEST_COMMAND=./bridge"'))
    output = tree / "roundtrip"
    argv = [str(program), str(src)]
    if side == "candidate":
        argv.append("pngout.png")
    bridge.write_text(f"""#!{sys.executable} -I
import os, sys
if sys.argv[1:] != {[str(original)]!r}:
    print('unsupported replay arguments', file=sys.stderr)
    sys.exit(2)
os.mkdir({str(output)!r}, 0o700)
os.chdir({str(output)!r})
os.execv({str(program)!r}, {argv!r})
""")
    bridge.chmod(0o700)
    if side == "candidate" and name == CTESTS[0]:
        controls(bridge, tree, src.read_bytes(), adapter=True)
    log = run(tree, cache["CMAKE_CTEST_COMMAND"], "-V", "--no-tests=error", "-R", f"^{name}$")
    if f"Running ./bridge {original}\n".encode() not in log or (tree / "pngout.png").exists():
        raise ValueError(("CTest bridge", name, side))
    artifact, = output.iterdir()
    if artifact.name != "pngout.png" or artifact.is_symlink():
        raise ValueError(("CTest output", name, side))
    return artifact


def check(args, name, data):
    work = args.output / name
    work.mkdir()
    src = work / "input.png"
    src.write_bytes(data)
    width, height = struct.unpack_from(">II", data, 16)
    stdout = f"{width} {height}\n".encode()
    samples = run(work, args.oracle, src)
    metadata, unpacked = stream(data)
    filtered = expected(data, samples)

    def verify(path, candidate):
        encoded = path.read_bytes()
        meta, raw = stream(encoded)
        if meta != metadata or run(work, args.oracle, path) != samples:
            raise ValueError(("metadata or pixels", path))
        if candidate and raw != filtered:
            raise ValueError(("adaptive filters", path))

    if run(work, args.candidate, src) != stdout or list(work.iterdir()) != [src]:
        raise ValueError(("read-only probe", name))
    dest, raw = work / "explicit.png", work / "samples.raw"
    if run(work, args.candidate, src, dest, raw) != stdout or raw.read_bytes() != samples:
        raise ValueError(("explicit output", name))
    verify(dest, True)
    # The timed two-path form must replace an existing output completely.
    rewritten = work / "rewrite.png"
    rewritten.write_bytes(dest.read_bytes()+b"trailer")
    if run(work, args.candidate, src, rewritten) != stdout or rewritten.read_bytes() != dest.read_bytes():
        raise ValueError(("explicit rewrite", name))
    default = work / "pngout.png"
    if default.exists() or b"PASS" not in run(work, args.pngtest, "-m", src):
        raise ValueError(("reference", name))
    verify(default, False)
    if name in CTESTS:
        for side, program in (("reference", args.pngtest), ("candidate", args.candidate)):
            artifact = replay(args, name, src, side, program)
            verify(artifact, side == "candidate")
            if artifact.read_bytes() != (dest if side == "candidate" else default).read_bytes():
                raise ValueError(("inconsistent CTest roundtrip", name, side))
    if src.read_bytes() != data:
        raise ValueError(("modified input", name))
    # libpng and zlib may choose different compressed bytes on different hosts.
    return dict(samples=digest(samples), unpacked=digest(unpacked), filtered=digest(filtered), metadata=metadata)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("candidate", "libpng_repo", "pngtest", "oracle", "ctest_build", "output"):
        parser.add_argument(key, type=Path)
    args = parser.parse_args()
    if not all(path.is_absolute() for path in vars(args).values()):
        parser.error("all paths must be absolute")
    if any(args.output.resolve().is_relative_to(p.resolve()) for p in (args.libpng_repo, args.ctest_build)):
        parser.error("use a new output directory outside the checkout and build")
    args.output.mkdir(mode=0o700)
    os.environ.update(TMPDIR=str(args.output), LC_ALL="C", TZ="UTC")
    revision = subprocess.check_output(["git", "-C", args.libpng_repo, "rev-parse", "HEAD"],
                                       text=True, stderr=subprocess.PIPE)
    if revision.strip() != REVISION:
        raise ValueError("libpng revision")
    cases = {}
    for name, (path, sha) in IMAGES.items():
        data = (args.libpng_repo / path).read_bytes()
        if digest(data) != sha:
            raise ValueError(("libpng image", path))
        if name == "pngtest":
            controls(args.candidate, args.output, data)
        cases[name] = dict(input=sha, **check(args, name, data))

    rng = random.Random(2118)
    zero = bytes(31)
    edge = bytes([127, 128, 129, 255, 0]*6+[0])
    rows = [zero, edge, edge, zero, zero, edge, edge[:-1]+b"\x01"] + [rng.randbytes(31) for _ in range(80)]
    cases["edges"] = check(args, "edges", fixture(rows))
    if cases["edges"]["samples"] != digest(b"".join(rows)):
        raise ValueError("boundary samples")
    invalid = args.output / "invalid.png"
    invalid.write_bytes(fixture([edge], 5))
    p = subprocess.run([args.candidate, invalid], cwd=args.output, capture_output=True, timeout=30)
    if (p.returncode, p.stdout, p.stderr) != (2, b"", b"invalid PNG filter\n") or (args.output / "pngout.png").exists():
        raise ValueError("invalid filter accepted")
    report = dict(revision=REVISION, entry="png.run", cases=cases, read_only=PROBE_CONTROLS,
                  adapter_rejections=ADAPTER_CONTROLS, bridged_ctests=CTESTS, invalid_filter_rejected=True)
    receipt = json.dumps(report, indent=2, sort_keys=True).encode() + b"\n"
    (args.output / "report.json").write_bytes(receipt)
    print(f"png.run {len(IMAGES)} pinned images + edges, invalid filter, {len(PROBE_CONTROLS)} read-only "
          f"and {len(ADAPTER_CONTROLS)} adapter controls, {len(CTESTS)} bridged CTests "
          "x reference/candidate passed", digest(receipt))


if __name__ == "__main__":
    main()
