"""以 64 份冻结的位置调用为基线，重放父形参或本地拥有者的字段实参。"""
from __future__ import annotations

import argparse
from collections import Counter
import csv
import hashlib
import itertools
import json
import re
from pathlib import Path
from tempfile import TemporaryDirectory

from . import field_matrix_host, kernel_differential as diff


def variants(owned=False):
    modes = ("borrow", "inout")
    fields = ("val", "var")
    return itertools.product(fields if owned else modes, fields, fields, modes, modes, ("left", "right"))


def arguments(spec, spelling):
    _, _, _, first, second, chosen = spec
    seen = ("seen", first, "left")
    target = ("target", second, chosen)
    if spelling == "reverse":
        return ((target, "target = "), (seen, "seen = "))
    if spelling not in ("positional", "named", "mixed"):
        raise ValueError(f"unknown argument spelling {spelling}")
    return ((seen, "seen = " if spelling == "named" else ""),
            (target, "" if spelling == "positional" else "target = "))


def render(spec, spelling="positional"):
    parent, left, right, first, second, _ = spec
    owned = parent in ("val", "var")
    root = "h" if owned else "held"
    args = ", ".join(label + ("&" if mode == "inout" else "") + root + "." + field
                     for (_, mode, field), label in arguments(spec, spelling))
    declarations = (f"class Holder({left} left: String, {right} right: String)\n"
                    f"fun visit({first} seen: String, {second} target: String): Unit {{ }}\n")
    if owned:
        return (declarations + f'fun main(): Unit {{ {parent} h = Holder("a", "b"); visit({args}) }}\n').encode()
    parent_arg = "&h" if parent == "inout" else "h"
    return (declarations + f"fun relay({parent} held: Holder): Unit {{ visit({args}) }}\n"
            f'fun main(): Unit {{ var h = Holder("a", "b"); relay({parent_arg}) }}\n').encode()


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


def locations(spec, source, spelling):
    """依次定位根声明、求值顺序中的两个形参声明及两个实参访问。"""
    args = arguments(spec, spelling)
    owned = spec[0] in ("val", "var")
    root = "h" if owned else "held"
    declaration = "fun main(): Unit { " if owned else "fun relay("
    anchors = [(3, root.encode(), f"{declaration}{spec[0]} ".encode())]
    for (name, mode, _), _label in args:
        anchors.append((2, f"{mode} {name}: String".encode(), b"fun visit(" if name == "seen" else b", "))
    for prefix, ((_, mode, field), label) in zip(("visit(", ", "), args):
        token = b"&" if mode == "inout" else f"{root}.{field}".encode()
        anchors.append((3, token, (prefix + label).encode()))
    result = []
    for anchor in anchors:
        position = diff.source_span(source, *anchor)
        if position is None:
            raise ValueError(f"{source.parent.name}: source no longer contains {anchor!r}")
        result.append((position[1:], anchor))
    return result


def compiler_differences(spec, source, native, expected, extra, spelling="positional"):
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

    by_span = {span: anchor for span, anchor in locations(spec, source, spelling)}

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


def positional_cases(directory):
    reference = load_reference()
    for spec in variants():
        path = directory / "-".join(spec) / "main.ko"
        path.parent.mkdir()
        path.write_bytes(render(spec))
        yield spec, "positional", path, *reference[path.parent.name]


def positional_controls(cases):
    positional = {}
    for spec, spelling, path, digest, expected, extra in cases:
        if diff.sha256(path) != digest:
            raise ValueError(f"{path.parent.name}: positional source differs from frozen reference")
        positional[spec] = expected, extra, locations(spec, path, spelling)
    return positional


def prepare_cases(directory, named, *, owned=False):
    cases = positional_cases(directory)
    if named or owned:
        yield from derived_cases(directory, positional_controls(cases), owned)
    else:
        yield from cases


def derived_cases(directory, positional, owned):
    for spec in variants(owned):
        parent, left, right, first, second, chosen = spec
        for spelling in (("positional", "reverse") if owned else ("named", "mixed", "reverse")):
            # 本地根的 val/var 约束重绑定；inout 父作为不另加只读限制的字段权限对照。
            control_parent = "inout" if owned else parent
            control = (control_parent, left, right, first, second, chosen)
            if spelling == "reverse":
                # 位置对照总是先访问 left。倒序访问不同字段时，字段权限也随位置互换。
                a, b = (right, left) if chosen == "right" else (left, right)
                control = (control_parent, a, b, second, first, chosen)
            expected, extra, before = positional[control]
            name = (*spec, spelling) if owned else (spelling, *spec)
            path = directory / "-".join(name) / "main.ko"
            path.parent.mkdir()
            data = render(spec, spelling)
            path.write_bytes(data)
            after = locations(spec, path, spelling)
            moved = {old: new for (old, _), (new, _) in zip(before, after)}
            positions = tuple(moved[span] if span is not None else None for span in expected[1:])
            yield spec, spelling, path, hashlib.sha256(data).hexdigest(), (expected[0], *positions), extra


def compare(directory, compiler, *, named=False, owned=False):
    cases = list(prepare_cases(directory, named, owned=owned))
    sources = [case[2] for case in cases]
    status, rows = field_matrix_host.run(sources, local_owner=True) if owned else field_matrix_host.run(sources)
    report = {"mode": "rust-and-compiler" if compiler else "rust-only", "rust_host": status,
              "compiler_sha256": diff.sha256(compiler) if compiler else None,
              "reference_sha256": diff.sha256(diff.CORPUS / "projected-reborrow-matrix.tsv"),
              "total": len(sources), "matched": 0, "failures": []}
    if named:
        report["argument_layouts"] = ["named", "mixed", "reverse"]
    if owned:
        report.update(owner="local", argument_layouts=["positional", "reverse"])
    if status != "OK":
        return report, 2
    first_codes = Counter()
    additional_errors = 0
    compiler_compared = 0
    incomplete = False
    for (spec, spelling, source, digest, expected, extra), rust in zip(cases, rows):
        case = source.parent.name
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
                    changes = compiler_differences(spec, source, native, expected, extra, spelling)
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


def compare_frontend(directory):
    """共用冻结位置对照。前端与内核一致时，仍须独立核对首错和额外诊断数。"""
    baseline = list(positional_cases(directory))
    controls = positional_controls(baseline)
    groups = {}
    failures = []
    counters = ("total", "compared", "frontend_matched", "matched", "kernel_diagnostics")
    for group in ("positional", "named", "owned"):
        owned = group == "owned"
        cases = baseline if group == "positional" else list(derived_cases(directory, controls, owned))
        status, rows = field_matrix_host.run([case[2] for case in cases], frontend=True, local_owner=owned)
        stats = dict.fromkeys(counters, 0)
        stats.update(rust_host=status, total=len(cases))
        groups[group] = stats
        if status != "OK":
            failures.append({"group": group, "rust_host": status})
            continue
        for (_, _, source, digest, expected, extra), (agreement, count, first) in zip(cases, rows):
            case = {"group": group, "case": source.parent.name}
            if first is None:
                failures.append(dict(case, rust_host=agreement))
                continue
            try:
                actual_digest = diff.sha256(source)
            except OSError as error:
                failures.append(dict(case, source_error=str(error)))
                continue
            if actual_digest != digest:
                failures.append(dict(case, source_sha256=actual_digest, expected_source_sha256=digest))
                continue
            stats["compared"] += 1
            stats["kernel_diagnostics"] += count
            stats["frontend_matched"] += agreement == "MATCH"
            additional = max(0, count - 1)
            if agreement == "MATCH" and first == expected and additional == extra:
                stats["matched"] += 1
            else:
                failures.append(dict(case, frontend=agreement, rust=first, expected=expected,
                                     additional_errors=additional, expected_additional_errors=extra))
    report = {key: sum(stats[key] for stats in groups.values()) for key in counters}
    report.update(mode="frontend", reference_sha256=diff.sha256(diff.CORPUS / "projected-reborrow-matrix.tsv"),
                  groups=groups, failures=failures)
    return report, 2 if report["compared"] != report["total"] else int(bool(failures))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--compiler", type=Path, help="同一批 .ko 同时交付指定 kovenc check")
    mode.add_argument("--rust-only", action="store_true", help="仅运行 Rust 宿主并对照冻结结果")
    mode.add_argument("--frontend", action="store_true", help="重放全部三批，逐例对照前端、内核和冻结结果")
    batch = parser.add_mutually_exclusive_group()
    batch.add_argument("--named", action="store_true", help="重放具名、混合和倒序调用的 192 份变体")
    batch.add_argument("--owned", action="store_true", help="重放本地拥有者的位置和倒序调用的 128 份变体")
    args = parser.parse_args(argv)
    if args.frontend and (args.named or args.owned):
        parser.error("--frontend runs all batches and cannot be combined with --named or --owned")
    try:
        compiler = args.compiler.resolve(strict=True) if args.compiler else None
        with TemporaryDirectory() as tmp:
            if args.frontend:
                report, code = compare_frontend(Path(tmp))
            else:
                report, code = compare(Path(tmp), compiler, named=args.named, owned=args.owned)
    except (OSError, ValueError, KeyError, csv.Error) as error:
        report, code = {"status": "INPUT_ERROR", "reason": str(error)}, 2
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return code


if __name__ == "__main__":
    raise SystemExit(main())
