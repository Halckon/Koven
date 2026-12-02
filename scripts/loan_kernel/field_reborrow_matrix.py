"""在 64 份固定源码上比较 Phase 2/Rust、冻结结果和可选的 v1 编译器。"""
from __future__ import annotations

import argparse
from collections import Counter
import csv
import itertools
import json
import re
from pathlib import Path
from tempfile import TemporaryDirectory

from . import field_matrix_host, kernel_differential as diff


def variants():
    modes = ("borrow", "inout")
    fields = ("val", "var")
    return itertools.product(modes, fields, fields, modes, modes, ("left", "right"))


def render(spec):
    parent, left, right, first, second, chosen = spec
    def amp(mode):
        return "&" if mode == "inout" else ""

    return (f"class Holder({left} left: String, {right} right: String)\n"
            f"fun visit({first} seen: String, {second} target: String): Unit {{ }}\n"
            f"fun relay({parent} held: Holder): Unit {{ visit({amp(first)}held.left, {amp(second)}held.{chosen}) }}\n"
            f'fun main(): Unit {{ var h = Holder("a", "b"); relay({amp(parent)}h) }}\n').encode()


def load_reference():
    """每行只保留源码身份、首个结果及编译器额外错误数。"""
    def span(raw):
        if raw == "-":
            return None
        start, end = map(int, raw.split(":"))
        if not 0 <= start < end:
            raise ValueError("invalid reference span")
        return start, end

    reference = {}
    path = diff.CORPUS / "projected-reborrow-matrix.tsv"
    with path.open(encoding="ascii", newline="") as handle:
        reader = csv.reader(handle, delimiter="\t")
        columns = ["case", "source_sha256", "first_code", "primary", "origin", "parameter", "additional_errors"]
        if next(reader, None) != columns:
            raise ValueError("invalid field matrix reference header")
        for line, values in enumerate(reader, 2):
            if len(values) != len(columns):
                raise ValueError(f"invalid field matrix reference on line {line}")
            key, digest, code, primary, origin, parameter, additional = values
            if key in reference:
                raise ValueError(f"duplicate reference case {key}")
            positions = tuple(map(span, (primary, origin, parameter)))
            extra = int(additional)
            if (not re.fullmatch(r"[0-9a-f]{64}", digest)
                    or code not in ("ACCEPT", "L0134", "L0135") or extra < 0
                    or (code == "ACCEPT" and extra != 0)
                    or any((pos is None) != (code == "ACCEPT") for pos in positions)):
                raise ValueError(f"invalid reference outcome for {key}")
            reference[key] = digest, (code, *positions), extra
    if list(reference) != ["-".join(spec) for spec in variants()]:
        raise ValueError("reference cases differ from the 64 source variants")
    return reference


def first_verdict(native, errors):
    # 共享入口按整条诊断流筛选错误码。此矩阵只比较第一条，后续只计数。
    if native["verdict"] == "OUT_OF_SCOPE" and errors and errors[0]["code"] in ("L0134", "L0135"):
        return "REJECT"
    return native["verdict"]


def compiler_differences(spec, source, native, expected, extra):
    """编译器标签可交换顺序，每个标签仍需命中对应源码及完整行列/字节位置。"""
    code, primary, origin, parameter = expected
    verdict = "ACCEPT" if code == "ACCEPT" else "REJECT"
    errors = [d for d in native.get("diagnostics", []) if d["severity"] == "error"]
    if first_verdict(native, errors) != verdict:
        return ["verdict"]
    if verdict == "ACCEPT":
        return []
    first = errors[0]
    changes = []
    if first["code"] != code:
        changes.append("code")
    if len(errors) - 1 != extra:
        changes.append("additional_errors")

    parent, _, _, first_mode, second_mode, chosen = spec
    anchors = [
        (2, f"{first_mode} seen: String".encode(), b"fun visit("),
        (2, f"{second_mode} target: String".encode(), b", "),
        (3, b"held", f"fun relay({parent} ".encode()),
        (3, b"&" if first_mode == "inout" else b"held.left", b"visit("),
        (3, b"&" if second_mode == "inout" else f"held.{chosen}".encode(), b", "),
    ]
    by_span = {}
    for anchor in anchors:
        location = diff.source_span(source, *anchor)
        if location is None:
            raise ValueError(f"{source.parent.name}: source no longer contains {anchor!r}")
        by_span[location[1:]] = anchor

    def matches(location, span):
        return diff.matches_v1_location(location, source, *by_span[span])

    if not matches(first.get("primary"), primary):
        changes.append("primary")
    details = first.get("details")
    labels = []
    if isinstance(details, list):
        labels = [d.get("location") for d in details if isinstance(d, dict) and d.get("kind") == "label"]
    if len(labels) != 2 or not all(any(matches(label, span) for label in labels) for span in (origin, parameter)):
        changes.append("labels")
    return changes


def compare(directory, compiler):
    reference = load_reference()
    sources = []
    for spec in variants():
        path = directory / "-".join(spec) / "main.ko"
        path.parent.mkdir()
        path.write_bytes(render(spec))
        sources.append(path)
    status, rows = field_matrix_host.run(sources)
    report = {"mode": "rust-and-compiler" if compiler else "rust-only", "rust_host": status,
              "compiler_sha256": diff.sha256(compiler) if compiler else None,
              "reference_sha256": diff.sha256(diff.CORPUS / "projected-reborrow-matrix.tsv"),
              "total": len(sources), "matched": 0, "failures": []}
    if status != "OK":
        return report, 2
    first_codes = Counter()
    additional_errors = 0
    compiler_compared = 0
    incomplete = False
    for spec, source, rust in zip(variants(), sources, rows):
        case = source.parent.name
        digest, expected, extra = reference[case]
        failure = {"case": case}
        if rust != expected:
            failure.update(rust=rust, expected=expected)
        if rust[0] not in ("ACCEPT", "L0134", "L0135"):
            incomplete = True
        first_codes[rust[0]] += 1
        try:
            actual_digest = diff.sha256(source)
        except OSError as error:
            failure["source_error"] = str(error)
            report["failures"].append(failure)
            incomplete = True
            continue
        if actual_digest != digest:
            failure.update(source_sha256=actual_digest, expected_source_sha256=digest)
        if compiler is not None:
            native = diff.v1_check(compiler, source, ownership_codes=("L0134", "L0135"))
            errors = [d for d in native.get("diagnostics", []) if d["severity"] == "error"]
            if first_verdict(native, errors) not in ("ACCEPT", "REJECT"):
                incomplete = True
                failure["compiler"] = native
            else:
                compiler_compared += 1
                additional_errors += max(0, len(errors) - 1)
                if actual_digest == digest:
                    changes = compiler_differences(spec, source, native, expected, extra)
                    if changes:
                        failure.update(compiler_differences=changes, compiler=native,
                                       expected=expected, expected_additional_errors=extra)
        if len(failure) > 1:
            report["failures"].append(failure)
        else:
            report["matched"] += 1
    report["rust_first_results"] = dict(first_codes)
    if compiler:
        report["compiler_compared"] = compiler_compared
        report["compiler_additional_errors"] = additional_errors if compiler_compared == len(sources) else None
    return report, 2 if incomplete else int(bool(report["failures"]))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--compiler", type=Path, help="同一批 .ko 同时交付指定 kovenc check")
    mode.add_argument("--rust-only", action="store_true", help="仅运行 Rust 宿主并对照冻结结果")
    args = parser.parse_args(argv)
    try:
        compiler = args.compiler.resolve(strict=True) if args.compiler else None
        with TemporaryDirectory() as tmp:
            report, code = compare(Path(tmp), compiler)
    except (OSError, ValueError, KeyError, csv.Error) as error:
        report, code = {"status": "INPUT_ERROR", "reason": str(error)}, 2
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return code


if __name__ == "__main__":
    raise SystemExit(main())
