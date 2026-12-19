#!/usr/bin/env python3
"""Check both T1 process layouts with kovenc. Runtime wait witnesses remain separate."""

import argparse
from pathlib import Path
from tempfile import TemporaryDirectory

from check_preview_install import load_json
from conformance_catalogs import PROJECT_SOURCE_PATH, PROJECT_TOML_BYTES
from conformance_runner import build_project_source, run_command_raw
from t1_acceptance_contract import FIXTURES, EntryMode, check_process_observation

TIMEOUT = 60


def observe(cli: Path, source: Path, mode: EntryMode, kind: str) -> dict:
    """Run the worker in the watchdog group to reap deadlocks and observe raw SIGABRT."""
    with TemporaryDirectory(prefix="koven-t1-") as tmp:
        root = Path(tmp)
        raw = source.read_bytes()
        if mode is EntryMode.PROJECT:
            transformed, transform = build_project_source(raw)
            path = root / PROJECT_SOURCE_PATH
            path.parent.mkdir(parents=True)
            path.write_bytes(transformed)
            (root / "project.toml").write_bytes(PROJECT_TOML_BYTES)
            args = ["--project", "project.toml", "--entry", transform["entry"]]
        else:
            (root / source.name).write_bytes(raw)
            args = [source.name]
        built = run_command_raw([str(cli), "build", *args, "-o", "worker"], root, TIMEOUT)
        if kind == "compile_fail":
            return built
        if built["timed_out"] or built["exit"] != 0 or built["stdout_bytes"] or built["stderr_bytes"]:
            raise ValueError(f"{source.name} {mode.value} build failed ({built['exit']}): {built['stderr_bytes']!r}")
        return run_command_raw(["./worker"], root, TIMEOUT)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, required=True)
    cli = parser.parse_args().cli.resolve()
    try:
        cases = load_json((FIXTURES / "contract.json").read_bytes())["cases"]
        for case, expected in cases.items():
            source = FIXTURES / f"{case}.ko"
            for mode in EntryMode:
                result = observe(cli, source, mode, expected["kind"])
                mismatch = check_process_observation(
                    expected, source, mode,
                    returncode=result["exit"], stdout=result["stdout_bytes"],
                    stderr=result["stderr_bytes"], timed_out=result["timed_out"],
                )
                if mismatch:
                    raise ValueError(f"{case} {mode.value}: {mismatch}, stderr={result['stderr_bytes']!r}")
    except (OSError, ValueError) as exc:
        parser.exit(1, f"T1 process check: {exc}\n")
    pending = [case for case, expected in cases.items() if expected.get("witness")]
    print(f"T1 process observations matched for {len(cases)} fixtures in both layouts.")
    print(f"Runtime wait witnesses still required for {', '.join(pending)}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
