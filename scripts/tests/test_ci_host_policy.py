"""Exercise the CI classifier using real Git trees, not an API file sample."""
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "ci_host_policy.py"
SPEC = importlib.util.spec_from_file_location("ci_host_policy", SCRIPT)
policy = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(policy)

PARSER = "crates/lang-frontend/src/parser/engine/expr.rs"
DUAL = "full-dual-host"
LINUX = "linux-required"


class HostPolicyTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.repo = Path(work.name)
        self.git("init", "-q")
        self.write("Cargo.lock")
        self.write(PARSER)
        self.base = self.commit()
        self.write(PARSER, "changed")
        self.head = self.commit()

    def git(self, *args):
        return subprocess.check_output(
            ["git", "-c", "user.name=test", "-c", "user.email=test@example.org",
             "-c", "commit.gpgSign=false", *args], cwd=self.repo, text=True
        ).strip()

    def write(self, name, text="example"):
        path = self.repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-qm", "fixture")
        return self.git("rev-parse", "HEAD")

    def pr(self):
        return {"pull_request": {"base": {"sha": self.base, "ref": "main"},
                                 "head": {"sha": self.head}, "labels": []}}

    def run_policy(self, event, name="pull_request", sha=None):
        outputs = self.repo / ".git" / "outputs"
        outputs.write_text("previous=value\n")
        env = dict(os.environ, GITHUB_SHA=sha or self.git("rev-parse", "HEAD"))
        with tempfile.NamedTemporaryFile("w") as payload:
            json.dump(event, payload)
            payload.flush()
            result = json.loads(subprocess.check_output(
                [sys.executable, str(SCRIPT), "--event-name", name, "--event-path", payload.name,
                 "--github-output", str(outputs)], env=env,
                cwd=self.repo,
            ))
        self.assertEqual(result["policy_version"], "3")
        self.assertEqual(result["macos_required"], result["tier"] == DUAL)
        self.assertEqual(outputs.read_text().splitlines(), [
            "previous=value", "policy_version=3",
            f"macos_required={str(result['macos_required']).lower()}",
            f"tier={result['tier']}", f"reason={result['reason']}",
        ])
        self.assertNotIn("passed", result)
        return result

    def test_docs_only_includes_archival_moves_but_not_script_inputs(self):
        self.write("docs/specs/active/0012-example.md")
        self.base = self.commit()
        (self.repo / "docs/specs/active/0012-example.md").unlink()
        for path in ("docs/archive/specs/0012-example.md", "docs/architecture/llvm.md",
                     "docs/adr/accepted/plan.md", "docs/specs/inventory.md", "docs/development/testing.md",
                     "docs/roadmap/v1.json", "docs/reviews/report.md", "docs/proposals/example.md",
                     "docs/specs/dependency-graph.svg", "CONTRIBUTING.md", "docs/README.md"):
            self.write(path)
        self.head = self.commit()
        self.assertEqual(self.run_policy(self.pr())["reason"], "documentation-only")
        push = {"before": self.base, "after": self.head, "ref": "refs/heads/main",
                "forced": False, "deleted": False}
        self.assertEqual(self.run_policy(push, "push")["reason"], "documentation-only")
        self.write(PARSER, "more code")
        self.head = self.commit()
        self.assertNotEqual(self.run_policy(self.pr())["reason"], "documentation-only")

    def test_root_readmes_do_not_force_rust_or_preview(self):
        for path in ("README.md", "README_CN.md"):
            self.write(path)
        self.base = self.commit()
        for path in ("README.md", "README_CN.md"):
            self.write(path, "new links")
        self.head = self.commit()
        self.assertEqual(self.run_policy(self.pr())["tier"], LINUX)
        forced = self.pr()
        forced["pull_request"]["labels"] = [{"name": "ci:macos"}]
        self.assertEqual(self.run_policy(forced)["tier"], DUAL)
        for path in ("docs/guide/README.md", "docs/tutorials/example.md", "scripts/check_docs.py",
                     "crates/lang-codegen/src/lib.rs", ".github/workflows/ci.yml", "other/README.md",
                     "docs/development/preview-candidate.md", "docs/compiler-specs/contract.md",
                     "docs/specs/check.py", "docs/roadmap/other.json"):
            with self.subTest(path=path):
                self.git("checkout", "-q", "--detach", self.head)
                self.write(path)
                mixed = self.pr()
                mixed["pull_request"]["head"]["sha"] = self.commit()
                self.assertEqual(self.run_policy(mixed)["tier"], DUAL)

    def test_allowlisted_and_main(self):
        self.assertEqual(self.run_policy(self.pr())["tier"], LINUX)
        push = {"before": self.base, "after": self.head, "ref": "refs/heads/main",
                "forced": False, "deleted": False}
        self.assertEqual(self.run_policy(push, "push")["tier"], LINUX)
        push["ref"] = "refs/tags/v1.0"
        self.assertEqual(self.run_policy(push, "push")["tier"], DUAL)

    def test_three_dot_excludes_changes_unique_to_base(self):
        self.git("checkout", "-q", "--detach", self.base)
        self.write("Cargo.lock", "main only")
        self.base = self.commit()
        self.git("checkout", "-q", "--detach", self.head)
        self.assertEqual(self.run_policy(self.pr())["tier"], LINUX)

    def test_sensitive_rename_origin_and_no_file_limit(self):
        self.git("mv", "Cargo.lock", "crates/lang-frontend/src/parser/old.rs")
        for i in range(310):
            self.write(f"docs/proposals/{i}.md")
        self.head = self.commit()
        result = self.run_policy(self.pr())
        self.assertEqual(result["tier"], DUAL)
        self.assertEqual(result["changed_path_count"], 313)

    def test_empty_missing_incomplete_or_ambiguous(self):
        for head in (self.base, "a" * 40, "HEAD", None):
            event = self.pr()
            event["pull_request"]["head"]["sha"] = head
            self.assertEqual(self.run_policy(event)["tier"], DUAL)
        for labels in (None, {}, [{}], [{"name": "CI:MacOS"}]):
            event = self.pr()
            event["pull_request"]["labels"] = labels
            self.assertEqual(self.run_policy(event)["tier"], DUAL)
        event = self.pr()
        del event["pull_request"]["labels"]
        self.assertEqual(self.run_policy(event)["tier"], DUAL)
        for name in ("schedule", "workflow_dispatch", "release", "merge_group", "unknown"):
            self.assertEqual(self.run_policy(self.pr(), name)["tier"], DUAL)

    def test_checkout_and_merge_identity(self):
        self.assertEqual(self.run_policy(self.pr(), sha=self.base)["tier"], DUAL)
        tree = self.git("rev-parse", "HEAD^{tree}")
        merge = self.git("commit-tree", tree, "-p", self.base, "-p", self.head, "-m", "merge")
        self.git("checkout", "-q", "--detach", merge)
        self.assertEqual(self.run_policy(self.pr())["tier"], LINUX)
        self.write("scripts/ci_host_policy.py")
        self.git("add", "-A")
        injected = self.git("commit-tree", self.git("write-tree"), "-p", self.base,
                            "-p", self.head, "-m", "merge")
        self.git("checkout", "-q", "--detach", injected)
        self.assertEqual(self.run_policy(self.pr())["tier"], DUAL)
        self.assertEqual(self.run_policy(self.pr())["reason"], "sensitive-or-unclassified-path")
        self.write(PARSER, "unrelated")
        self.commit()
        self.assertEqual(self.run_policy(self.pr())["reason"], "unexpected-parents")

    def test_main_risk_and_nonforward(self):
        self.write(".github/workflows/ci.yml")
        push = {"before": self.base, "after": self.commit(), "ref": "refs/heads/main",
                "forced": False, "deleted": False}
        self.assertEqual(self.run_policy(push, "push")["tier"], DUAL)
        self.git("checkout", "-q", "--detach", self.head)
        self.assertEqual(self.run_policy(dict(push, after=self.head, forced=True), "push")["tier"], DUAL)
        self.assertEqual(self.run_policy(dict(push, before=push["after"], after=self.head),
                                         "push")["reason"], "ambiguous-history")

    def test_portable_rename_stays_dual(self):
        self.git("mv", PARSER, PARSER.replace("expr.rs", "renamed.rs"))
        self.head = self.commit()
        self.assertEqual(self.run_policy(self.pr())["reason"], "possible-rename")

    def test_paths(self):
        for path in ("docs/proposals/syntax.md", PARSER,
                     "crates/lang-frontend/src/ownership_checking/loan.rs",
                     "crates/lang-codegen/src/ssa/refine/a.rs",
                     "crates/lang-codegen/src/ssa/refine/build/tagged.rs",
                     "crates/lang-codegen/src/ssa/unit_lower/type_lower.rs",
                     "crates/lang-frontend-kernel/src/loan.rs",
                     "crates/lang-cli/tests/native_cli.rs",
                     "crates/lang-cli/tests/native_cli/elvis_value_delivery.rs",
                     "crates/lang-cli/tests/project_cli/mixed_loop_cleanup.rs",
                     "conformance/probes/p01.ko", "formal/parser/f6/F6.lean",
                     "scripts/rust-size-policy.json"):
            self.assertTrue(policy.portable(path), path)
        for path in ("docs/guide/01.md", "docs/tutorials/a.md", "docs/development/preview-candidate.md",
                     "docs/compiler-specs/README.md",
                     # Host-dependent code keeps both hosts, inside and outside the neutral roots.
                     "crates/lang-codegen/src/ssa/unit_plan/runtime_layout.rs",
                     "crates/lang-codegen/src/ssa/unit_lower_tests/direct_resource_abi.rs",
                     "crates/lang-codegen/src/ssa/build/link.rs",
                     "crates/lang-codegen/src/llvm/adapter/map.rs", "crates/lang-codegen/src/native.rs",
                     "crates/lang-codegen/src/ssa/refine/Cargo.toml",
                     "crates/lang-cli/tests/native_cli/net_timeout.rs",
                     "crates/lang-cli/src/unit_build.rs", "conformance/run.sh",
                     "crates/lang-codegen/src/ssa/refine/a\nb.rs",
                     "crates/lang-frontend/src/parser/native.rs", ".github/workflows/ci.yml",
                     "scripts/setup.sh", "rust-toolchain.toml", "crates/lang-std/socket.ko",
                     "crates/lang-frontend/src/parser/foo\nbar.rs", "mystery.rs"):
            self.assertFalse(policy.portable(path), path)

    def test_gitlinks_symlinks_unknown_status_or_truncated(self):
        for mode, status in (("160000", "M"), ("120000", "A"), ("100644", "X")):
            record = f":100644 {mode} {self.base} {self.head} {status}\0{PARSER}\0"
            self.assertEqual(policy.assess(record.encode())["tier"], DUAL)
        self.assertEqual(policy.assess(b":100644 100644")["tier"], DUAL)


if __name__ == "__main__":
    unittest.main()
