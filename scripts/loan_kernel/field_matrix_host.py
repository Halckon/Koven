"""用一次离线 Cargo 调用，按源码传入次序返回 Phase 2 宿主的首条判定。"""

from pathlib import Path
import subprocess


HOST = Path(__file__).resolve().parent / "phase2_replay"


def run(sources: list[Path], *, local_owner=False) -> tuple[str, list[tuple]]:
    flags = ["--local-owner"] if local_owner else []
    try:
        process = subprocess.run(
            ["cargo", "run", "--quiet", "--locked", "--offline", "--example", "field_reborrow_matrix",
             "--", *flags, *(source.absolute() for source in sources)],
            cwd=HOST, stdout=subprocess.PIPE, timeout=300,
        )
    except subprocess.TimeoutExpired:
        return "TIMEOUT", []
    except OSError:
        return "START_ERROR", []
    if process.returncode != 0:
        return "PROCESS_ERROR", []

    # 半批结果或错位行不得进入逐例对照。宿主的错误详情直接写入 stderr。
    lines = process.stdout.splitlines(keepends=True)
    if len(lines) != len(sources):
        return "PROTOCOL_ERROR", []
    rows = []
    for index, (source, line) in enumerate(zip(sources, lines)):
        if not line.endswith(b"\n"):
            return "PROTOCOL_ERROR", []
        fields = line[:-1].split(b"\t")
        if len(fields) < 2 or fields[0] != str(index).encode():
            return "PROTOCOL_ERROR", []
        code = fields[1]
        if len(fields) == 2 and code in (b"ACCEPT", b"HOST_ERROR", b"READ_ERROR"):
            rows.append((code.decode(), None, None, None))
            continue
        if len(fields) != 8 or code not in (b"L0134", b"L0135") or not all(v.isdigit() for v in fields[2:]):
            return "PROTOCOL_ERROR", []
        try:
            size = source.stat().st_size
            endpoints = list(map(int, fields[2:]))
        except (OSError, ValueError):
            return "PROTOCOL_ERROR", []
        spans = list(zip(endpoints[::2], endpoints[1::2]))
        if any(not 0 <= start < end <= size for start, end in spans):
            return "PROTOCOL_ERROR", []
        rows.append((code.decode(), *spans))
    return "OK", rows
