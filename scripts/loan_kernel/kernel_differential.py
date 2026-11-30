"""对照固定兼容基线与 Python 原型的局部整值移动语料。

比较直线整值移动的接受或拒绝，以及拒绝时的源位置。规则映射只适用于此语料。

使用以下命令从 V1_REVISION 的干净源码树构建对照编译器。

    cargo build --locked -p lang-cli --bin kovenc

从语料所在 checkout 的根目录运行对照工具。

    python3 -m scripts.loan_kernel.kernel_differential --compiler <kovenc 路径>

报告记录所提供二进制的 SHA-256。编译器构建来源由调用方核实。
"""

import argparse
import hashlib
import json
from pathlib import Path
import platform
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
CASES = ("move-to-local", "use-after-move")


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def v1_check(compiler, source):
    try:
        result = subprocess.run(
            [str(compiler), "--message-format=json", "check", source.name],
            cwd=source.parent, capture_output=True, encoding="utf-8", timeout=30,
        )
    except subprocess.TimeoutExpired:
        return {"verdict": "TIMEOUT", "reason": "kovenc exceeded 30 seconds"}
    except (OSError, UnicodeError) as error:
        return {"verdict": "ERROR", "reason": str(error)}

    if result.returncode == 0 and not result.stdout and not result.stderr:
        return {"verdict": "ACCEPT", "diagnostics": []}
    if result.returncode != 1 or result.stdout:
        return {"verdict": "ERROR", "reason": f"unexpected kovenc exit/protocol ({result.returncode})"}

    try:
        records = [json.loads(line) for line in result.stderr.splitlines()]
    except ValueError:
        return {"verdict": "ERROR", "reason": "invalid kovenc diagnostic JSON Lines"}
    if any(
        not isinstance(record, dict)
        or record.get("schema") != "koven.diagnostic"
        or record.get("version") != 1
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
    if any(record["code"] != "L0131" for record in errors):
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
    if any(rule != "K8" for rule, _, _ in records):
        return {
            "verdict": "OUT_OF_SCOPE",
            "reason": "prototype reported a diagnostic outside the pilot rule mapping",
            "diagnostics": diagnostics,
        }
    return {"verdict": "REJECT" if records else "ACCEPT", "diagnostics": diagnostics}


def matches_diagnostic(v1, prototype, source, expected):
    v1_errors = [record for record in v1["diagnostics"] if record["severity"] == "error"]
    model_errors = prototype["diagnostics"]
    if len(v1_errors) != 1 or len(model_errors) != 1:
        return False
    primary = v1_errors[0].get("primary")
    if not isinstance(primary, dict):
        return False
    line = expected["source_line"]
    token = expected["source_token"].encode("ascii")
    source_lines = source.read_bytes().splitlines(keepends=True)
    if len(source_lines) < line:
        return False
    operand_start = source_lines[line - 1].find(token)
    if operand_start == -1:
        return False
    byte_start = sum(map(len, source_lines[:line - 1])) + operand_start
    return (
        v1_errors[0]["code"] == expected["v1_code"]
        and primary.get("source") == source.name
        and primary.get("start") == {"line": line, "column": operand_start + 1}
        and primary.get("end") == {"line": line, "column": operand_start + len(token) + 1}
        and (primary.get("byte_start"), primary.get("byte_end")) == (byte_start, byte_start + len(token))
        and model_errors[0]["rule"] == expected["prototype_rule"]
        and model_errors[0]["line"] == line
    )


def compare_case(case_id, compiler):
    koven = CORPUS / f"{case_id}.ko"
    prototype = CORPUS / f"{case_id}.lk"
    v1 = v1_check(compiler, koven)
    model = prototype_check(prototype)
    expected = {"verdict": "ACCEPT"}
    if case_id == "use-after-move":
        expected = {
            "verdict": "REJECT", "diagnostic_class": "use-after-move",
            "v1_code": "L0131", "prototype_rule": "K8", "source_line": 6, "source_token": "original",
        }
    compared = all(result["verdict"] in ("ACCEPT", "REJECT") for result in (v1, model))
    d1_match = all(result["verdict"] == expected["verdict"] for result in (v1, model))
    d2_match = None
    if expected["verdict"] == "REJECT" and d1_match:
        d2_match = matches_diagnostic(v1, model, koven, expected)
    return {
        "case_id": case_id,
        "rules": RULE_REFS,
        "expected": expected,
        "v1": {**v1, "input_sha256": sha256(koven)},
        "prototype": {**model, "input_sha256": sha256(prototype)},
        "d1_compared": compared,
        "d1_match": d1_match,
        "d2_match": d2_match,
        "matched": d1_match and d2_match is not False,
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--case", choices=CASES)
    args = parser.parse_args(argv)
    try:
        compiler = args.compiler.resolve(strict=True)
        compiler_sha256 = sha256(compiler)
        for name, digest in MODEL_DIGESTS.items():
            if sha256(MODEL_ROOT / name) != digest:
                print(f"prototype source differs from {V1_REVISION}: {name}", file=sys.stderr)
                return 2
        cases = [compare_case(case_id, compiler) for case_id in ((args.case,) if args.case else CASES)]
    except OSError as error:
        print(str(error), file=sys.stderr)
        return 2
    report = {
        "schema_version": 1,
        "profile": "V1_COMPAT",
        "v1": {"target_source_revision": V1_REVISION, "executable_sha256": compiler_sha256},
        "prototype": {"revision": V1_REVISION, "model_sha256": MODEL_DIGESTS, "python": platform.python_version()},
        "v2": {"status": "not_implemented"},
        "host": {"system": platform.system(), "machine": platform.machine()},
        "summary": {
            "applicable": len(cases),
            "compared": sum(case["d1_compared"] for case in cases),
            "diagnostics_compared": sum(case["d2_match"] is not None for case in cases),
            "matched": sum(case["matched"] for case in cases),
            "unmatched": sum(not case["matched"] for case in cases),
        },
        "cases": cases,
    }
    print(json.dumps(report, ensure_ascii=True, indent=2))
    return 0 if all(case["matched"] for case in cases) else 1


if __name__ == "__main__":
    sys.exit(main())
