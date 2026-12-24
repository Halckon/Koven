#!/usr/bin/env python3
"""Reject failed or unexpectedly skipped required CI jobs (SPEC-0239)."""

import json
import os


def check_results(needs, event, ref, reuse_verified=False):
    """Return errors for the exact jobs required by this event and change set."""
    errors = []
    changes = needs.get("changes", {})
    if changes.get("result") != "success":
        return ["changes must succeed before any skipped gate can be accepted"]
    outputs = changes.get("outputs", {})
    for name in ("docs", "rust", "editors", "preview", "macos"):
        if outputs.get(name) not in ("true", "false"):
            errors.append(f"changes.{name} is missing or invalid")
    if outputs.get("host_policy_version") != "3":
        errors.append("changes.host_policy_version is missing or unsupported")
    manual_or_scheduled = event in ("workflow_dispatch", "schedule")
    macos = outputs.get("macos") == "true"
    if manual_or_scheduled and not macos:
        errors.append("full regression requires macOS")
    if errors:
        return errors
    reuse = outputs.get("reuse", "false")
    if reuse not in ("true", "false"):
        return ["changes.reuse is invalid"]
    if reuse == "true" and (event != "pull_request" or not reuse_verified):
        return ["code CI reuse requires independently verified same-PR evidence"]
    reused = reuse == "true"
    docs_only = outputs.get("docs_only") == "true"
    if docs_only and (event not in ("push", "pull_request") or macos or reused
                      or any(outputs[key] == "true" for key in ("rust", "preview", "editors"))):
        return ["documentation-only classification conflicts with required checks"]
    force = (ref == "refs/heads/main" and not docs_only) or manual_or_scheduled
    rust = outputs["rust"] == "true" or outputs["preview"] == "true" or force
    full = rust and (event == "pull_request" or force)
    preview = (outputs["preview"] == "true" or force) and full
    required = {"rust-size": True, "dependencies": True, "docs": docs_only or outputs["docs"] == "true" or force or event == "pull_request", "fmt": rust,
                "clippy": full, "test": full, "test-d10": full, "test-e2": full, "test-net-scope": full, "editors": outputs["editors"] == "true" or force}
    required["test-macos-d10-e2"] = full and macos
    for phase in ("produce", "consume"):
        required[f"preview-linux-{phase}"] = preview
        required[f"preview-macos-{phase}"] = preview and macos
    if reused:
        for name in required:
            if name not in ("docs", "rust-size", "dependencies"):
                required[name] = False
    for name, must_run in required.items():
        expected = "success" if must_run else "skipped"
        actual = needs.get(name, {}).get("result")
        if actual != expected:
            errors.append(f"{name}: expected {expected}, got {actual}")
    if required["test-macos-d10-e2"]:
        suites = needs.get("test-macos-d10-e2", {}).get("outputs", {})
        for suite in ("d10", "e2"):
            if suites.get(suite) != "success":
                errors.append(f"test-macos-d10-e2.{suite}: expected success")
    return errors


if __name__ == "__main__":
    needs = json.loads(os.environ["CI_NEEDS"])
    outputs = needs.get("changes", {}).get("outputs", {})
    verified = False
    if outputs.get("reuse") == "true":
        from pr_ci_reuse import verify_selected
        try:
            verified = verify_selected(outputs)
        except Exception as error:
            print(f"Reuse evidence unavailable at final verification: {type(error).__name__}")
    problems = check_results(needs, os.environ["GITHUB_EVENT_NAME"],
                             os.environ["GITHUB_REF"], reuse_verified=verified)
    if problems:
        raise SystemExit("\n".join(problems))
    print("All required jobs succeeded; skips follow event/path rules or independently verified prior code CI.")
