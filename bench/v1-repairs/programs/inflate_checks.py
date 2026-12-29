"""Exercise all fixed DEFLATE symbols, invalid codes and dynamic fallback."""
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import zlib

from gzip_checks import ENV, stream


def literal(n):
    if n < 144:
        return format(48+n, '08b')
    if n < 256:
        return format(400+n-144, '09b')
    if n < 280:
        return format(n-256, '07b')
    return format(192+n-280, '08b')


def fixed(payload):
    seq = '110' + payload + literal(256)  # final, fixed, symbols, EOB
    return bytes(int(seq[i:i+8][::-1], 2) for i in range(0, len(seq), 8))


def valid(exe, work, raw):
    stream(exe, work, raw, "-d", "-c", "--deflate", expected=zlib.decompress(raw, -15))


def invalid(exe, work, raw):
    try:
        zlib.decompress(raw, -15)
    except zlib.error:
        pass
    else:
        raise ValueError("invalid stream accepted by zlib")
    result = subprocess.run([exe, "-d", "-c", "--deflate"], cwd=work, input=raw,
                            capture_output=True, env=ENV, timeout=5)
    if result.returncode != 2 or result.stdout or not result.stderr:
        raise ValueError(("invalid DEFLATE", result.returncode, result.stderr[:100]))


def check(exe, work):
    literals = ''.join(literal(i) for i in range(256))
    valid(exe, work, fixed(literals))
    # Non-final stored history gives every distance a distinct source.
    history = bytes.fromhex('000080ff7f') + random.Random(616).randbytes(32768)
    lengths = ''.join(literal(i) + '0'*(0 if i == 285 else max(0,(i-257)//4-1)) + '00000'
                      for i in range(257,286))
    distances = ''.join(literal(257) + format(i, '05b') + '1'*max(0,i//2-1) for i in range(30))
    valid(exe, work, history + fixed(lengths + distances))
    for n in (286,287):
        invalid(exe, work, fixed(literal(n)))
    for d in (30,31):
        invalid(exe, work, fixed(literal(65) + literal(257) + format(d,'05b')))
    invalid(exe, work, fixed(literal(257)+'00000'))
    invalid(exe, work, fixed(literals)[:-1])
    # At least 257 distinct symbols force a fallback beyond the eight-bit table.
    for pad in range(16):
        data = bytes(range(256))*3 + b'x'*(2560+pad) + b'yz'*594
        encoder = zlib.compressobj(6, zlib.DEFLATED, -15, 8, zlib.Z_HUFFMAN_ONLY)
        raw = encoder.compress(data) + encoder.flush()
        if raw[0] & 7 != 5:
            raise ValueError("expected a final dynamic block")
        valid(exe, work, raw)
    # A repeated pattern forces a length/distance pair in a dynamic block.
    data = b"abcde"*1000
    encoder = zlib.compressobj(6, zlib.DEFLATED, -15)
    raw = encoder.compress(data) + encoder.flush()
    if raw[0] & 7 != 5 or len(raw) >= 100 or zlib.decompress(raw, -15) != data:
        raise ValueError("missing dynamic back-reference")
    valid(exe, work, raw)
    invalid(exe, work, raw[:-1])
    print("DEFLATE: all fixed symbols and distances, 17 dynamic blocks, 7 rejects")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        check(Path(sys.argv[1]).resolve(), Path(folder))
