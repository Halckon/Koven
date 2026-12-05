"""将同一份接收者语料交给固定 kovenc 与已编译的 Phase 2 宿主。"""

import hashlib
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from . import kernel_differential as tdv
from .receiver_matrix import EXPECTED_NAMES, RETURN_NAMES, cases


ORIGIN = "conflicting loan starts here"
DIAGNOSTICS = {
    "LOAN_CONFLICT": ("L0135", "move conflicts with an active loan",
                      {"origin": ORIGIN, "parameter": "selected parameter declared here"}),
    "LOAN_ACTIVATION_CONFLICT": ("L0135", "argument loan conflicts with receiver activation", {"origin": ORIGIN}),
    "MOVE_UNAVAILABLE": ("L0131", "use of moved value", {"prior_move": "value was moved here"}),
}
COMPARABLE = ("ACCEPT", "REJECT")


def _error(reason):
    return {"verdict": "ERROR", "reason": str(reason)}


def _range(start, end, data):
    if type(start) is not int or type(end) is not int or not 0 <= start < end <= len(data):
        raise ValueError("invalid byte range")
    # UTF-8 延续字节不能成为源码区间的端点。
    for offset in (start, end):
        if offset < len(data) and data[offset] & 0xC0 == 0x80:
            raise ValueError("byte offset splits a UTF-8 scalar")
    return [start, end]


def _host_check(host, source, data):
    try:
        process = subprocess.run([str(host), source.name], cwd=source.parent, capture_output=True,
                                 timeout=30)
        stderr = process.stderr.decode("utf-8").strip()
        if process.returncode:
            return _error(f"receiver host exit {process.returncode}: {stderr}")
        payload = process.stdout
        if not payload.endswith(b"\n") or payload.count(b"\n") != 1 or b"\r" in payload:
            raise ValueError("expected one LF-terminated host JSON record")
        record = tdv.load_unique_json(payload[:-1])
        if not isinstance(record, dict):
            raise ValueError("expected a host JSON object")
        verdict = record.get("verdict")
        if verdict == "REJECT":
            code = record.get("code")
            if code not in DIAGNOSTICS:
                raise ValueError("invalid host rejection")
            _, _, labels = DIAGNOSTICS[code]
            spans = ("primary", *labels)
            if set(record) != {"verdict", "code", *spans}:
                raise ValueError(f"expected host {code} with exactly {', '.join(spans)}")
            for key in spans:
                span = record[key]
                if not isinstance(span, list) or len(span) != 2:
                    raise ValueError(f"invalid host {key}")
                _range(*span, data)
        elif verdict not in ("ACCEPT", "INVALID_GRAPH", "NOT_PROJECTED") or set(record) != {"verdict"}:
            raise ValueError("unknown host record")
        if process.stderr:
            if verdict in COMPARABLE:
                raise ValueError("unexpected stderr from comparable host result")
            record["reason"] = stderr
        return record
    except subprocess.TimeoutExpired:
        return {"verdict": "TIMEOUT", "reason": "receiver host exceeded 30 seconds"}
    except (OSError, ValueError, TypeError) as error:
        return _error(error)


def _location(location, source, data, span):
    if not isinstance(location, dict):
        raise ValueError("missing diagnostic location")
    offsets = _range(location.get("byte_start"), location.get("byte_end"), data)
    matches = location.get("source") == source.name and offsets == span
    for key, offset in zip(("start", "end"), offsets):
        position = location.get(key)
        if not isinstance(position, dict) or any(type(position.get(x)) is not int for x in ("line", "column")):
            raise ValueError("invalid compiler line or column")
        prefix = data[:offset]
        expected = {"line": prefix.count(b"\n") + 1,
                    "column": len(prefix.rsplit(b"\n", 1)[-1].decode("utf-8")) + 1}
        matches = position == expected and matches
    return matches


def _compiler_matches(result, source, data, expected):
    if result["verdict"] == "ACCEPT":
        return expected["verdict"] == "ACCEPT"
    errors = [d for d in result["diagnostics"] if d["severity"] == "error"]
    if len(errors) != 1:
        return False
    diagnostic = errors[0]
    code, message, labels = DIAGNOSTICS.get(expected.get("code"), (None, None, {}))
    matched = (expected["verdict"] == "REJECT" and diagnostic["code"] == code
               and diagnostic.get("message") == message)
    matched = _location(diagnostic.get("primary"), source, data, expected.get("primary")) and matched
    required = {role: expected[key] for key, role in labels.items()}
    details = diagnostic.get("details")
    if not isinstance(details, list) or any(not isinstance(d, dict) for d in details):
        raise ValueError("invalid compiler diagnostic details")
    for label in (d for d in details if d.get("kind") == "label"):
        role = label.get("message")
        # 同角色重复、额外角色和漏掉角色都不匹配。位置按角色比较。
        span = required.pop(role, None)
        matched = _location(label.get("location"), source, data, span) and matched
    return matched and not required


def _expected(case):
    if case.conflict is None:
        return {"verdict": "ACCEPT"}
    if case.conflict == "MOVE_UNAVAILABLE":
        return {"verdict": "REJECT", "code": case.conflict,
                "primary": list(case.primary), "prior_move": list(case.prior_move)}
    return {"verdict": "REJECT", "code": case.conflict,
            "primary": list(case.primary), "origin": list(case.origin),
            "parameter": list(case.parameter) if case.parameter is not None else None}


def _digest(path):
    try:
        return tdv.sha256(path) if path.is_file() else None
    except OSError:
        return None


def _row(case, directory, compiler, host, ownership_codes):
    source = directory / "v1" / (case.name + ".ko")
    source.write_bytes(case.source)
    expected = _expected(case)
    native = tdv.v1_check(compiler, source, ownership_codes=ownership_codes)
    host_source = directory / "host" / source.name
    host_source.write_bytes(case.source)
    replay = _host_check(host, host_source, case.source)
    v1_matches = None
    if native["verdict"] in COMPARABLE:
        try:
            v1_matches = _compiler_matches(native, source, case.source, expected)
        except (ValueError, TypeError) as error:
            native = {**_error(error), "diagnostics": native.get("diagnostics", [])}
    host_matches = None
    if replay["verdict"] in COMPARABLE:
        host_expected = {k: v for k, v in expected.items() if v is not None}
        host_matches = replay == host_expected
    status = "NOT_COMPARABLE"
    if v1_matches is not None and host_matches is not None:
        status = "MATCH" if v1_matches and host_matches else "MISMATCH"
    code, message, _ = DIAGNOSTICS.get(case.conflict, (None, None, {}))
    return {
        "name": case.name, "template_sha256": case.template_sha256,
        "source_sha256": hashlib.sha256(case.source).hexdigest(),
        "expected": {**expected, "v1_code": code, "v1_message": message},
        "v1": native, "host": replay, "status": status,
        "v1_matches": v1_matches, "host_matches": host_matches,
    }


def run(compiler: Path, host: Path, *, return_moves=False) -> int:
    expected_names, size = (RETURN_NAMES, 4) if return_moves else (EXPECTED_NAMES, 12)
    ownership_codes = ("L0131", "L0135") if return_moves else ("L0135",)
    compiler, host = compiler.resolve(), host.resolve()
    compiler_sha, host_sha = _digest(compiler), _digest(host)
    rows = []
    input_error = None
    try:
        with TemporaryDirectory(prefix="koven-receiver-diff-") as directory:
            root = Path(directory)
            (root / "v1").mkdir()
            (root / "host").mkdir()
            for case in cases(return_moves=return_moves):
                rows.append(_row(case, root, compiler, host, ownership_codes))
    except (OSError, ValueError) as error:
        input_error = str(error)
    comparable = sum(row["status"] != "NOT_COMPARABLE" for row in rows)
    matched = sum(row["status"] == "MATCH" for row in rows)
    names = {row["name"] for row in rows}
    unique_sources = len({row["source_sha256"] for row in rows})
    missing_names = sorted(expected_names - names)
    unexpected_names = sorted(names - expected_names)
    matrix_complete = (len(rows) == len(names) == unique_sources == size
                       and not missing_names and not unexpected_names and input_error is None)
    complete = matrix_complete and comparable == size and compiler_sha is not None and host_sha is not None
    status = "INCOMPLETE" if not complete else "MATCH" if matched == comparable else "MISMATCH"
    print(json.dumps({"status": status, "expected_total": size, "total": len(rows),
                      "comparable": comparable, "matched": matched, "compiler_sha256": compiler_sha,
                      "host_sha256": host_sha, "input_error": input_error,
                      "missing_names": missing_names, "unexpected_names": unexpected_names,
                      "matrix_complete": matrix_complete, "unique_sources": unique_sources, "rows": rows}, indent=2))
    return {"MATCH": 0, "MISMATCH": 1, "INCOMPLETE": 2}[status]
