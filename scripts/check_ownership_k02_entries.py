#!/usr/bin/env python3
"""K02 正式诊断基线。CLI 影子关闭、开启、再关闭，LSP 在相同环境作旧路径对照。
每轮都用新进程，不验证生产接管、实际回退或原单元清理。
"""

import argparse
from io import BytesIO
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from check_agent_navigation import frame, opened, results
from check_agent_pilot import location, matches_fields
import check_ownership_k02_shadow as shadow
from loan_kernel.kernel_differential import load_unique_json


CASES = shadow.ROOT / "scripts/loan_kernel/phase2_replay/tests/k02_cases"
MARKER = "/*中😀*/ "


def expected_errors(path, source, marker=""):
    """按原始行号和拼写定位，拒绝两端同步错序或误指另一次 take。"""
    parameter = location(path, source, 2, "fun take(" + marker, "own h: Handle")
    prefix = "    take(" + marker
    return [{
        "schema": "koven.diagnostic", "version": 1, "severity": "error",
        "code": "L0131", "message": "use of moved value",
        "primary": location(path, source, use, prefix, name),
        "details": [
            {"kind": "label", "location": location(path, source, move, prefix, name),
             "message": "value was moved here"},
            {"kind": "label", "location": parameter, "message": "selected parameter declared here"},
        ],
    } for name, move, use in [("h", 6, 7), ("a", 13, 15), ("b", 14, 16)]]


def publication(path, records):
    content = path.read_bytes()
    uri = path.as_uri()

    def position(offset):
        prefix = content[:offset].decode()
        line = prefix.rsplit("\n", 1)[-1]
        return {"line": prefix.count("\n"), "character": len(line.encode("utf-16-le")) // 2}

    def span(loc):
        return {key: position(loc["byte_" + key]) for key in ("start", "end")}

    return {"uri": uri, "version": 1, "diagnostics": [{
        "source": "kovenc", "severity": 1, "code": d["code"], "message": d["message"],
        "range": span(d["primary"]),
        "relatedInformation": [
            {"location": {"uri": uri, "range": span(label["location"])}, "message": label["message"]}
            for label in d["details"]
        ],
    } for d in records]}


def verify(path, expected, records, published):
    if not matches_fields(records, expected):
        raise ValueError(f"{path.name}: wrong CLI diagnostic occurrence: {records!r}")
    wanted = publication(path, records)
    if published != wanted or not matches_fields(published, wanted):
        raise ValueError(f"{path.name}: CLI/LSP diagnostics differ: {published!r}")


class StrictLspFrames(BytesIO):
    """results 用 readline 读取帧头，read 读取完整正文。在普通 JSON 解码丢弃重复键前检查。"""

    def read(self, size=-1):
        body = super().read(size)
        message = load_unique_json(body)
        if not isinstance(message, dict) or ("id" in message and type(message["id"]) is not int):
            raise ValueError("expected an LSP message with an integer response id or a notification")
        return body


def lsp_publication(lsp, path, source, env):
    init = {"capabilities": {"textDocument": {"publishDiagnostics": {"relatedInformation": True}}}}
    request = b"".join([
        frame("initialize", init, 1), frame("initialized", {}),
        opened({"uri": path.as_uri()}, 1, source),
        frame("shutdown", None, 99), frame("exit", None),
    ])
    output = subprocess.check_output([lsp], input=request, env=env, timeout=60)
    replies, batches = results(StrictLspFrames(output))
    if set(replies) != {1, 99} or replies[99] is not None or set(batches) != {99}:
        raise ValueError(f"{path.name}: unexpected LSP sequence: {replies!r}, {batches!r}")
    if replies[1]["capabilities"]["positionEncoding"] != "utf-16":
        raise ValueError("expected UTF-16 positions")
    published, = batches[99]
    return published


def check(cli, lsp, path, diag, cleanup, marker=""):
    source = path.read_bytes().decode()
    expected = expected_errors(path, source, marker) if diag else []
    on = shadow.k02_environment(dict(os.environ))
    off = on.copy()
    del off[shadow.SWITCH]
    baseline = None
    for mode, env in (("off", off), ("on", on), ("off-again", off)):
        result = subprocess.run([cli, "--message-format=json", "check", "./" + path.name],
                                cwd=path.parent, env=env, capture_output=True, timeout=60)
        if result.returncode != int(bool(expected)) or result.stdout:
            raise ValueError(f"{path.name} ({mode}): unexpected CLI result: {result!r}")
        raw = result.stderr
        if mode == "on":
            header, sep, raw = raw.partition(b"\n")
            # CLI 影子统计覆盖面比拟接管清单更宽，excluded 也有报告。
            if not sep or shadow.parse(header.decode()) != shadow.K02Report(
                functions=diag + cleanup, agree_diag=diag, agree_cleanup=cleanup
            ):
                raise ValueError(f"{path.name}: unexpected K02 report: {header!r}")
        if baseline is None:
            baseline = raw
        elif raw != baseline:
            raise ValueError(f"{path.name} ({mode}): CLI stderr changed")
        verify(path, expected, [load_unique_json(line) for line in BytesIO(raw)],
               lsp_publication(lsp, path, source, env))
    print(f"{path.name}: CLI shadow off/on/off, LSP control, diagnostics={len(expected)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=shadow.ROOT / "target/debug/kovenc")
    parser.add_argument("--lsp", type=Path, default=shadow.ROOT / "target/debug/lang-lsp")
    args = parser.parse_args()
    cli, lsp = args.cli.resolve(strict=True), args.lsp.resolve(strict=True)
    check(cli, lsp, CASES / "accepted.ko", 0, 4)
    check(cli, lsp, CASES / "rejected.ko", 2, 1)
    check(cli, lsp, CASES / "excluded.ko", 0, 5)
    with TemporaryDirectory() as tmp:
        variant = Path(tmp).resolve() / "utf16.ko"
        source = (CASES / "rejected.ko").read_text(encoding="utf-8")
        variant.write_text(source.replace("take(", "take(" + MARKER), encoding="utf-8")
        check(cli, lsp, variant, 2, 1, MARKER)
