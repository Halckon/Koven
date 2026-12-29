"""Compare native pigz -lt recovery and the survey's strict inflater diagnostics."""
import argparse
import gzip
from pathlib import Path
import struct
import zlib

from gzip_list_checks import run


# DEFLATE test vectors from zlib test/infcover.c cover_inflate, followed by
# a reserved fixed literal/length and partial stored, fixed and dynamic blocks.
VECTORS = {
    "0000000000": "invalid stored block",
    "06": "reserved block type",
    "fc0000": "invalid dynamic alphabet",
    "0400feff": "incomplete Huffman alphabet",
    "0400244900": "repeat without preceding length",
    "040024e9ffff": "code length overrun",
    "040024e9ff6d": "missing end of block",
    "048049922449922471ffff931100": "oversubscribed Huffman alphabet",
    "04804992244992240fb4ffffc384": "incomplete Huffman alphabet",
    "04c0810800000000207feb0b0000": "invalid Huffman symbol",
    "027effff": "reserved distance",
    "0cc081000000000090ff6b0400": "invalid back-reference or output limit",
    "1b0300": "reserved length",
    "010300fcff00": "truncated DEFLATE stream",
    "6364": "truncated DEFLATE stream",
    "05c0": "truncated DEFLATE stream",
}


def png_image(raw):
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))

    header = struct.pack(">IIBBBBB", 1, 1, 8, 0, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) +
            chunk(b"IDAT", b"\x78\x9c" + raw + bytes(4)) + chunk(b"IEND", b""))


def strict_order(exe, reference):
    # -dc diagnoses the first bad field. pigz -lt requires a complete trailer
    # before checking CRC, and skips malformed headers without aborting.
    text = gzip.compress(b"abc", mtime=0)
    extra = bytes.fromhex("1f8b08040000000000ffffffffffffffffffffff")
    short = bytes.fromhex("1f8b08060000000000ff")
    cases = [
        (short, b"invalid gzip header"),
        (short+b"\0", b"invalid gzip header"),
        (short+b"\x01", b"invalid gzip header"),
        (text[:-8]+bytes(3), b"truncated field"),
        (text[:-8]+bytes(4), b"gzip CRC mismatch"),
        (text[:-8]+bytes(7), b"gzip CRC mismatch"),
        (text[:-4], b"truncated field"),
        (extra, b"invalid input range"),
        (extra[:3]+b"\x0c"+extra[4:], b"truncated name or comment"),
        (extra[:3]+b"\x06"+extra[4:], b"truncated field"),
        (text[:3]+b"\x0a"+text[4:10]+b"longname\0", b"truncated field"),
    ]
    failures = []
    for index, (raw, error) in enumerate(cases):
        strict = run(exe, ["-dc"], raw, {})
        if strict != (2, b"", error+b"\n"):
            failures.append((index, "-dc", error, strict))
        for option in ("-l", "-lt"):
            expected = run(reference, [option], raw, {})
            listing = run(exe, [option], raw, {})
            if listing != expected:
                failures.append((index, option, expected, listing))
    if failures:
        raise ValueError(failures)
    print(f"{len(cases)} strict diagnostic order and paired listing checks passed")


def verify(exe, reference, png):
    strict_order(exe, reference)
    good = gzip.compress(b"still readable", mtime=0)
    files = {"valid.gz": good}
    failed = 0
    for vector, error in VECTORS.items():
        raw = bytes.fromhex(vector)
        expected = (2, b"", error.encode() + b"\n")
        strict = run(exe, ["-dc", "--deflate"], raw, {})
        if strict != expected:
            raise ValueError((vector, expected, strict))
        if png and not error.startswith("truncated"):
            image = run(png, ["bad.png", "output.png"], b"", {"bad.png": png_image(raw)})
            if image != expected:
                raise ValueError((vector, expected, image))
        files["bad.gz"] = good[:10] + raw
        args = ["-lt", "bad.gz", "valid.gz"]
        expected = run(reference, args, b"", files)
        actual = run(exe, args, b"", files)
        if expected[0] != 1 or b"valid\n" not in expected[1] or b"corrupted -- " not in expected[2]:
            raise ValueError((vector, "unexpected reference", expected))
        if actual != expected:
            print(vector, "expected", expected, "actual", actual)
            failed += 1
    if failed:
        raise ValueError(f"{failed}/{len(VECTORS)} corrupt listings differed")
    print(f"{len(VECTORS)} corrupt listings and strict raw checks passed")
    if png:
        print("13 strict PNG checks passed")
    files["bad.gz"] = good + good[:10] + bytes.fromhex("1b0300")
    args = ["-lt", "bad.gz", "-", "valid.gz", "bad.gz"]
    data = good[:10] + bytes.fromhex("0400244900")
    expected = run(reference, args, data, files)
    actual = run(exe, args, data, files)
    if actual != expected:
        raise ValueError(("mixed members and operands", expected, actual))
    print("mixed bad members, stdin and valid operands passed")
    # The survey budget applies across members. At the first byte over
    # 64 MiB all preceding rows survive, but no extra member or total.
    prefix = gzip.compress(bytes(1 << 20), mtime=0)*64
    expected = run(reference, ["-lt"], prefix, {})
    if expected[0] or expected[2] or b"67108864" not in expected[1]:
        raise ValueError(("limit reference", expected))
    rows = expected[1].rsplit(b"\n", 2)[0] + b"\n"
    result = run(exe, ["-lt"], prefix+gzip.compress(b"x", mtime=0), {}, timeout=45)
    if result != (2, rows, b"output limit\n"):
        raise ValueError(("listing limit", result))
    print("64 MiB cumulative listing limit passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pigz", type=Path)
    parser.add_argument("upstream", type=Path)
    parser.add_argument("--png", type=Path)
    args = parser.parse_args()
    verify(args.pigz.resolve(), args.upstream.resolve(), args.png and args.png.resolve())
