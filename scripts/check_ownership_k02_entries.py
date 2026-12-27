#!/usr/bin/env python3
"""K02 正式诊断基线。单文件用新进程关闭、开启、再关闭 CLI 影子。
项目启用 CLI 影子，关闭覆盖时另核对关闭影子的结果，同一 LSP 会话连续编辑。LSP 均作旧路径对照，不验证生产回退。
"""

import argparse
from io import BytesIO
from itertools import product
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from check_agent_navigation import (
    MANIFEST, change, check_batches, frame, opened, references, results, source_set,
)
from check_agent_pilot import location, matches_fields
import check_ownership_k02_shadow as shadow
from loan_kernel.kernel_differential import load_unique_json


CASES = shadow.ROOT / "scripts/loan_kernel/phase2_replay/tests/k02_cases"
MARKER = "/*中😀*/ "


def moved_value(use, move, parameter):
    details = [{"kind": "label", "location": move, "message": "value was moved here"}]
    if parameter is not None:
        details.append({"kind": "label", "location": parameter, "message": "selected parameter declared here"})
    return {
        "schema": "koven.diagnostic", "version": 1, "severity": "error",
        "code": "L0131", "message": "use of moved value", "primary": use,
        "details": details,
    }


def expected_errors(path, source, marker=""):
    """按原始行号和拼写定位，拒绝两端同步错序或误指另一次 take。"""
    parameter = location(path, source, 2, "fun take(" + marker, "own h: Handle")
    prefix = "    take(" + marker
    return [moved_value(location(path, source, use, prefix, name),
                        location(path, source, move, prefix, name), parameter)
            for name, move, use in [("h", 6, 7), ("a", 13, 15), ("b", 14, 16)]]


def publication(path, records, *, root=None, version=1):
    def position(content, offset):
        prefix = content[:offset].decode()
        line = prefix.rsplit("\n", 1)[-1]
        return {"line": prefix.count("\n"), "character": len(line.encode("utf-16-le")) // 2}

    def mapped(loc):
        file = (root or path.parent) / loc["source"]
        content = file.read_bytes()
        span = {key: position(content, loc["byte_" + key]) for key in ("start", "end")}
        return {"uri": file.as_uri(), "range": span}

    return {"uri": path.as_uri(), "version": version, "diagnostics": [{
        "source": "kovenc", "severity": 1, "code": d["code"], "message": d["message"],
        "range": mapped(d["primary"])["range"],
        "relatedInformation": [
            {"location": mapped(label["location"]), "message": label["message"]}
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


def lsp_batches(lsp, env, events, *, unit=None):
    init = {"capabilities": {"textDocument": {"publishDiagnostics": {"relatedInformation": True}}}}
    if unit is not None:
        init["initializationOptions"] = {"koven": {"sourceSet": unit}}
    request = b"".join([
        frame("initialize", init, 1), frame("initialized", {}),
        *events,
        frame("shutdown", None, 99), frame("exit", None),
    ])
    output = subprocess.check_output([lsp], input=request, env=env, timeout=60)
    replies, batches = results(StrictLspFrames(output))
    # The probe assigns increasing IDs as publication barriers. A late stale
    # batch after a clear must not pass merely because the same IDs exist.
    barriers = sorted(batches.keys() - {99})
    if list(replies) != [1, *barriers, 99] or replies[99] is not None:
        raise ValueError(f"unexpected LSP sequence: {replies!r}, {batches!r}")
    if replies[1]["capabilities"]["positionEncoding"] != "utf-16":
        raise ValueError("expected UTF-16 positions")
    return batches


def lsp_publication(lsp, path, source, env):
    batches = lsp_batches(lsp, env, [opened({"uri": path.as_uri()}, 1, source)])
    if set(batches) != {99}:
        raise ValueError(f"{path.name}: unexpected LSP batches: {batches!r}")
    published, = batches[99]
    return published


def cli_check(cli, root, args, env, diag, accepted):
    result = subprocess.run([cli, "--message-format=json", "check", *args],
                            cwd=root, env=env, capture_output=True, timeout=60)
    if result.returncode != int(bool(diag)) or result.stdout:
        raise ValueError(f"{args}: unexpected CLI result: {result!r}")
    raw = result.stderr
    if shadow.SWITCH in env:
        header, sep, raw = raw.partition(b"\n")
        # CLI 影子统计覆盖面比拟接管清单更宽，excluded 也有报告。
        if not sep or shadow.parse(header.decode()) != shadow.K02Report(
            functions=diag + accepted, agree_diag=diag,
            agree_cleanup=0 if diag else accepted, without_unit_drops=accepted if diag else 0,
        ):
            raise ValueError(f"{args}: unexpected K02 report: {header!r}")
    elif any(line.startswith(b"ownership-shadow") for line in raw.splitlines()):
        raise ValueError(f"{args}: shadow report while disabled")
    return raw


def check(cli, lsp, path, diag, accepted, marker=""):
    source = path.read_bytes().decode()
    expected = expected_errors(path, source, marker) if diag else []
    on = shadow.k02_environment(dict(os.environ))
    off = on.copy()
    del off[shadow.SWITCH]
    baseline = None
    for mode, env in (("off", off), ("on", on), ("off-again", off)):
        raw = cli_check(cli, path.parent, ["./" + path.name], env, diag, accepted)
        if baseline is None:
            baseline = raw
        elif raw != baseline:
            raise ValueError(f"{path.name} ({mode}): CLI stderr changed")
        verify(path, expected, [load_unique_json(line) for line in BytesIO(raw)],
               lsp_publication(lsp, path, source, env))
    print(f"{path.name}: CLI shadow off/on/off, LSP control, diagnostics={len(expected)}")


def project_location(root, file, text, line, prefix, spelling):
    loc = location(file, text, line, prefix, spelling)
    return {**loc, "source": file.relative_to(root).as_posix()}


def transfer_edits(root, originals):
    errors = {}
    for version, path in product((1, 2), originals):
        text = originals[path]
        if version == 1:
            text = text.replace("send(y)", "send(x)")
            peer, = originals.keys() - {path}
            errors[path] = moved_value(
                project_location(root, path, text, 10, "    send(", "x"),
                project_location(root, path, text, 9, "    send(", "x"),
                project_location(root, peer, originals[peer], 5, "fun take(", "own h: Handle"),
            )
        else:
            del errors[path]
        yield path, version, text, list(errors.values())


def named_edits(root, originals):
    """同一调用三次交付 x。先互换实参名，再只改被调方声明，核对两条形参标签。"""
    caller, peer = originals
    declaration = originals[peer]

    def broken_call(order):
        text = originals[caller].replace(f"two = {MARKER}y", f"{order[0]} = {MARKER}x")
        return text.replace(f"one = {MARKER}z", f"{order[1]} = {MARKER}x")

    def diagnostics(text, order, declaration, *, shift=0, marker=MARKER):
        prior = project_location(root, caller, text, 11, f"        six = {MARKER}", "x")
        errors = []
        for line, name in enumerate(order, 12):
            use = project_location(root, caller, text, line, f"        {name} = {MARKER}", "x")
            formal = project_location(root, peer, declaration, {"one": 6, "two": 7}[name] + shift,
                                      f"    {marker}", f"own {name}: Handle")
            errors.append(moved_value(use, prior, formal))
        return errors

    initial = ("two", "one")
    first = broken_call(initial)
    yield caller, 1, first, diagnostics(first, initial, declaration)
    order = ("one", "two")
    text = broken_call(order)
    errors = diagnostics(text, order, declaration)
    yield caller, 2, text, errors

    # 调用方停在 v2。两条标签同时改变行和 UTF-16 列，关闭覆盖后回到 source-set 基线。
    yield peer, 1, declaration, errors
    shifted = declaration.replace("fun take(\n", "fun take(\n\n")
    shifted = shifted.replace(f"    {MARKER}own", f"    {MARKER * 2}own", 2)
    yield peer, 3, shifted, diagnostics(text, order, shifted, shift=1, marker=MARKER * 2)
    yield peer, None, declaration, errors
    yield caller, 3, originals[caller], []
    yield caller, None, originals[caller], []


def project_sources(root, *, named):
    template = (CASES / "project/Transfer.ko.in").read_text(encoding="utf-8")
    caller, peer = [root / f"src/{pkg}/Transfer.ko" for pkg in ("a", "b")]
    sources = {p: template.replace("@PACKAGE@", p.parent.name).replace("@PEER@", other.parent.name)
               for p, other in [(caller, peer), (peer, caller)]}
    if named:
        params = ",\n".join(f"    {MARKER}own {name}: Handle" for name in ("one", "two", "six"))
        sources[peer] = sources[peer].replace("own h: Handle", f"\n{params}\n")
        sources[caller] = sources[caller].replace(
            "    send(x)\n    send(y)",
            f"    val z = Other(3)\n    send(\n        six = {MARKER}x,\n"
            f"        two = {MARKER}y,\n        one = {MARKER}z\n    )",
        )
    return sources


def check_project(cli, lsp, root, *, named=False):
    """每次真实项目检查的结果都与同一 LSP 会话的对应发布逐项对照。"""
    manifest = root / "project.toml"
    manifest.write_text(MANIFEST, encoding="utf-8")
    originals = project_sources(root, named=named)
    files = list(originals)
    for path, text in originals.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    unit, uris = source_set(cli, manifest)
    if (uris != {p.relative_to(root / "src").as_posix(): p.as_uri() for p in files}
            or [(s["uri"], s["text"]) for s in unit["sources"]] !=
            [(p.as_uri(), originals[p]) for p in files]):
        raise ValueError(f"unexpected project sources: {uris!r}")

    # 每次发出 references 请求作为发布边界，避免只比较最终的空诊断。
    env = shadow.k02_environment(dict(os.environ))
    events = [references({"uri": files[0].as_uri()}, 2)]
    versions = {p: None for p in files}
    wanted = {2: [publication(p, [], version=None) for p in files]}
    counts = []
    disk_variants = {}
    edits = named_edits if named else transfer_edits
    for key, (path, version, text, expected) in enumerate(edits(root, originals), 3):
        doc = {"uri": path.as_uri()}
        if named and text != originals[path]:
            disk_variants[path] = text
        path.write_text(text, encoding="utf-8")
        if version is None:
            event = frame("textDocument/didClose", {"textDocument": doc})
        elif version == 1:
            event = opened(doc, version, text)
        else:
            event = change(doc, version, text)
        events.extend([event, references(doc, key)])
        versions[path] = version
        # 两份样本各只有 transfer 会拒绝。影子摘要按函数计数，同函数多错仍算一次。
        rejected = len({d["primary"]["source"] for d in expected})
        args = ["--project", manifest.name]
        raw = cli_check(cli, root, args, env, rejected, 4 - rejected)
        if version is None:
            off = env.copy()
            del off[shadow.SWITCH]
            if cli_check(cli, root, args, off, rejected, 4 - rejected) != raw:
                raise ValueError(f"project edit {key}: CLI stderr changed with shadow disabled")
        records = [load_unique_json(line) for line in BytesIO(raw)]
        counts.append(str(len(records)))
        if not matches_fields(records, expected):
            raise ValueError(f"project edit {key}: wrong cross-file diagnostics: {records!r}")
        wanted[key] = [
            publication(p, [d for d in records if root / d["primary"]["source"] == p],
                        root=root, version=versions[p]) for p in files
        ]
    if named:
        # ADR-0021：所有 CLI 检查和坐标换算完成后，令临时磁盘保留调用方 v2 和被调方 v3。
        # didClose 若误读任一份文件，将分别留下两条错误或错位形参标签。
        for path in files:
            path.write_text(disk_variants[path], encoding="utf-8")
    check_batches(lsp_batches(lsp, env, events, unit=unit), wanted)
    label = "named project" if named else "project"
    mode = "on + off at close" if named else "on"
    print(f"K02 {label}: CLI shadow {mode}, LSP source-set control, diagnostics={'/'.join(counts)}")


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
        check_project(cli, lsp, Path(tmp).resolve())
        check_project(cli, lsp, Path(tmp).resolve(), named=True)
