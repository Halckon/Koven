"""Recovery contracts: real shell composition and declared dependency mutations."""

import copy
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("dependencies", ROOT / "scripts/check_workspace_dependencies.py")
DEPS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(DEPS)


class DependencyContracts(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.packages = []
        for name in sorted(DEPS.MEMBERS):
            path = Path(self.directory.name) / name
            path.mkdir()
            (path / "Cargo.toml").write_text("[package]\n")
            self.packages.append(dict(id=name, name=name, manifest_path=str(path / "Cargo.toml"), dependencies=[]))
        self.metadata = dict(workspace_members=[p["id"] for p in self.packages], packages=self.packages)
        for source, target in sorted(DEPS.EDGES):
            self.package(source)["dependencies"].append(dict(name=target, path=str(Path(self.directory.name) / target), kind=None, target=None, optional=False, rename=None))

    def package(self, name):
        return next(p for p in self.packages if p["name"] == name)

    def test_valid_and_all_declaration_kinds_and_aliases(self):
        for kind in (None, "dev", "build"):
            for target in (None, 'cfg(target_os = "macos")'):
                with self.subTest(kind=kind, target=target):
                    dep = self.package("lang-codegen")["dependencies"][0]
                    dep.update(kind=kind, target=target, optional=True, rename="alias")
                    self.assertEqual([], DEPS.check_metadata(self.metadata))

    def test_duplicate_reverse_nonmember_and_invalid_paths(self):
        baseline = copy.deepcopy(self.metadata)
        original = self.package("lang-codegen")["dependencies"][0]
        self.package("lang-codegen")["dependencies"].append(copy.deepcopy(original))
        self.assertTrue(DEPS.check_metadata(self.metadata))
        for name, path in (("lang-cli", "lang-cli"), ("external", "."), ("missing", "absent"), ("bad", "\0")):
            metadata = copy.deepcopy(baseline)
            metadata["packages"][0]["dependencies"].append(dict(name=name, path=str(Path(self.directory.name) / path)))
            with self.subTest(path=path):
                self.assertTrue(DEPS.check_metadata(metadata))

    def test_members_and_required_edges_cannot_disappear(self):
        self.metadata["workspace_members"].pop()
        self.assertTrue(DEPS.check_metadata(self.metadata))
        self.metadata["workspace_members"] = [p["id"] for p in self.packages]
        self.package("lang-cli")["dependencies"].pop()
        self.assertTrue(DEPS.check_metadata(self.metadata))

    def test_workflow_actual_job_is_unconditional_and_required(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        match = re.search(r"^  dependencies:\n(.*?)(?=^  [a-z-]+:|\Z)", workflow, re.M | re.S)
        self.assertIsNotNone(match)
        body = "\n".join(line for line in match[1].splitlines() if not line.lstrip().startswith("#"))
        self.assertNotRegex(body, r"\bif:")
        self.assertIn("run: python3 scripts/check_workspace_dependencies.py", body)
        summary = workflow.split('  ci-passed:\n', 1)[1].split('    if:', 1)[0]
        self.assertRegex(summary, r'needs: \[[^\]]*\bdependencies\b[^\]]*\]')
        self.assertIn("- 'scripts/rust_test_artifact.rs'", workflow)


class CompositionContracts(unittest.TestCase):
    graph_step = "python3 scripts/check_lsp_source_graph.py fixture-target/debug/kovenc fixture-target/debug/lang-lsp"
    k02_step = "python3 scripts/check_ownership_k02_entries.py --cli fixture-target/debug/kovenc --lsp fixture-target/debug/lang-lsp"
    python_steps = ("check_tutorial", "check_kovenlings", "check_api_examples", "check_agent_pilot",
                    "check_agent_navigation", "check_agent_project_tests")

    def python_command(self, step):
        command = f"python3 scripts/{step}.py"
        if step.startswith("check_agent_"):
            command += " --cli fixture-target/debug/kovenc"
        if step == "check_agent_navigation":
            command += " --lsp fixture-target/debug/lang-lsp"
        return command

    def invoke(self, fail=""):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)
            log = path / "calls"
            stub = '#!/bin/sh\nprintf "%s %s\\n" "$(basename "$0")" "$*" >> "$CALL_LOG"\ncase "$*" in *"$FAIL_MATCH"*) [ -z "$FAIL_MATCH" ] || exit 37;; esac\n'
            for tool in ("cargo", "python3"):
                executable = path / tool
                executable.write_text(stub)
                executable.chmod(0o755)
            result = subprocess.run(["bash", "scripts/check_integration.sh"], cwd=ROOT,
                                    # Stub tests model composition, not the hosting runner.
                                    env={**os.environ, "GITHUB_ACTIONS": "false", "CARGO_TARGET_DIR": "fixture-target", "PATH": f"{path}:{os.environ['PATH']}", "CALL_LOG": str(log), "FAIL_MATCH": fail}, capture_output=True)
            return result.returncode, log.read_text().splitlines()

    def test_host_ci_environment_does_not_pollute_stub_contract(self):
        with mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true", "RUNNER_OS": "Linux"}):
            status, calls = self.invoke()
        self.assertEqual(0, status)
        self.assertFalse(any("ci_disk_usage.py" in line for line in calls))

    def test_selection_is_unique_and_bounded(self):
        status, calls = self.invoke()
        self.assertEqual(0, status)
        cargo = [line for line in calls if line.startswith("cargo ")]
        targets = [target for line in cargo for target in re.findall(r"--test ([a-z0-9_]+)", line)]
        other_targets = [target for target in targets
                         if target not in ("compilation_unit_index", "multifile_name_resolution")]
        self.assertEqual(len(other_targets), len(set(other_targets)))
        # Retain the existing review targets and the bounded additions.
        added_targets = ("multifile_type_signatures", "parser_interface_delegation",
                         "parser_index_recovery", "unit_iteration_nested_capture_scope",
                         "unit_iteration_sources", "unit_map_iteration_sources",
                         "builtin_result", "local_project_visibility")
        for target in added_targets:
            self.assertEqual(1, other_targets.count(target))
        retained_targets = [target for target in other_targets
                            if target not in added_targets]
        self.assertEqual(151, len(retained_targets))
        self.assertEqual(159, len(other_targets))
        self.assertEqual(1, retained_targets.count("formatting"))
        self.assertEqual(1, targets.count("ownership_value_api"))
        self.assertEqual(1, other_targets.count("type_text_extension"))
        self.assertEqual(1, targets.count("unit_direct_call_loan_ends"))
        for target in ("unit_single_source_analysis", "single_file_fact_compile_contracts"):
            self.assertEqual(1, targets.count(target))
        for target in ("single_file_analysis", "single_file_analysis_compile_contracts"):
            self.assertNotIn(target, targets)
        self.assertEqual(5, targets.count("compilation_unit_index"))
        self.assertEqual(8, targets.count("multifile_name_resolution"))
        self.assertEqual(1, targets.count("unit_closure_assignment_recovery"))
        self.assertEqual(1, targets.count("closure_assignment_safety_rebuild"))
        for target in ("ownership_constants", "ownership_structural", "ownership_nullable_when", "map_closure_lifetime_matrix"):
            self.assertEqual(1, targets.count(target))
        self.assertEqual(1, targets.count("final_type_admission"))
        self.assertEqual(1, targets.count("control_branch_join"))
        self.assertEqual(1, targets.count("while_flow_facts"))
        self.assertEqual(1, targets.count("checked_integer_conversion"))
        self.assertEqual(1, targets.count("integer_range_values"))
        self.assertEqual(1, targets.count("integer_range_iteration"))
        self.assertEqual(1, targets.count("integer_range_iteration_ownership"))
        self.assertEqual(1, targets.count("type_iteration_unit"))
        self.assertEqual(1, targets.count("canonical_type_tables"))
        self.assertEqual(1, targets.count("enum_case_borrow_categories"))
        for target in ("compilation_unit_memory_document", "unit_recovery",
                       "unit_recovery_missing_names", "unit_recovery_rejected_headers",
                       "unit_recovery_this", "unit_recovery_this_context", "unit_recovery_nominal_error"):
            self.assertEqual(1, targets.count(target))
        self.assertEqual(26, len(cargo))
        self.assertEqual([self.graph_step, self.k02_step] + [self.python_command(step) for step in self.python_steps],
                         [line for line in calls if line.startswith("python3 ")])

    def test_each_phase_propagates_failure_and_stops_following_phases(self):
        # The source graph probe follows core and precedes the remaining Cargo phases.
        core = ("--lib", "lang-codegen", "lang-cli", "lang-lsp", "lang-std")
        for fail in (*core, "check_lsp_source_graph", "check_ownership_k02_entries", "ownership_iteration", "numeric_literals",
                     "parser_class_family", "parser_prefix_truncation_matrix",
                     "parser_long_invalid_number_boundaries", "parser_token_inventory",
                     "guide_litmus", *self.python_steps):
            with self.subTest(fail=fail):
                status, calls = self.invoke(fail)
                self.assertEqual(37, status)
                if fail == "check_lsp_source_graph":
                    self.assertEqual(self.graph_step, calls[-1])
                if fail == "lang-cli":
                    self.assertEqual([
                        "cargo test --locked -p lang-frontend --lib",
                        "cargo test --locked -p lang-codegen --features loan-observation-test-support",
                        "cargo test --locked -p lang-cli --no-fail-fast",
                    ], calls)
                count = self.python_steps.index(fail) + 1 if fail in self.python_steps else 0
                prefix = [] if fail in core else [self.graph_step]
                if prefix and fail != "check_lsp_source_graph":
                    prefix.append(self.k02_step)
                if fail == "check_ownership_k02_entries":
                    self.assertEqual(self.k02_step, calls[-1])
                self.assertEqual(prefix + [self.python_command(step) for step in self.python_steps[:count]],
                                 [line for line in calls if line.startswith("python3 ")])



class StaticStageSelectionContracts(unittest.TestCase):
    def test_review_regressions_are_selected_exactly_once(self):
        stage = (ROOT / "scripts/check_stage_integration.sh").read_text()
        targets = re.findall(r"--test ([a-z0-9_]+)", stage)
        for target in ("lambda_completion", "ownership_receiver_backedge",
                       "legacy_receiver_admission", "parser_super_recovery",
                       "parser_statement_separators", "parser_interface_delegation"):
            with self.subTest(target=target):
                self.assertEqual(1, targets.count(target))
                self.assertTrue((ROOT / "crates/lang-frontend/tests" / f"{target}.rs").is_file())

    def test_callable_escape_and_temporary_field_targets_present_exactly_once(self):
        # Static selection contract only: no cargo, shell stubs or fault execution.
        stage = (ROOT / "scripts/check_stage_integration.sh").read_text()
        targets = re.findall(r"--test ([a-z0-9_]+)", stage)
        for target in (
            "ownership_captured_body_escape",
            "ownership_construction_extracted_escape",
            "ownership_elvis_left_escape",
            "ownership_escape_combination",
            "ownership_extracted_callable_escape",
            "ownership_extracted_value_escape",
            "ownership_field_elvis_escape",
            "ownership_field_extracted_escape",
            "ownership_map_store_escape",
            "ownership_mutable_extracted_escape",
            "ownership_mutable_nullable_alias_escape",
            "ownership_nullable_alias_escape",
            "ownership_nested_elvis_escape",
            "ownership_nested_extracted_escape",
            "ownership_temporary_field_consumption",
        ):
            with self.subTest(target=target):
                self.assertEqual(1, targets.count(target))
                self.assertTrue((ROOT / "crates/lang-frontend/tests" / f"{target}.rs").is_file())

    def test_shared_ownership_targets_present_exactly_once(self):
        # Pure inspection: do not invoke the shell stub or its failure controls.
        stage = (ROOT / "scripts/check_stage_integration.sh").read_text()
        targets = re.findall(r"--test ([a-z0-9_]+)", stage)
        for target in ("ownership_constants", "ownership_structural", "ownership_nullable_when", "map_closure_lifetime_matrix"):
            with self.subTest(target=target):
                self.assertEqual(1, targets.count(target))


if __name__ == "__main__":
    unittest.main()
