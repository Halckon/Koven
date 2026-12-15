#!/usr/bin/env python3
"""Select the CI hosts before scheduling; this is not a test receipt.

Only regular, allowlisted files can reduce the host set. Inspect exact Git
trees rather than paginated API results. For synthetic PR checkouts, check
both the topic diff and the actual merge delta relative to its first parent.
"""
import os
import argparse
import json
from pathlib import Path
import re
import subprocess


VERSION = "2"
FRONTEND = re.compile(
    r"crates/lang-frontend/src/(lexer|parser|ownership_checking|type_checking|name_resolution)"
    r"/(?:[a-z0-9_]+/)*[a-z0-9_]+\.rs"
)
PROPOSAL = re.compile(r"docs/proposals/[A-Za-z0-9_-]+\.md")
SENSITIVE = re.compile(
    r"(?:^|[^a-z0-9])(?:abi|ffi|target|platform|native|darwin|apple|macos|linux|unix|"
    r"windows|llvm|runtime|socket|net|io|libc|linker|preview|package|install|release|"
    r"toolchain|build|arch|aarch64|x86)(?:$|[^a-z0-9])", re.I
)
SHA = re.compile(r"[0-9a-f]{40}")
HEADER = re.compile(rb":(100644|000000) (100644|000000) [0-9a-f]{40} [0-9a-f]{40} ([AMD])")


def portable(path):
    # Shared SSA/Refine, Guide, tutorials, scripts, platform and unknown inputs
    # all stay dual. Never infer portability merely from a file extension.
    return path in ("README.md", "README_CN.md") or bool((FRONTEND.fullmatch(path) or PROPOSAL.fullmatch(path))
                and not SENSITIVE.search(path))


def report(reason, count=None):
    dual = reason != "allowlisted-only"
    return {"policy_version": VERSION, "reason": reason,
            "changed_path_count": count, "macos_required": dual,
            "tier": "full-dual-host" if dual else "linux-required"}


def assess(raw):
    if not raw:
        return report("empty-diff", 0)
    fields = raw.split(b"\0")
    if fields.pop() or len(fields) % 2:
        return report("invalid-diff")
    count = len(fields) // 2
    statuses = set()
    for index in range(0, len(fields), 2):
        header = HEADER.fullmatch(fields[index])
        if not header:
            return report("nonregular-or-unknown-change", count)
        old, new, status = header.groups()
        if (old == b"000000") != (status == b"A") or (new == b"000000") != (status == b"D"):
            return report("invalid-mode", count)
        statuses.add(status)
        if not portable(fields[index + 1].decode("utf-8", errors="replace")):
            return report("sensitive-or-unclassified-path", count)
    # --no-renames always exposes both paths. Any A+D pair may be a
    # rename, even for edited contents below Git's similarity threshold.
    if {b"A", b"D"} <= statuses:
        return report("possible-rename", count)
    return report("allowlisted-only", count)


def git(*args):
    return subprocess.check_output(
        ["git", "--no-replace-objects", *args], stderr=subprocess.DEVNULL, timeout=30
    )


def classify_diff(start, end):
    return assess(git("diff", "--raw", "-z", "--no-abbrev", "--no-renames",
                      "--no-ext-diff", "--ignore-submodules=none", start, end, "--"))


def classify(name, event):
    if name == "pull_request":
        pr = event["pull_request"]
        if pr["base"]["ref"] != "main":
            return report("unexpected-base")
        labels = pr["labels"]
        if not isinstance(labels, list):
            return report("unknown-labels")
        for label in labels:
            value = label["name"]
            if not isinstance(value, str) or not value.strip():
                return report("unknown-labels")
            if value.strip().casefold() == "ci:macos":
                return report("forced-by-label")
        base, head = pr["base"]["sha"], pr["head"]["sha"]
    elif name == "push" and event["ref"] == "refs/heads/main":
        if event.get("forced") is not False or event.get("deleted") is not False:
            return report("unexpected-push")
        base, head = event["before"], event["after"]
    else:
        return report("other-event")
    if not all(SHA.fullmatch(sha) and sha != "0" * 40 for sha in (base, head)):
        return report("invalid-commit")
    if git("rev-parse", "--is-shallow-repository").strip() != b"false":
        return report("shallow-checkout")
    checkout = git("rev-parse", "--verify", "HEAD").decode("ascii").strip()
    if checkout != os.environ.get("GITHUB_SHA"):
        return report("unexpected-checkout")
    for sha in (base, head):
        if git("cat-file", "-t", sha).strip() != b"commit":
            return report("invalid-commit")
    if checkout != head:
        if name != "pull_request" or git("show", "-s", "--format=%P", checkout).decode().split() != [base, head]:
            return report("unexpected-parents")
        actual = classify_diff(base, checkout)
        if actual["macos_required"]:
            return actual
    bases = git("merge-base", "--all", base, head).decode("ascii").splitlines()
    if len(bases) != 1 or (name == "push" and bases[0] != base):
        return report("ambiguous-history")
    if bases[0] == head:
        return report("empty-diff", 0)
    return classify_diff(bases[0], head)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--event-name", required=True)
    parser.add_argument("--event-path", type=Path, required=True)
    parser.add_argument("--github-output", type=Path)
    args = parser.parse_args()
    try:
        event = json.loads(args.event_path.read_text(encoding="utf-8"))
        result = classify(args.event_name, event)
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
        result = report("incomplete-event-or-history")
    if args.github_output:
        with args.github_output.open("a", encoding="utf-8") as out:
            for key in ("policy_version", "macos_required", "tier", "reason"):
                print(f"{key}={str(result[key]).lower()}", file=out)
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
