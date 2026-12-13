#!/usr/bin/env python3
"""SPEC-0944：逐条实测 docs/tutorials/known-limitations.md。

每条限制有两段源码：`limit-<id>` 必须通过 `kovenc check` 却在 `kovenc build` 以退出码 2 精确失败；
`fix-<id>` 是绕行写法，`kovenc run` 必须以 0 退出并输出约定文本。限制被修好时本检查失败，
提示同步删除或改写该条。
"""

import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PAGE = ROOT / "docs/tutorials/known-limitations.md"
MANIFEST = ROOT / "docs/tutorials/known-limitations.json"


def parse(text, manifest):
    """返回 `(row, limit_source, fix_source)`；清单与代码块必须一一对应。"""
    fences = re.findall(r"^```koven ((?:limit|fix)-[a-z0-9-]+)\n(.*?)^```$", text, re.M | re.S)
    sources = dict(fences)
    rows = json.loads(manifest)["limitations"]
    ids = [row["id"] for row in rows]
    expected = {f"{kind}-{i}" for i in ids for kind in ("limit", "fix")}
    if len(sources) != len(fences) or len(set(ids)) != len(ids) or set(sources) != expected:
        raise ValueError("known-limitations fences and manifest entries do not match one to one")
    return [(row, sources[f"limit-{row['id']}"], sources[f"fix-{row['id']}"]) for row in rows]


def run(command, directory):
    return subprocess.run(command, cwd=directory, capture_output=True, text=True, timeout=120)


def expect(result, exit_code, stdout, stderr, what):
    actual = (result.returncode, result.stdout, result.stderr)
    if actual != (exit_code, stdout, stderr):
        raise AssertionError(f"{what}: expected {(exit_code, stdout, stderr)!r}, got {actual!r}")


def check(cli, rows):
    """逐条执行；返回通过条数。"""
    for row, limit, fix in rows:
        name = row["id"]
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory / "source.ko").write_text(limit, encoding="utf-8")
            expect(run([str(cli), "check", "source.ko"], directory), 0, "", "", f"{name}: check")
            built = run([str(cli), "build", "source.ko", "-o", "program"], directory)
            if built.returncode == 0:
                raise AssertionError(f"{name}: limitation no longer reproduces; update the page")
            expect(built, 2, "", row["stderr"], f"{name}: build")
            (directory / "source.ko").write_text(fix, encoding="utf-8")
            expect(run([str(cli), "run", "source.ko"], directory), 0, row["stdout"], "",
                   f"{name}: workaround")
        print(f"reproduced: {name}")
    return len(rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/kovenc")
    arguments = parser.parse_args()
    rows = parse(PAGE.read_text(encoding="utf-8"), MANIFEST.read_text(encoding="utf-8"))
    print(f"known limitations: {check(arguments.cli.resolve(strict=True), rows)} reproduced")
