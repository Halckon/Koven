"""用一次离线 Cargo 调用，按源码传入次序返回 Phase 2 宿主的首条判定及可选的前端对照。"""

from pathlib import Path
import subprocess


HOST = Path(__file__).resolve().parent / "phase2_replay"


def run(sources: list[Path], *, local_owner=False, frontend=False) -> tuple[str, list[tuple]]:
    flags = ["--frontend"] if frontend else []
    if local_owner:
        flags.append("--local-owner")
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
        try:
            rows.append(parse_row(source, fields[1:], frontend))
        except (OSError, ValueError):
            return "PROTOCOL_ERROR", []
    return "OK", rows


def parse_row(source, fields, frontend):
    if len(fields) == 1 and fields[0] in (b"HOST_ERROR", b"READ_ERROR"):
        status = fields[0].decode()
        return (status, None, None) if frontend else (status, None, None, None)
    if not frontend:
        return first_result(source, fields)
    if len(fields) < 3 or fields[0] not in (b"MATCH", b"DIFFERENT") or fields[1] not in (b"0", b"1", b"2"):
        raise ValueError("invalid frontend observation")
    count = int(fields[1])
    first = first_result(source, fields[2:])
    if (count == 0) != (first[0] == "ACCEPT"):
        raise ValueError("diagnostic count contradicts first result")
    return fields[0].decode(), count, first


def first_result(source, fields):
    if fields == [b"ACCEPT"]:
        return "ACCEPT", None, None, None
    if len(fields) != 7 or fields[0] not in (b"L0134", b"L0135") or not all(v.isdigit() for v in fields[1:]):
        raise ValueError("invalid first diagnostic")
    size = source.stat().st_size
    endpoints = list(map(int, fields[1:]))
    spans = list(zip(endpoints[::2], endpoints[1::2]))
    if any(not 0 <= start < end <= size for start, end in spans):
        raise ValueError("invalid diagnostic span")
    return fields[0].decode(), *spans
