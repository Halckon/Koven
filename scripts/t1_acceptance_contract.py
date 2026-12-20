"""Compare proposed T1 fixture receipts without running the compiler or thread runtime."""

import argparse
import base64
import signal
from dataclasses import dataclass
from enum import Enum
from pathlib import Path
from typing import Any, Sequence

from check_preview_install import load_json
from conformance_catalogs import PROJECT_PACKAGE_HEADER, PROJECT_SOURCE_PATH
from conformance_diagnostics import primary_diagnostic_ranges, ranges_fit_source
from conformance_runner import build_project_source, classify_raw, evaluate_mode_against_oracle

FIXTURES = Path(__file__).resolve().parent / "tests" / "fixtures" / "t1_acceptance"


class EntryMode(Enum):
    SINGLE = "single"
    PROJECT = "project"


@dataclass(frozen=True)
class RuntimeWitnessEvent:
    kind: str
    resource_id: str


def source_anchor(text: str, expression: str) -> tuple[int, int]:
    if text.count(expression) != 1:
        raise ValueError(f"expected one occurrence of {expression!r} in fixture")
    prefix = text.partition(expression)[0]
    return prefix.count("\n") + 1, len(prefix.rsplit("\n", 1)[-1]) + 1


def source_layout(source: Path, mode: EntryMode) -> tuple[str, int]:
    if mode is EntryMode.PROJECT:
        return PROJECT_SOURCE_PATH, PROJECT_PACKAGE_HEADER.count(b"\n")
    return source.name, 0


def check_process_observation(
    expectation: dict[str, Any],
    source: Path,
    mode: EntryMode,
    *,
    returncode: int | None,
    stdout: bytes,
    stderr: bytes,
    timed_out: bool,
) -> str | None:
    """Compare observable process behavior only. This cannot establish a runtime wait."""
    if timed_out:
        return "watchdog expired"

    source_text = source.read_bytes().decode("utf-8")
    kind = expectation["kind"]
    if kind == "runtime_abort":
        if returncode != -signal.SIGABRT:
            return f"expected direct SIGABRT, observed status {returncode}"
        message = expectation["abort_message"]
        line, column = source_anchor(source_text, f'error("{message}")')
        path, offset = source_layout(source, mode)
        expected_stderr = f"abort: {message}\n  at {path}:{line + offset}:{column}\n"
        if stderr != expected_stderr.encode("utf-8"):
            return "abort message or source location differs"
    else:
        if kind == "compile_fail" and returncode != 1:
            return f"expected diagnostic status 1, observed status {returncode}"
        _, mismatch = evaluate_mode_against_oracle(
            {
                "exit": returncode,
                "marker": classify_raw(returncode, timed_out, stdout, stderr),
                "stdout_bytes": stdout,
                "stderr_bytes": stderr,
            },
            expectation,
        )
        if mismatch is not None:
            return mismatch
        if kind == "compile_fail":
            path, offset = source_layout(source, mode)
            ranges = primary_diagnostic_ranges(stderr, path, offset)
            if not ranges or len(ranges) != 1:
                return "expected one primary diagnostic in the fixture source"
            _, start_line, start_column, end_line, end_column = ranges[0]
            start, end = (start_line, start_column), (end_line, end_column)
            if start_line < 1 or start >= end or not ranges_fit_source(ranges, source_text):
                return "primary diagnostic range is outside the fixture source or empty"
            anchor = expectation["diagnostic_anchor"]
            line, column = source_anchor(source_text, anchor)
            anchor_start, anchor_end = (line, column), (line, column + len(anchor))
            if not (start < anchor_end and anchor_start < end):
                return "diagnostic does not point at the intended expression"
    return None


def check_receipt(
    expectation: dict[str, Any],
    source: Path,
    mode: EntryMode,
    *,
    returncode: int | None,
    stdout: bytes,
    stderr: bytes,
    timed_out: bool,
    witness: Sequence[RuntimeWitnessEvent] = (),
) -> str | None:
    """Return a mismatch, or None for an observation that meets this case's contract."""
    mismatch = check_process_observation(
        expectation, source, mode,
        returncode=returncode, stdout=stdout, stderr=stderr, timed_out=timed_out,
    )
    if mismatch:
        return mismatch

    if any(
        not isinstance(event, RuntimeWitnessEvent)
        or not isinstance(event.resource_id, str)
        or not event.resource_id.strip()
        for event in witness
    ):
        return "runtime witness event lacks a resource identity"
    if len({event.resource_id for event in witness}) > 1:
        return "runtime witness mixes resource identities"
    if tuple(event.kind for event in witness) != tuple(expectation.get("witness", ())):
        return "runtime witness sequence differs"
    return None


def check_case_receipts(receipt: dict[str, Any]) -> str | None:
    """Check the original fixture and both entry observations for one planned case."""
    case = receipt.get("case")
    cases = load_json((FIXTURES / "contract.json").read_bytes())["cases"]
    if not isinstance(case, str) or case not in cases:
        return "unknown T1 fixture"

    source = FIXTURES / f"{case}.ko"
    _, transform = build_project_source(source.read_bytes())
    if receipt.get("project_transform") != transform:
        return "project transform does not match the fixture"
    modes = receipt.get("modes")
    if not isinstance(modes, dict) or set(modes) != {mode.value for mode in EntryMode}:
        return "expected exactly the single and project observations"

    for mode in EntryMode:
        observed = modes[mode.value]
        source_key = {
            EntryMode.SINGLE: "original_source_sha256",
            EntryMode.PROJECT: "transformed_source_sha256",
        }[mode]
        if not isinstance(observed, dict) or observed.get("source_sha256") != transform[source_key]:
            return f"{mode.value}: source digest does not match this entry"
        try:
            returncode = observed["exit"]
            timed_out = observed["timed_out"]
            if (returncode is not None and type(returncode) is not int) or type(timed_out) is not bool:
                return f"{mode.value}: invalid process status"
            witness = observed.get("witness", [])
            if not isinstance(witness, list):
                return f"{mode.value}: witness must be a list"
            mismatch = check_receipt(
                cases[case], source, mode,
                returncode=returncode,
                stdout=base64.b64decode(observed["stdout_b64"], validate=True),
                stderr=base64.b64decode(observed["stderr_b64"], validate=True),
                timed_out=timed_out,
                witness=tuple(RuntimeWitnessEvent(**event) for event in witness),
            )
        except (KeyError, TypeError, ValueError):
            return f"{mode.value}: malformed observation"
        if mismatch:
            return f"{mode.value}: {mismatch}"
    return None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", type=Path, help="JSON observations from both entries for one T1 fixture")
    args = parser.parse_args()
    try:
        receipt = load_json(args.receipt.read_bytes())
        mismatch = check_case_receipts(receipt) if isinstance(receipt, dict) else "expected a JSON object"
    except (OSError, ValueError) as exc:
        parser.exit(1, f"T1 receipt: {exc}\n")
    if mismatch:
        parser.exit(1, f"T1 receipt: {mismatch}\n")
    print(f"T1 receipt matches the planned observations for {receipt['case']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
