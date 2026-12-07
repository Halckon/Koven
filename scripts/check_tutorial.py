#!/usr/bin/env python3
"""Execute Markdown-only tutorial sources against complete public CLI contracts."""

import argparse
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]

TUTORIAL_MARKDOWN = "docs/tutorials/koven-tour.md"
TUTORIAL_EXAMPLES = "docs/tutorials/examples.json"
TUTORIAL_PROJECT = ('schema = "koven.project"\nversion = 1\n\n[project]\nlanguage-version = "1"\n'
                    'name = "tutorial"\nsource-roots = ["src"]\n')


def parse_examples(text, manifest):
    # Git blobs can retain CRLF, while the producer reads Markdown in text mode.
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    blocks = re.findall(r"^```koven ([a-z0-9-]+)\n(.*?)^```$", text, re.M | re.S)
    sources = dict(blocks)
    rows = json.loads(manifest)["examples"]
    ids = [row["id"] for row in rows]
    references = []
    for row in rows:
        files = row.get("files", {"source.ko": row["id"]})
        for path, source_id in files.items():
            parsed = PurePosixPath(path)
            if parsed.is_absolute() or ".." in parsed.parts or parsed.suffix != ".ko":
                raise ValueError("tutorial file must be a relative .ko path without traversal")
            references.append(source_id)
        if not files or row["id"] not in files.values():
            raise ValueError("example must reference its own source fence")
        if "files" in row and not row.get("entry"):
            raise ValueError("project example requires explicit entry")
        if "cases" in row:
            cases = row["cases"]
            if (row["status"] != "executable" or not isinstance(cases, list) or not cases
                    or any(key in row for key in ("args", "artifact", "run"))):
                raise ValueError("argv cases require an executable example with unambiguous outputs")
            for case in cases:
                if (not isinstance(case, dict) or set(case) != {"args", "artifact", "run"}
                        or not isinstance(case["args"], list)
                        or any(not isinstance(arg, str) for arg in case["args"])):
                    raise ValueError("argv case requires a string argument list and both outputs")
            if len({tuple(case["args"]) for case in cases}) != len(cases):
                raise ValueError("duplicate argv case")
    if (len(sources) != len(blocks) or len(set(ids)) != len(ids)
            or len(set(references)) != len(references) or set(references) != set(sources)):
        raise ValueError("tutorial source/contract identity mismatch or duplicate")
    return [(row, {path: sources[source_id] for path, source_id in
                   row.get("files", {"source.ko": row["id"]}).items()}) for row in rows]


def load_examples(root=ROOT):
    examples = parse_examples((root / TUTORIAL_MARKDOWN).read_text(encoding="utf-8"),
                              (root / TUTORIAL_EXAMPLES).read_text(encoding="utf-8"))
    statuses = [row["status"] for row, _ in examples]
    if statuses.count("executable") != 23:
        raise ValueError("expected twenty-three executable contracts")
    if statuses.count("diagnostic") != 5:
        raise ValueError("expected five diagnostic contracts")
    if statuses.count("planned") != 1:
        raise ValueError("expected one explicit planned example")
    if set(statuses) - {"executable", "diagnostic", "planned"}:
        raise ValueError("unknown tutorial status")
    return examples


def parameter_report_files(examples):
    """Render the Preview smoke project from an already parsed tutorial."""
    example = next((item for item in examples if item[0]["id"] == "parameter-report"), None)
    if example is None:
        raise ValueError("missing canonical parameter-report tutorial")
    row, sources = example
    return row, {
        **{path: text.encode("utf-8") for path, text in sources.items()},
        "project.toml": TUTORIAL_PROJECT.encode("utf-8"),
        "contract.json": (json.dumps(row, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode("utf-8"),
    }


def assert_output(command, expected, cwd):
    result = subprocess.run(command, cwd=cwd, capture_output=True)
    # Decode without universal-newline translation: words may contain literal CR bytes.
    actual = dict(exit=result.returncode, stdout=result.stdout.decode('utf-8'),
                  stderr=result.stderr.decode('utf-8'))
    if actual != expected:
        raise AssertionError(f"{command}: expected {expected!r}, got {actual!r}")


def run_case(cli, row, case, directory, execute=None):
    """Execute a loaded case in its own prepared project using full CLI oracles."""
    execute = assert_output if execute is None else execute
    inputs = (["--project", "project.toml", "--entry", row["entry"]]
              if "files" in row else ["source.ko"])
    build = [str(cli), "build", *inputs, "-o", "program"]
    if row["status"] == "diagnostic":
        build.insert(1, "--message-format=json")
    execute(build, row["build"], directory)
    if row["status"] == "diagnostic":
        if {p.name for p in directory.iterdir()} != {"source.ko"}:
            raise AssertionError("failed tutorial build left artifacts")
    else:
        execute([str(directory / "program"), *case["args"]], case["artifact"], directory)
        execute([str(cli), "run", *inputs, "--", *case["args"]], case["run"], directory)


def check(cli, selected=None):
    examples = load_examples()
    ids = {row["id"] for row, _ in examples}
    if selected is not None and (len(set(selected)) != len(selected) or not set(selected) <= ids):
        raise ValueError("unknown or duplicate tutorial selection")
    passed = 0
    planned = 0
    for row, sources in examples:
        if selected is not None and row["id"] not in selected:
            continue
        if row["status"] == "planned":
            print(f"planned: {row['id']} (not executed)")
            planned += 1
            continue
        for case in row.get("cases", [row]):
            with tempfile.TemporaryDirectory(prefix="koven-tutorial-") as temporary:
                directory = Path(temporary)
                for path, source in sources.items():
                    destination = directory / path
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    destination.write_text(source)
                if "files" in row:
                    (directory / "project.toml").write_text(
                        'schema = "koven.project"\nversion = 1\n\n[project]\nlanguage-version = "1"\n'
                        'name = "tutorial"\nsource-roots = ["src"]\n')
                run_case(cli, row, case, directory)
                passed += 1
                suffix = f" argv={case['args']!r}" if "cases" in row else ""
                print(f"passed: {row['id']}{suffix}")
    print(f"tutorial: {passed} executed cases; {planned} planned in selection")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/kovenc")
    parser.add_argument("--example", action="append", help="execute only this example ID; repeatable")
    args = parser.parse_args()
    check(args.cli.resolve(), args.example)
