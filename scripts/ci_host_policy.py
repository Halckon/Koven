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


VERSION = "3"
FRONTEND = re.compile(
    r"crates/lang-frontend/src/(lexer|parser|ownership_checking|type_checking|name_resolution)"
    r"/(?:[a-z0-9_]+/)*[a-z0-9_]+\.rs"
)
# Platform-neutral code: typed SSA construction, pure kernels and tests that reach the host only
# through the same generated program. Each entry is (root, suffix); the rest of the path must not
# name a sensitive area. LLVM, native, ABI, runtime and CLI build code stay outside this list.
NEUTRAL_ROOTS = (
    ("crates/lang-codegen/src/ssa/refine/build/", ".rs"),
    ("crates/lang-codegen/src/ssa/", ".rs"),
    ("crates/lang-codegen-kernel/", ".rs"),
    ("crates/lang-frontend-kernel/", ".rs"),
    ("crates/lang-frontend/tests/", ".rs"),
    ("crates/lang-cli/tests/native_cli/", ".rs"),
    ("crates/lang-cli/tests/project_cli/", ".rs"),
    ("conformance/", ".ko"),
    ("conformance/", ".json"),
    ("formal/", ".lean"),
    ("scripts/loan_kernel/", ".rs"),
)
NEUTRAL_FILES = frozenset(("crates/lang-cli/tests/native_cli.rs", "crates/lang-cli/tests/project_cli.rs",
                           "scripts/rust-size-policy.json"))
DOC_ROOTS = ("docs/specs/", "docs/archive/", "docs/architecture/", "docs/development/",
             "docs/adr/", "docs/proposals/", "docs/reviews/")
ROADMAP_DOCS = frozenset("docs/roadmap/" + name for name in
                         ("v1.json", "by-area.md", "by-stage.md", "by-phase.md"))
SENSITIVE = re.compile(
    r"(?:^|[^a-z0-9])(?:abi|ffi|target|platform|native|darwin|apple|macos|linux|unix|"
    r"windows|llvm|runtime|socket|net|io|libc|linker|preview|package|install|release|"
    r"toolchain|build|arch|aarch64|x86)(?:$|[^a-z0-9])", re.I
)
SHA = re.compile(r"[0-9a-f]{40}")
HEADER = re.compile(rb":(100644|000000) (100644|000000) [0-9a-f]{40} [0-9a-f]{40} ([AMD])")


def documentation_only(path, mode):
    """Share the docs gate boundary with PR reuse. Executable contracts stay code inputs."""
    if mode != "100644" or path == "docs/development/preview-candidate.md":
        return False
    # These root globs are explicit Rust/Preview inputs even with a Markdown suffix.
    if path.startswith(("LICENSE", "Cargo.")):
        return False
    if path in ROADMAP_DOCS:
        return True
    if path.startswith(DOC_ROOTS):
        return path.endswith((".md", ".svg"))
    return path.endswith(".md") and path.rpartition("/")[0] in ("", "docs")


def neutral(path):
    """Longest listed root wins, so `refine/build/` is not read as a build-system path."""
    if path in NEUTRAL_FILES:
        return True
    if not re.fullmatch(r"[A-Za-z0-9_./-]+", path):
        return False
    roots = [root for root, suffix in NEUTRAL_ROOTS if path.startswith(root) and path.endswith(suffix)]
    return bool(roots) and not SENSITIVE.search(path[len(max(roots, key=len)):])


def portable(path):
    return (documentation_only(path, "100644") or neutral(path)
            or bool(FRONTEND.fullmatch(path) and not SENSITIVE.search(path)))


def report(reason, count=None):
    dual = reason not in ("allowlisted-only", "documentation-only")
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
    docs_only = True
    for index in range(0, len(fields), 2):
        header = HEADER.fullmatch(fields[index])
        if not header:
            return report("nonregular-or-unknown-change", count)
        old, new, status = header.groups()
        if (old == b"000000") != (status == b"A") or (new == b"000000") != (status == b"D"):
            return report("invalid-mode", count)
        statuses.add(status)
        path = fields[index + 1].decode("utf-8", errors="strict")
        if documentation_only(path, "100644"):
            continue
        docs_only = False
        if not portable(path):
            return report("sensitive-or-unclassified-path", count)
    # Both sides of a documentation move were checked, including deleted paths.
    if docs_only:
        return report("documentation-only", count)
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
    actual = None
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
    topic = classify_diff(bases[0], head)
    if actual and topic["reason"] == "documentation-only" and actual["reason"] != topic["reason"]:
        return report("unexpected-merge-delta")
    return topic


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
