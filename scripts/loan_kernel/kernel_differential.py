"""对照固定兼容基线与 Python 原型的局部整值移动和借用语料。

比较固定编译器、参考检查器和独立所有权图对整值移动的判定与主诊断位置。
规则映射只适用于这里的直线、分支合流、循环回边与同步调用语料。

使用以下命令从 V1_REVISION 的干净源码树构建对照编译器。

    cargo build --locked -p lang-cli --bin kovenc

从语料所在 checkout 的根目录运行对照工具。

    python3 -m scripts.loan_kernel.kernel_differential --compiler <kovenc 路径>

报告记录所提供二进制的 SHA-256。使用其他已核实的构建时，通过
`--compiler-revision` 传入编译器源码的完整 Git 提交。
"""

import argparse
from collections import Counter
import hashlib
import io
import json
from pathlib import Path
import platform
import re
import subprocess
import sys


V1_REVISION = "5d9796386b09a5a513270e3e1a468f542920c33d"
MODEL_ROOT = Path(__file__).resolve().parent
CORPUS = MODEL_ROOT / "differential_cases"
MODEL_DIGESTS = {
    "checker.py": "c1494c60f390c1b8aae71552355700046abb9d194cbfac98d8a690c025797f3f",
    "capability.py": "692d00bd158d053fb7057a3dccbfbee81d0a4d7d5fee6b2e70f389ce08b3d948",
    "drop_plan.py": "d591c430201ebe586b93b19eacd848254ef46d57ce83c563b230a9a1cf566d2f",
}
RULE_REFS = [
    "docs/guide/10-ownership-borrowing-drop.md#诊断产物与阶段边界",
    "docs/guide/11-copyability-layout-construction.md#封闭的-copyable-判定",
]
CASES = (
    "move-to-local", "use-after-move", "move-other-owner-before-join", "use-after-conditional-move",
    "fresh-owner-on-loop-backedge", "use-after-loop-backedge",
    "move-after-shared-call", "move-during-shared-call",
    "move-after-field-borrow-call", "move-during-field-borrow-call",
)
REJECT_LINES = {"use-after-move": 6, "use-after-conditional-move": 9, "use-after-loop-backedge": 8}
BORROW_REJECT_ANCHORS = {"move-during-shared-call": "original", "move-during-field-borrow-call": "original.id"}
GRAPH_FILES = ("ir0_graph.py", "ir1_straight_line.py", "ir1_ownership.py")
ENGINES = ("v1", "prototype", "graph")
COMPARABLE_VERDICTS = ("ACCEPT", "REJECT")


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def load_unique_json(line: bytes):
    """解码一个 UTF-8 JSON 值，每个对象内的字段名必须唯一。"""
    def unique_object(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise ValueError(f"duplicate JSON field: {key!r}")
            result[key] = value
        return result

    return json.loads(line.decode("utf-8"), object_pairs_hook=unique_object)


def v1_check(compiler, source, *, ownership_codes=("L0131", "L0135")):
    try:
        result = subprocess.run(
            [str(compiler), "--message-format=json", "check", source.name],
            cwd=source.parent, capture_output=True, timeout=30,
        )
    except subprocess.TimeoutExpired:
        return {"verdict": "TIMEOUT", "reason": "kovenc exceeded 30 seconds"}
    except OSError as error:
        return {"verdict": "ERROR", "reason": str(error)}

    if result.returncode == 0 and not result.stdout and not result.stderr:
        return {"verdict": "ACCEPT", "diagnostics": []}
    if result.returncode != 1 or result.stdout:
        return {"verdict": "ERROR", "reason": f"unexpected kovenc exit/protocol ({result.returncode})"}

    try:
        # JSON Lines 以 LF 分隔，诊断中的文件名和消息可含 Unicode 行分隔符。
        records = [load_unique_json(line) for line in io.BytesIO(result.stderr)]
    except ValueError:
        return {"verdict": "ERROR", "reason": "invalid kovenc diagnostic JSON Lines"}
    if any(
        not isinstance(record, dict)
        or record.get("schema") != "koven.diagnostic"
        or type(record.get("version")) is not int or record["version"] != 1
        or record.get("severity") not in ("error", "warning")
        or not isinstance(record.get("code"), str)
        for record in records
    ):
        return {"verdict": "ERROR", "reason": "invalid kovenc diagnostic record"}
    errors = [record for record in records if record["severity"] == "error"]
    if not errors:
        if records:
            return {
                "verdict": "OUT_OF_SCOPE", "reason": "warning-only frontend rejection",
                "diagnostics": records,
            }
        return {"verdict": "ERROR", "reason": "exit 1 without a compiler error diagnostic"}
    if any(record["code"] not in ownership_codes for record in errors):
        return {
            "verdict": "OUT_OF_SCOPE",
            "reason": "compiler reported a diagnostic outside the pilot rule mapping",
            "diagnostics": records,
        }
    return {"verdict": "REJECT", "diagnostics": records}


def prototype_check(source):
    from . import checker

    try:
        records = checker.check(source.read_text(encoding="utf-8"))
    except Exception as error:
        return {"verdict": "ERROR", "reason": f"{type(error).__name__}: {error}"}

    diagnostics = [{"rule": rule, "line": line, "message": message} for rule, line, message in records]
    if any(rule not in ("K8", "K1") for rule, _, _ in records):
        return {
            "verdict": "OUT_OF_SCOPE",
            "reason": "prototype reported a diagnostic outside the pilot rule mapping",
            "diagnostics": diagnostics,
        }
    return {"verdict": "REJECT" if records else "ACCEPT", "diagnostics": diagnostics}


def graph_check(source):
    from . import ir1_ownership, ir1_straight_line

    try:
        graph_build = ir1_straight_line.build_graphs(source.read_bytes().decode("utf-8"))
        if graph_build.unsupported:
            return {
                "verdict": "OUT_OF_SCOPE", "reason": "fixture contains unsupported functions",
                "unsupported_functions": graph_build.unsupported,
            }
        if len(graph_build.graphs) != 1:
            return {"verdict": "ERROR", "reason": "expected one function graph for the pilot fixture"}
        result = ir1_ownership.analyze(next(iter(graph_build.graphs.values())))
    except ir1_straight_line.InvalidGraph as error:
        return {"verdict": "INVALID_GRAPH", "reason": str(error)}
    except Exception as error:
        return {"verdict": "ERROR", "reason": f"{type(error).__name__}: {error}"}

    if result.verdict == "unsupported":
        return {"verdict": "OUT_OF_SCOPE", "reason": result.detail}
    if result.verdict == "invalid-graph":
        return {"verdict": "INVALID_GRAPH", "reason": result.detail}
    if result.verdict not in ("accept", "reject"):
        return {"verdict": "ERROR", "reason": result.detail}
    diagnostics = []
    for diagnostic in result.diagnostics:
        record = {
            "code": diagnostic.code, "local": diagnostic.local,
            "byte_start": diagnostic.span.start, "byte_end": diagnostic.span.end,
        }
        if diagnostic.conflict_span is not None:
            record["conflict_span"] = {
                "byte_start": diagnostic.conflict_span.start, "byte_end": diagnostic.conflict_span.end,
            }
        diagnostics.append(record)
    return {"verdict": result.verdict.upper(), "diagnostics": diagnostics}


def source_span(source, line, token, prefix=b""):
    """Return the one-based scalar column and half-open UTF-8 byte range."""
    # The .lk reference checker reads universal newlines; kovenc starts a line at LF only.
    with source.open("rb") as stream:
        lines = stream.read().splitlines(keepends=True) if source.suffix == ".lk" else stream.readlines()
    anchor = prefix + token
    if not 1 <= line <= len(lines) or lines[line - 1].count(anchor) != 1:
        return None
    offset = lines[line - 1].index(anchor) + len(prefix)
    column = len(lines[line - 1][:offset].decode("utf-8")) + 1
    start = sum(map(len, lines[:line - 1])) + offset
    return column, start, start + len(token)


def has_v1_location(location):
    if not isinstance(location, dict) or not isinstance(location.get("source"), str):
        return False
    for key in ("start", "end"):
        position = location.get(key)
        if not isinstance(position, dict) or any(type(position.get(axis)) is not int for axis in ("line", "column")):
            return False
    return all(type(location.get(key)) is int for key in ("byte_start", "byte_end"))


def matches_v1_location(location, source, line, token, prefix=b""):
    location_span = source_span(source, line, token, prefix)
    if location_span is None or not has_v1_location(location):
        return False
    column, byte_start, byte_end = location_span
    end_column = column + len(token.decode("utf-8"))
    return (
        location.get("source") == source.name
        and location.get("start") == {"line": line, "column": column}
        and location.get("end") == {"line": line, "column": end_column}
        and (location.get("byte_start"), location.get("byte_end")) == (byte_start, byte_end)
    )


def matches_diagnostic(v1, prototype, graph, koven_source, prototype_source, expected):
    v1_errors = [record for record in v1["diagnostics"] if record["severity"] == "error"]
    model_errors = prototype["diagnostics"]
    graph_errors = graph["diagnostics"]
    if (len(v1_errors), len(model_errors), len(graph_errors)) != (1, 1, 1):
        return False
    line = expected["source_line"]
    token = expected["source_token"].encode("utf-8")
    graph_span = source_span(prototype_source, line, b"move " + token)
    if graph_span is None:
        return False
    _, graph_start, graph_end = graph_span
    graph_expected = {
        "code": expected["graph_code"], "local": expected["source_token"],
        "byte_start": graph_start, "byte_end": graph_end,
    }
    primary_prefix = b""
    if expected["diagnostic_class"] == "move-while-borrowed":
        primary_prefix = b", "
        borrowed = expected["borrow_source"].encode("utf-8")
        labels = v1_errors[0].get("details", [])
        if not isinstance(labels, list) or not any(
            isinstance(label, dict) and label.get("kind") == "label"
            and matches_v1_location(label.get("location"), koven_source, line, borrowed, b"inspect(")
            for label in labels
        ):
            return False
        loan_span = source_span(prototype_source, line, b"&" + borrowed)
        if loan_span is None:
            return False
        _, loan_start, loan_end = loan_span
        graph_expected["conflict_span"] = {"byte_start": loan_start, "byte_end": loan_end}
    return (
        v1_errors[0]["code"] == expected["v1_code"]
        and matches_v1_location(v1_errors[0].get("primary"), koven_source, line, token, primary_prefix)
        and model_errors[0]["rule"] == expected["prototype_rule"]
        and model_errors[0]["line"] == line
        and graph_errors[0] == graph_expected
    )


def compare_case(case_id, compiler):
    koven = CORPUS / f"{case_id}.ko"
    prototype = CORPUS / f"{case_id}.lk"
    return compare_observation(case_id, koven, prototype, v1_check(compiler, koven))


def compare_observation(case_id, koven, prototype, v1):
    """Apply the frozen comparison to an observed v1 result and its paired sources."""
    model = prototype_check(prototype)
    graph = graph_check(prototype)
    expected = {"verdict": "ACCEPT"}
    if case_id in REJECT_LINES:
        expected = {
            "verdict": "REJECT", "diagnostic_class": "use-after-move",
            "v1_code": "L0131", "prototype_rule": "K8", "graph_code": "MOVE_UNAVAILABLE",
            "source_line": REJECT_LINES[case_id], "source_token": "original",
        }
    elif case_id in BORROW_REJECT_ANCHORS:
        expected = {
            "verdict": "REJECT", "diagnostic_class": "move-while-borrowed",
            "v1_code": "L0135", "prototype_rule": "K1", "graph_code": "LOAN_CONFLICT",
            "source_line": 8, "source_token": "original", "borrow_source": BORROW_REJECT_ANCHORS[case_id],
        }
    verdicts = {name: result["verdict"] for name, result in zip(ENGINES, (v1, model, graph))}
    uncompared_by = {
        name: verdict for name, verdict in verdicts.items() if verdict not in COMPARABLE_VERDICTS
    }
    compared = not uncompared_by
    d1_match = compared and all(verdict == expected["verdict"] for verdict in verdicts.values())
    d2_match = None
    if expected["verdict"] == "REJECT" and d1_match:
        d2_match = matches_diagnostic(v1, model, graph, koven, prototype, expected)
    if uncompared_by:
        status = "not_compared"
    elif len(set(verdicts.values())) != 1:
        status = "verdict_mismatch"
    elif not d1_match:
        status = "expectation_mismatch"
    elif d2_match is False:
        status = "diagnostic_mismatch"
    else:
        status = "matched"
    prototype_hash = sha256(prototype)
    return {
        "case_id": case_id,
        "rules": RULE_REFS,
        "expected": expected,
        "v1": {**v1, "input_sha256": sha256(koven)},
        "prototype": {**model, "input_sha256": prototype_hash},
        "graph": {**graph, "input_sha256": prototype_hash},
        "d1_compared": compared,
        "d1_match": d1_match,
        "d2_match": d2_match,
        "comparison_status": status,
        "uncompared_by": uncompared_by,
        "matched": status == "matched",
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--compiler-revision", default=V1_REVISION, help="完整的编译器源码 Git 提交 SHA")
    parser.add_argument("--case", choices=CASES)
    args = parser.parse_args(argv)
    if re.fullmatch(r"[0-9a-f]{40}", args.compiler_revision) is None:
        parser.error("--compiler-revision requires a full 40-character Git commit SHA")
    try:
        compiler = args.compiler.resolve(strict=True)
        compiler_sha256 = sha256(compiler)
        for name, digest in MODEL_DIGESTS.items():
            if sha256(MODEL_ROOT / name) != digest:
                print(f"prototype source differs from {V1_REVISION}: {name}", file=sys.stderr)
                return 2
        graph_digests = {name: sha256(MODEL_ROOT / name) for name in GRAPH_FILES}
        cases = [compare_case(case_id, compiler) for case_id in ((args.case,) if args.case else CASES)]
    except OSError as error:
        print(str(error), file=sys.stderr)
        return 2
    report = {
        "schema_version": 4,
        "profile": "V1_COMPAT",
        "d2_scope": {"prototype": {"compared_fields": ["rule", "line"], "cause_verified": False}},
        "v1": {"target_source_revision": args.compiler_revision, "executable_sha256": compiler_sha256},
        "prototype": {"revision": V1_REVISION, "model_sha256": MODEL_DIGESTS, "python": platform.python_version()},
        "graph_prototype": {"scope": "offline-whole-value-ownership-and-loans", "source_sha256": graph_digests},
        "v2": {"status": "not_implemented"},
        "host": {"system": platform.system(), "machine": platform.machine()},
        "summary": {
            "applicable": len(cases),
            "compared": sum(case["d1_compared"] for case in cases),
            "not_compared": sum(not case["d1_compared"] for case in cases),
            "diagnostics_compared": sum(case["d2_match"] is not None for case in cases),
            "matched": sum(case["matched"] for case in cases),
            "unmatched": sum(not case["matched"] for case in cases),
            "comparison_outcomes": dict(Counter(case["comparison_status"] for case in cases)),
            "engine_outcomes": {
                name: dict(Counter(case[name]["verdict"] for case in cases)) for name in ENGINES
            },
        },
        "cases": cases,
    }
    print(json.dumps(report, ensure_ascii=True, indent=2))
    return 0 if all(case["matched"] for case in cases) else 1


if __name__ == "__main__":
    sys.exit(main())
