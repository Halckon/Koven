"""重放两个冻结的 L0135 拒例，在原样与跨行实参布局下单列冲突原因。"""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from . import kernel_differential as baseline
from .ir1_shared_conflict_witness import compare_evidence


LAYOUTS = ("original", "split")


def case_sources(name, layout):
    """返回本次执行的 .ko、.lk 原始字节，原样来源及布局变化均可复核。"""
    if layout not in LAYOUTS:
        raise ValueError(f"unknown layout: {layout}")
    sources = []
    for suffix, owned in (("ko", b"original"), ("lk", b"move original")):
        path = baseline.CORPUS / f"{name}.{suffix}"
        data = path.read_bytes()
        if layout == "split":
            borrow = baseline.BORROW_REJECT_ANCHORS[name].encode()
            first = (b"&" if suffix == "lk" else b"") + borrow
            call = b"inspect(" + first + b", " + owned + b")"
            if data.count(call) != 1:
                raise ValueError(f"expected one second argument in {path.name}")
            data = data.replace(call, call.replace(b", ", b",\n        "))
        sources.append(data)
    return tuple(sources)


def compare(name, layout, compiler):
    source, model_source = case_sources(name, layout)
    with TemporaryDirectory() as directory:
        compiled = Path(directory) / f"{name}.ko"
        compiled.write_bytes(source)
        observation = baseline.v1_check(compiler, compiled)
        if compiled.is_symlink() or not compiled.is_file() or compiled.read_bytes() != source:
            observation = {"verdict": "INPUT_CHANGED", "reason": "compiler input changed during replay"}

    # 编译进程只读取其临时副本；比较器从独立快照重放同一组字节。
    with TemporaryDirectory() as directory:
        koven = Path(directory) / f"{name}.ko"
        model = Path(directory) / f"{name}.lk"
        koven.write_bytes(source)
        model.write_bytes(model_source)
        row = compare_evidence(name, layout, koven, model, observation, baseline.prototype_check(model))
        row.update(case=name, layout=layout, ko_sha256=hashlib.sha256(source).hexdigest(),
                   lk_sha256=hashlib.sha256(model_source).hexdigest())
        return row


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    args = parser.parse_args(argv)
    cases = []
    report = {"scope": "offline-shared-conflict-cause", "profile": "V1_COMPAT",
              "compiler_sha256": None, "cases": cases}
    try:
        compiler = args.compiler.resolve(strict=True)
        if not compiler.is_file():
            raise ValueError("compiler must be a regular file")
        digest = baseline.sha256(compiler)
        report["compiler_sha256"] = digest
        for filename, expected in baseline.MODEL_DIGESTS.items():
            if baseline.sha256(baseline.MODEL_ROOT / filename) != expected:
                raise ValueError(f"frozen reference model differs: {filename}")
        for name in baseline.BORROW_REJECT_ANCHORS:
            for layout in LAYOUTS:
                cases.append(compare(name, layout, compiler))
        if baseline.sha256(compiler) != digest:
            raise ValueError("compiler changed during replay")
    except (OSError, ValueError) as error:
        report["failure"] = str(error)
    counts = Counter(row["status"] for row in cases)
    expected = len(baseline.BORROW_REJECT_ANCHORS) * len(LAYOUTS)
    report["summary"] = {"expected": expected, "observed": len(cases),
                         "matched": counts["matched"], "mismatch": counts["mismatch"],
                         "not_compared": counts["not_compared"]}
    print(json.dumps(report, indent=2, ensure_ascii=False))
    if "failure" in report:
        return 2
    return int(counts["matched"] != expected)


if __name__ == "__main__":
    raise SystemExit(main())
