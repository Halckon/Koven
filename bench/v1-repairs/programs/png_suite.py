"""Compare png.run and upstream pngtest on PNGSuite, testpngs and small Adam7 images."""
import argparse
import json
import os
from pathlib import Path
import random
import struct
import tempfile
import zlib

from png_filter_checks import REVISION, SIGNATURE, digest, expected, run, stream


MANIFESTS = {
    "pngsuite": "29ece54b487d946a791e1c08f4c7774146e17241e18e046a756b9b40b76b86e7",
    "testpngs": "a5b845a315efa8a8db8c26d03b4d3c1c9cfe609d79310761d2565681663ba928",
}
SIZES = ((1, 1), (1, 9), (9, 1), (3, 5), (13, 11))


def upstream(repo):
    if run(repo, "git", "rev-parse", "HEAD").decode().strip() != REVISION:
        raise ValueError("libpng revision")
    images = {}
    for folder, manifest in MANIFESTS.items():
        # Only the immediate children belong to this set, not badpal, crashers or png-3.
        group = {p.name: p.read_bytes() for p in sorted((repo / "contrib" / folder).glob("*.png"))}
        entries = (name.encode()+b"\0"+digest(data).encode() for name, data in group.items())
        if digest(b"".join(entries)) != manifest or images.keys() & group.keys():
            raise ValueError(("libpng filenames or contents", folder))
        images.update(group)
    return images


def chunk(kind, body):
    return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind+body))


def small_images():
    """Feed unfiltered random pass bytes, including nonzero unused low bits, to both decoders."""
    rng = random.Random(1548)
    for color, channels in ((0, 1), (2, 3), (3, 1), (4, 2), (6, 4)):
        for depth in (1, 2, 4, 8, 16):
            if (depth < 8 and channels > 1) or (depth == 16 and color == 3):
                continue
            palette = chunk(b"PLTE", rng.randbytes(3 << depth)) if color == 3 else b""
            for width, height in SIZES:
                header = struct.pack(">IIBBBBB", width, height, depth, color, 0, 0, 1)
                rows = bytearray()
                for x, y, dx, dy in ((0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4),
                                     (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)):
                    count = len(range(x, width, dx))
                    if count:
                        for _ in range(y, height, dy):
                            rows.append(0)
                            rows.extend(rng.randbytes((count*channels*depth+7)//8))
                yield f"adam7-{color}-{depth}-{width}x{height}.png", (
                    SIGNATURE + chunk(b"IHDR", header) + palette
                    + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def check(args, work, name, data):
    src, dest, raw = work / "input.png", work / "candidate.png", work / "samples.raw"
    src.write_bytes(data)
    width, height, depth, color, _, _, mode = struct.unpack_from(">IIBBBBB", data, 16)
    dimensions = f"{width} {height}\n".encode()
    metadata, scanlines = stream(data)
    samples = run(work, args.samples, src)
    before = src.stat()
    if (run(work, args.candidate, src) != dimensions or list(work.iterdir()) != [src]
            or src.stat().st_ino != before.st_ino or src.stat().st_mtime_ns != before.st_mtime_ns
            or src.read_bytes() != data):
        raise ValueError((name, "read-only probe"))
    if run(work, args.candidate, src, dest, raw) != dimensions or src.read_bytes() != data:
        raise ValueError((name, "explicit output"))
    reference = work / "pngout.png"
    if reference.exists() or b"PASS" not in run(work, args.pngtest, "-m", src):
        raise ValueError((name, "pngtest"))
    ref = reference.read_bytes()
    ref_meta, _ = stream(ref)
    # pngtest writes sBIT before gAMA on these three palette inputs.
    if name in ("basn3p02.png", "basn3p04.png", "ch1n3p04.png") and ref_meta != metadata:
        ref_meta[1:3] = reversed(ref_meta[1:3])
    if (ref[16:29] != data[16:29] or ref_meta != metadata or run(work, args.samples, reference) != samples
            or src.read_bytes() != data):
        raise ValueError((name, "pngtest roundtrip"))

    encoded = dest.read_bytes()
    meta, filtered = stream(encoded)
    # Score filters in the emitted layout, so a lost Adam7 flag is a separate failure.
    checks = dict(interlace=encoded[28] == mode,
                  metadata=encoded[16:28] == data[16:28] and meta[1:] == metadata[1:],
                  decoded=raw.read_bytes() == samples, roundtrip=run(work, args.samples, dest) == samples,
                  adaptive=filtered == expected(encoded, samples))
    return dict(width=width, height=height, depth=depth, color=color, interlace=mode, output_interlace=encoded[28],
                samples=digest(samples), scanlines=digest(scanlines), filtered=digest(filtered),
                failed=[key for key, ok in checks.items() if not ok])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("candidate", "libpng_repo", "pngtest", "samples", "report"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    if args.report.exists() or args.report.is_relative_to(args.libpng_repo):
        parser.error("use a new report path outside the libpng checkout")
    os.environ.update(LC_ALL="C", TZ="UTC")
    images = upstream(args.libpng_repo)
    pinned = len(images)
    images.update(small_images())
    cases = {}
    for name, data in images.items():
        with tempfile.TemporaryDirectory(dir=args.report.parent) as tmp:
            cases[name] = check(args, Path(tmp), name, data)
    report = dict(revision=REVISION, manifests=MANIFESTS, upstream=pinned, generated=len(images)-pinned, cases=cases)
    receipt = json.dumps(report, indent=2, sort_keys=True).encode()+b"\n"
    with args.report.open("xb") as out:
        out.write(receipt)
    failures = [name for name, case in cases.items() if case["failed"]]
    print(f"PNG {pinned} upstream + {len(images)-pinned} generated, {len(failures)} failed", digest(receipt))
    return int(bool(failures))


if __name__ == "__main__":
    raise SystemExit(main())
