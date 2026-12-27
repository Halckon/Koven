"""CI event/path policy must never turn an unexecuted required gate green."""

import importlib.util
import re
import shlex
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from check_docs import DocsChecker  # noqa: E402
from check_preview_install import dual_build_args  # noqa: E402

SPEC = importlib.util.spec_from_file_location(
    "check_ci_results", Path(__file__).resolve().parents[1] / "check_ci_results.py"
)
CI = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CI)


PREVIEW_JOBS = ('preview-macos-produce', 'preview-linux-produce',
                'preview-macos-consume', 'preview-linux-consume')
TEST_JOBS = ('test', 'test-d10', 'test-e2', 'test-net-scope', 'test-macos-d10-e2')
DYNAMIC_OS = 'os: ${{ fromJSON(needs.changes.outputs.macos == \'true\' && \'["ubuntu-26.04","macos-15"]\' || \'["ubuntu-26.04"]\') }}'


def needs(docs_changed="false", rust_changed="false", editors_changed="false",
          preview_changed="false", macos="true", **results):
    jobs = {name: {"result": results.get(name, "skipped")}
            for name in ("docs", "editors", "fmt", "clippy", *TEST_JOBS)}
    if jobs["test-macos-d10-e2"]["result"] == "success":
        jobs["test-macos-d10-e2"]["outputs"] = dict(d10="success", e2="success")
    jobs["dependencies"] = {"result": results.get("dependencies", "success")}
    jobs["rust-size"] = {"result": results.get("rust-size", "success")}
    jobs.update({name: {"result": results.get(name, "skipped")} for name in PREVIEW_JOBS})
    jobs["changes"] = {"result": results.get("changes", "success"),
                       "outputs": {"docs": docs_changed, "rust": rust_changed,
                                   "editors": editors_changed, "preview": preview_changed,
                                   "macos": macos, "host_policy_version": "3"}}
    return jobs


def stage_target_occurrences(stage, target):
    """Preserve each exact --test token, including repeats on the same command."""
    commands = stage.replace("\\\n", " ").splitlines()
    pattern = rf"(?:^|\s)--test\s+{re.escape(target)}(?=\s|$)"
    return [line for line in commands if line.startswith("run cargo test ")
            for _ in re.findall(pattern, line)]


def stage_command_is_unfiltered(command):
    """Accept the bounded stage argv only; Cargo positional filters also filter tests."""
    tokens = shlex.split(command)
    if tokens[:3] != ["run", "cargo", "test"]:
        return False
    cursor = 3
    while cursor < len(tokens):
        if tokens[cursor] in ("--locked", "--no-fail-fast"):
            cursor += 1
        elif (tokens[cursor] in ("-p", "--test") and cursor + 1 < len(tokens)
              and not tokens[cursor + 1].startswith("-")):
            cursor += 2
        else:
            return False
    return True


class CheckCiResultsTests(unittest.TestCase):
    def test_signature_storage_regressions_run_unfiltered_in_stage_batch(self):
        root = Path(__file__).resolve().parents[2]
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        target = "multifile_type_signatures"
        selected = stage_target_occurrences(stage, target)
        self.assertEqual(1, len(selected), f"{target} must execute exactly once")
        self.assertTrue(selected[0].startswith(
            "run cargo test --locked -p lang-frontend --no-fail-fast "))
        self.assertTrue(stage_command_is_unfiltered(selected[0]),
                        "signature regressions must execute, not only compile or filter")
        source = (root / f"crates/lang-frontend/tests/{target}.rs").read_text()
        self.assertIn('mod container_storage;', source)
        self.assertTrue((root / "crates/lang-frontend/tests" / target /
                         "container_storage.rs").is_file())

    def test_builtin_result_regressions_run_once_in_existing_frontend_batch(self):
        root = Path(__file__).resolve().parents[2]
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        selected = stage_target_occurrences(stage, "builtin_result")
        self.assertEqual(1, len(selected), "Result diagnostics and error exits must execute exactly once")
        self.assertTrue(stage_command_is_unfiltered(selected[0]),
                        "both propagation regressions must run without a libtest filter")

    def test_mutable_list_contracts_run_unfiltered_in_existing_stage_batch(self):
        root = Path(__file__).resolve().parents[2]
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        for target in ("type_containers", "ownership_containers"):
            selected = stage_target_occurrences(stage, target)
            self.assertEqual(1, len(selected), f"{target} must execute exactly once")
            self.assertTrue(selected[0].startswith(
                "run cargo test --locked -p lang-frontend --no-fail-fast "))
            self.assertTrue(stage_command_is_unfiltered(selected[0]),
                            "all retained and migrated container contracts must run")
            self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())

    def test_unit_migration_routes_and_exact_regressions_run_on_both_hosts(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / ".github/workflows/ci.yml").read_text()
        job = re.split(r"^  [a-z][a-z-]+:\s*$",
                       workflow.split("  test:\n", 1)[1], maxsplit=1, flags=re.M)[0]
        self.assertIn(DYNAMIC_OS, job)
        self.assertEqual(1, job.count("run: bash scripts/check_integration.sh\n"))
        composition = (root / "scripts/check_integration.sh").read_text()
        self.assertEqual(1, composition.count("bash scripts/check_core.sh\n"))
        self.assertEqual(1, composition.count("bash scripts/check_stage_integration.sh\n"))
        core = (root / "scripts/check_core.sh").read_text()
        self.assertEqual([
            "cargo test --locked -p lang-frontend --lib",
            "cargo test --locked -p lang-codegen --features loan-observation-test-support",
            "cargo test --locked -p lang-cli --no-fail-fast",
            "cargo test --locked -p lang-lsp",
            "cargo test --locked -p lang-std",
        ], [line for line in core.splitlines() if line.startswith("cargo ")])
        for package in ("lang-frontend", "lang-codegen", "lang-cli"):
            manifest = (root / "crates" / package / "Cargo.toml").read_text()
            self.assertNotRegex(manifest, r"(?m)^\s*(?:autotests|autobins|test)\s*=\s*false")
            self.assertNotIn("required-features", manifest)
        for path in ("lang-frontend/src/lib.rs", "lang-codegen/src/lib.rs",
                     "lang-cli/src/main.rs", "lang-cli/tests/project_cli.rs",
                     "lang-cli/tests/project_basic_ownership_cli.rs"):
            self.assertTrue((root / "crates" / path).is_file())
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        for target in (
                "parser_file", "formatting", "unit_name_snapshot", "local_project_visibility", "compilation_unit_memory_document",
                "unit_recovery", "unit_recovery_missing_names", "unit_recovery_rejected_headers",
                "unit_recovery_this", "unit_recovery_this_context", "unit_recovery_nominal_error",
                "unit_single_source_analysis", "single_file_fact_compile_contracts"):
            self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())
            selected = stage_target_occurrences(stage, target)
            self.assertEqual(1, len(selected))
            self.assertTrue(selected[0].startswith(
                "run cargo test --locked -p lang-frontend --no-fail-fast "))
            self.assertTrue(stage_command_is_unfiltered(selected[0]))
        groups = (
            ("compilation_unit_index", (
                "poisoned_initial_package_does_not_create_path_mismatch",
                "missing_initial_header_separator_does_not_create_path_mismatch",
                "later_bad_package_does_not_hide_initial_path_mismatch",
                "malformed_package_recovery_does_not_create_a_second_package_diagnostic",
                "package_mismatch_reports_l0146_with_source_anchored_primary_spans",
            )),
            ("multifile_name_resolution", (
                "unloaded_exact_alias_and_wildcard_imports_explain_the_source_set",
                "loaded_missing_member_tail_and_unclassified_imports_keep_original_diagnostics",
                "default_package_and_real_long_package_imports_keep_declaration_targets",
                "exact_alias_same_package_and_input_permutation_publish_stable_declarations",
                "private_exact_is_l0149_and_blocks_validated_view",
                "exact_alias_conflict_is_per_namespace_and_repeated_target_is_idempotent",
                "wildcard_conflict_is_lazy_and_exact_import_wins",
                "exact_member_is_l0148_while_longest_package_prefix_resolves_top_level",
            )),
        )
        expected, actual = [], []
        for target, names in groups:
            source = (root / f"crates/lang-frontend/tests/{target}.rs").read_text()
            for name in names:
                self.assertEqual(1, len(re.findall(r"(?m)^fn " + re.escape(name) + r"\(\)", source)))
                expected.append(["run", "cargo", "test", "--locked", "-p", "lang-frontend",
                                 "--no-fail-fast", "--test", target, name, "--", "--exact"])
            actual.extend(shlex.split(command) for command in stage_target_occurrences(stage, target))
        self.maxDiff = None
        self.assertEqual(expected, actual)

    def test_loan_observation_support_is_explicit_test_only_selection(self):
        root = Path(__file__).resolve().parents[2]
        feature = "loan-observation-test-support"
        frontend = tomllib.loads((root / "crates/lang-frontend/Cargo.toml").read_text())
        codegen = tomllib.loads((root / "crates/lang-codegen/Cargo.toml").read_text())
        for manifest in (frontend, codegen):
            self.assertEqual([], manifest["features"].get("default", []))
            self.assertNotIn("lang-frontend", manifest.get("dev-dependencies", {}))
        self.assertEqual([], frontend["features"][feature])
        self.assertEqual(["lang-frontend/" + feature], codegen["features"][feature])
        self.assertEqual({"workspace": True}, codegen["dependencies"]["lang-frontend"])
        core = (root / "scripts/check_core.sh").read_text()
        self.assertEqual(["cargo test --locked -p lang-codegen --features " + feature],
                         [line for line in core.splitlines() if "--features" in line])
        producer = (root / "scripts/package_preview.py").read_text()
        self.assertIn("build_args = consumer.dual_build_args(target)", producer)
        build = dual_build_args("aarch64-apple-darwin")
        self.assertEqual(["cargo", "build", "--locked", "--release", "-p", "lang-cli"], build[:6])
        self.assertNotIn("--features", build)
        self.assertNotIn("--all-features", build)

    def test_single_unit_cli_contracts_are_present_in_unfiltered_cli_matrix(self):
        root = Path(__file__).resolve().parents[2]
        # The main unit-migration route test above verifies both hosts and the
        # unique unfiltered core lang-cli invocation. Do not duplicate it in stage.
        manifest = (root / "crates/lang-cli/Cargo.toml").read_text()
        self.assertNotRegex(manifest, r"(?m)^\s*(?:autotests|test)\s*=\s*false")
        self.assertNotIn("required-features", manifest)
        groups = (
            ("tests/single_unit_cli.rs", "", (
                "single_source_roots_follow_logical_components_and_explicit_identity",
                "single_source_symlinks_keep_logical_package_and_physical_root_identity",
                "single_header_failures_preserve_complete_diagnostics_before_root_setup",
                "single_missing_explicit_root_is_an_operational_error_after_logical_validation",
                "single_source_root_options_keep_usage_and_program_argument_boundaries",
                "single_imports_use_only_the_selected_file_and_authorized_standard_sources",
            )),
            ("tests/single_file_analysis_cli.rs", "", (
                "single_file_unit_diagnostics_preserve_complete_output_and_precede_entry_and_codegen",
                "bodyless_build_preserves_complete_single_and_project_failures",
            )),
            ("src/unit_build/tests.rs", "", (
                "unit_single_entry_uses_original_user_source_after_standard_sorting",
            )),
        )
        self.assertIn("#[cfg(test)]\nmod tests;",
                      (root / "crates/lang-cli/src/unit_build.rs").read_text())
        for path, indent, names in groups:
            source = (root / "crates/lang-cli" / path).read_text()
            for name in names:
                with self.subTest(path=path, name=name):
                    definitions = list(re.finditer(
                        r"(?m)^" + indent + "fn " + re.escape(name) + r"\(\)", source))
                    self.assertEqual(1, len(definitions), name)
                    # Lock the complete preamble after the preceding item, not just
                    # the nearest attribute: ignore may precede test or a blank line.
                    attributes = []
                    for line in reversed(source[:definitions[0].start()].splitlines()):
                        stripped = line.strip()
                        if not stripped or stripped.startswith("//"):
                            continue
                        if (line == indent + "}" or
                                (line.startswith(indent + "const ") and line.endswith(";"))):
                            break
                        attributes.insert(0, stripped)
                    expected = ["#[test]"]
                    if name == "single_source_symlinks_keep_logical_package_and_physical_root_identity":
                        expected.insert(0, "#[cfg(unix)]")
                    self.assertEqual(expected, attributes, name)
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        self.assertEqual([], stage_target_occurrences(stage, "single_unit_cli"))

    def test_initial_package_header_index_exacts_run_once_on_both_hosts(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / ".github/workflows/ci.yml").read_text()
        job = re.split(r"^  [a-z][a-z-]+:\s*$",
                       workflow.split("  test:\n", 1)[1], maxsplit=1, flags=re.M)[0]
        self.assertIn(DYNAMIC_OS, job)
        self.assertEqual(1, job.count("run: bash scripts/check_integration.sh\n"))
        composition = (root / "scripts/check_integration.sh").read_text()
        self.assertEqual(1, composition.count("bash scripts/check_stage_integration.sh\n"))
        names = (
            "poisoned_initial_package_does_not_create_path_mismatch",
            "missing_initial_header_separator_does_not_create_path_mismatch",
            "later_bad_package_does_not_hide_initial_path_mismatch",
            "malformed_package_recovery_does_not_create_a_second_package_diagnostic",
            "package_mismatch_reports_l0146_with_source_anchored_primary_spans",
        )
        source = (root / "crates/lang-frontend/tests/compilation_unit_index.rs").read_text()
        for name in names:
            self.assertEqual(1, len(re.findall(r"(?m)^fn " + re.escape(name) + r"\(\)", source)))
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        selected = stage_target_occurrences(stage, "compilation_unit_index")
        expected = [
            ["run", "cargo", "test", "--locked", "-p", "lang-frontend", "--no-fail-fast",
             "--test", "compilation_unit_index", name, "--", "--exact"]
            for name in names
        ]
        self.maxDiff = None
        self.assertEqual(expected, [shlex.split(command) for command in selected])

    def test_spec0331_rebuilt_closure_targets_run_once_on_both_hosts(self):
        root = Path(__file__).resolve().parents[2]
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        for target in ("unit_closure_assignment_recovery", "closure_assignment_safety_rebuild"):
            selected = stage_target_occurrences(stage, target)
            self.assertEqual(1, len(selected), f"{target} must execute exactly once")
            self.assertTrue(stage_command_is_unfiltered(selected[0]))
            self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())
        composition = (root / "scripts/check_integration.sh").read_text()
        self.assertEqual(1, composition.count("bash scripts/check_stage_integration.sh\n"))
        workflow = (root / ".github/workflows/ci.yml").read_text()
        job = workflow.split("  test:\n", 1)[1].split("  ci-passed:\n", 1)[0]
        self.assertIn(DYNAMIC_OS, job)
        self.assertIn("run: bash scripts/check_integration.sh", job)

    def test_final_type_admission_runs_once_without_filters_on_both_hosts(self):
        root = Path(__file__).resolve().parents[2]
        target = "final_type_admission"
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        selected = stage_target_occurrences(stage, target)
        self.assertEqual(1, len(selected))
        self.assertTrue(selected[0].startswith(
            "run cargo test --locked -p lang-frontend --no-fail-fast "))
        self.assertTrue(stage_command_is_unfiltered(selected[0]))
        self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())
        composition = (root / "scripts/check_integration.sh").read_text()
        self.assertEqual(1, composition.count("bash scripts/check_stage_integration.sh\n"))
        workflow = (root / ".github/workflows/ci.yml").read_text()
        job = workflow.split("  test:\n", 1)[1].split("  ci-passed:\n", 1)[0]
        self.assertIn(DYNAMIC_OS, job)
        self.assertIn("run: bash scripts/check_integration.sh", job)

    def test_enum_case_borrow_categories_runs_once_without_filters_on_both_hosts(self):
        root = Path(__file__).resolve().parents[2]
        target = "enum_case_borrow_categories"
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        selected = stage_target_occurrences(stage, target)
        self.assertEqual(1, len(selected))
        self.assertTrue(selected[0].startswith(
            "run cargo test --locked -p lang-frontend --no-fail-fast "))
        self.assertTrue(stage_command_is_unfiltered(selected[0]))
        self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())
        composition = (root / "scripts/check_integration.sh").read_text()
        self.assertEqual(1, composition.count("bash scripts/check_stage_integration.sh\n"))
        workflow = (root / ".github/workflows/ci.yml").read_text()
        job = workflow.split("  test:\n", 1)[1].split("  ci-passed:\n", 1)[0]
        self.assertIn(DYNAMIC_OS, job)
        self.assertIn("run: bash scripts/check_integration.sh", job)

    def test_spec_0288_frontend_targets_are_selected_once_without_filters(self):
        # PR #69 changed these top-level integration targets. Keep every contract
        # in the bounded matrix; range coverage does not authorize Guide enablement.
        targets = (
            "diagnostic_model",
            "ownership_borrow_continuation", "ownership_borrow_last_use",
            "ownership_borrow_origins", "ownership_borrow_result",
            "ownership_field_replace", "ownership_map", "ownership_map_require",
            "ownership_map_with", "ownership_range_carrier",
            "ownership_range_construction", "ownership_range_producer",
            "ownership_range_receiver", "parser_borrow_result",
            "parser_declaration", "parser_implicit_unit", "parser_n1a_frontier",
            "type_borrow_result", "type_declaration_frontier", "type_iteration",
            "type_map", "type_range_carrier", "type_range_construction",
            "type_range_extension", "type_range_source_authority",
        )
        root = Path(__file__).resolve().parents[2]
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        for target in targets:
            with self.subTest(target=target):
                selected = stage_target_occurrences(stage, target)
                self.assertEqual(1, len(selected), f"{target} must execute exactly once")
                self.assertTrue(selected[0].startswith(
                    "run cargo test --locked -p lang-frontend --no-fail-fast "))
                self.assertTrue(stage_command_is_unfiltered(selected[0]),
                                "contract targets must not be filtered")
                self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())

    def test_nested_borrow_argument_contract_runs_once_without_filters_on_both_hosts(self):
        root = Path(__file__).resolve().parents[2]
        target = "ownership_nested_borrow_arguments"
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        selected = stage_target_occurrences(stage, target)
        self.assertEqual(1, len(selected), f"{target} must execute exactly once")
        self.assertTrue(selected[0].startswith(
            "run cargo test --locked -p lang-frontend --no-fail-fast "))
        self.assertTrue(stage_command_is_unfiltered(selected[0]),
                        "the entire nested Borrow argument contract must execute")
        self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())
        composition = (root / "scripts/check_integration.sh").read_text()
        self.assertEqual(1, composition.count("bash scripts/check_stage_integration.sh\n"))
        workflow = (root / ".github/workflows/ci.yml").read_text()
        job = workflow.split("  test:\n", 1)[1].split("  ci-passed:\n", 1)[0]
        self.assertIn(DYNAMIC_OS, job)
        self.assertIn("run: bash scripts/check_integration.sh", job)

    def test_direct_call_loan_end_slice_runs_once_unfiltered_on_both_hosts(self):
        root = Path(__file__).resolve().parents[2]
        target = "unit_direct_call_loan_ends"
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        selected = stage_target_occurrences(stage, target)
        self.assertEqual(1, len(selected))
        self.assertTrue(selected[0].startswith(
            "run cargo test --locked -p lang-frontend --no-fail-fast "))
        self.assertTrue(stage_command_is_unfiltered(selected[0]))
        self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())
        composition = (root / "scripts/check_integration.sh").read_text()
        self.assertEqual(1, composition.count("bash scripts/check_stage_integration.sh\n"))
        workflow = (root / ".github/workflows/ci.yml").read_text()
        job = workflow.split("  test:\n", 1)[1].split("  ci-passed:\n", 1)[0]
        self.assertIn(DYNAMIC_OS, job)
        self.assertIn("run: bash scripts/check_integration.sh", job)

    def test_lexical_alignment_targets_are_selected_once_without_filters(self):
        # The repaired parser matrices must execute on both CI hosts.
        root = Path(__file__).resolve().parents[2]
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        for target in ("parser_long_invalid_number_boundaries", "parser_token_inventory"):
            with self.subTest(target=target):
                selected = stage_target_occurrences(stage, target)
                self.assertEqual(1, len(selected))
                self.assertTrue(stage_command_is_unfiltered(selected[0]), "contract targets must not be filtered")

    def test_lexical_alignment_guard_rejects_cargo_positional_and_libtest_filters(self):
        command = "run cargo test --locked -p lang-frontend --no-fail-fast --test parser_token_inventory"
        for suffix in (" inventory_is_unique_and_covers_every_public_lexical_family", " -- inventory_is_unique"):
            with self.subTest(suffix=suffix):
                self.assertFalse(stage_command_is_unfiltered(command + suffix))

    def test_reuse_cannot_bypass_independent_verification_or_current_docs(self):
        jobs = needs("true", "true", "true", "true", docs="success")
        jobs["changes"]["outputs"].update(reuse="true", reuse_run="10", fingerprint="a" * 64)
        self.assertTrue(CI.check_results(jobs, "pull_request", "refs/pull/1/merge"))
        self.assertEqual([], CI.check_results(jobs, "pull_request", "refs/pull/1/merge", True))
        for name in ("docs", "rust-size", "dependencies"):
            self.assertTrue(CI.check_results({**jobs, name: {"result": "skipped"}},
                                             "pull_request", "refs/pull/1/merge", True))
        for event in ("push", "workflow_dispatch"):
            self.assertTrue(CI.check_results(jobs, event, "refs/heads/main", True))

    def test_missing_reuse_evidence_keeps_required_jobs_strict(self):
        jobs = needs("true", "true", docs="success")
        jobs["changes"]["outputs"]["reuse"] = "false"
        self.assertTrue(CI.check_results(jobs, "pull_request", "refs/pull/1/merge"))

    def test_malformed_inventory_docs_failure_blocks_verified_code_reuse(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            inventory = root / "docs/specs/inventory.md"
            inventory.parent.mkdir(parents=True)
            inventory.write_text('# Inventory\n\n```json\n{"active": []}\n```\n',
                                 encoding="utf-8")
            errors = DocsChecker(root).run()
        self.assertEqual(1, len(errors), errors)
        self.assertIn("docs/specs/inventory.md", errors[0])
        jobs = needs("true", "true", "true", "true",
                     docs="failure" if errors else "success")
        jobs["changes"]["outputs"].update(reuse="true", reuse_run="10", fingerprint="a" * 64)
        self.assertEqual(["docs: expected success, got failure"], CI.check_results(
            jobs, "pull_request", "refs/pull/1/merge", reuse_verified=True))
        jobs["docs"]["result"] = "success"
        self.assertEqual([], CI.check_results(
            jobs, "pull_request", "refs/pull/1/merge", reuse_verified=True))

    def test_main_docs_skip_needs_explicit_consistent_proof(self):
        jobs = needs("true", macos="false", docs="success")
        outputs = jobs["changes"]["outputs"]
        self.assertTrue(CI.check_results(jobs, "push", "refs/heads/main"))
        outputs["docs_only"] = "true"
        self.assertEqual([], CI.check_results(jobs, "push", "refs/heads/main"))
        for key in ("rust", "preview", "editors", "macos"):
            outputs[key] = "true"
            self.assertTrue(CI.check_results(jobs, "push", "refs/heads/main"))
            outputs[key] = "false"
        for event in ("schedule", "workflow_dispatch"):
            self.assertTrue(CI.check_results(jobs, event, "refs/heads/main"))
        jobs["docs"]["result"] = "skipped"
        self.assertTrue(CI.check_results(jobs, "push", "refs/heads/main"))

    def test_docs_only_pr_can_skip_rust(self):
        self.assertEqual([], CI.check_results(
            needs("true", "false", docs="success"), "pull_request", "refs/pull/1/merge"))

    def test_rust_pr_requires_both_matrix_jobs(self):
        jobs = needs("false", "true", docs="success", fmt="success", clippy="success",
                     **dict.fromkeys(TEST_JOBS, "success"))
        self.assertEqual([], CI.check_results(jobs, "pull_request", "refs/pull/1/merge"))
        for name in ("fmt", "clippy", *TEST_JOBS):
            for result in ("skipped", "failure", "cancelled"):
                with self.subTest(name=name, result=result):
                    altered = {**jobs, name: {"result": result}}
                    self.assertTrue(CI.check_results(altered, "pull_request", "refs/pull/1/merge"))

    def test_linux_policy_expects_only_linux_jobs_for_code_pr_and_main(self):
        for event, ref in (("pull_request", "refs/pull/1/merge"), ("push", "refs/heads/main")):
            jobs = needs(preview_changed="true", macos="false", docs="success", fmt="success",
                         editors="success" if event == "push" else "skipped", clippy="success",
                         **dict.fromkeys(("test", "test-d10", "test-e2", "test-net-scope",
                                          "preview-linux-produce",
                                          "preview-linux-consume"), "success"))
            self.assertEqual([], CI.check_results(jobs, event, ref))
            for name in ("test-macos-d10-e2", "preview-macos-produce", "preview-macos-consume"):
                self.assertTrue(CI.check_results({**jobs, name: {"result": "success"}}, event, ref))
            for name in ("test", "test-d10", "test-e2", "test-net-scope", "preview-linux-produce",
                         "preview-linux-consume"):
                self.assertTrue(CI.check_results({**jobs, name: {"result": "skipped"}}, event, ref))
            jobs["changes"]["outputs"]["macos"] = "true"
            self.assertTrue(CI.check_results(jobs, event, ref))

    def test_invalid_policy_fails_even_for_docs(self):
        for key in ("macos", "host_policy_version"):
            for value in ("", None, "unknown", "1"):
                jobs = needs(docs="success")
                jobs["changes"]["outputs"][key] = value
                self.assertTrue(CI.check_results(jobs, "pull_request", "refs/pull/1/merge"))

    def test_combined_mac_job_must_prove_both_suites(self):
        jobs = needs(rust_changed="true", docs="success", fmt="success", clippy="success",
                     **dict.fromkeys(TEST_JOBS, "success"))
        for suite in ("d10", "e2"):
            for result in ("skipped", "failure", "cancelled", None):
                jobs["test-macos-d10-e2"]["outputs"][suite] = result
                self.assertTrue(CI.check_results(jobs, "pull_request", "refs/pull/1/merge"))
            jobs["test-macos-d10-e2"]["outputs"][suite] = "success"
        del jobs["test-macos-d10-e2"]["outputs"]
        self.assertTrue(CI.check_results(jobs, "pull_request", "refs/pull/1/merge"))

    def test_full_regression_disallows_linux_only_policy(self):
        for event in ("schedule", "workflow_dispatch"):
            jobs = needs(macos="false", docs="success", editors="success", fmt="success", clippy="success",
                         **dict.fromkeys(("test", "test-d10", "test-e2", "preview-linux-produce",
                                          "preview-linux-consume"), "success"))
            self.assertTrue(CI.check_results(jobs, event, "refs/heads/main"))

    def test_main_and_manual_dispatch_require_all_gates(self):
        for event, ref in (("push", "refs/heads/main"), ("schedule", "refs/heads/main"),
                           ("workflow_dispatch", "refs/heads/fix/test")):
            jobs = needs("false", "false", **dict.fromkeys(
                ("docs", "editors", "fmt", "clippy", *TEST_JOBS, *PREVIEW_JOBS), "success"))
            self.assertEqual([], CI.check_results(jobs, event, ref))
            self.assertTrue(CI.check_results(needs(), event, ref))

    def test_editor_change_requires_actual_job_on_push_and_pr(self):
        for event in ("push", "pull_request"):
            jobs = needs(editors_changed="true", editors="success",
                         docs="success" if event == "pull_request" else "skipped")
            self.assertEqual([], CI.check_results(jobs, event, "refs/heads/feature/editor"))
            for result in ("skipped", "failure", "cancelled", None):
                with self.subTest(event=event, result=result):
                    altered = {**jobs, "editors": {"result": result}}
                    self.assertTrue(CI.check_results(altered, event, "refs/heads/feature/editor"))

    def test_editor_and_rust_changes_require_both_independent_gates(self):
        jobs = needs(rust_changed="true", editors_changed="true", editors="success", docs="success",
                     fmt="success", clippy="success", **dict.fromkeys(TEST_JOBS, "success"))
        self.assertEqual([], CI.check_results(jobs, "pull_request", "refs/pull/1/merge"))
        for name in ("editors", *TEST_JOBS):
            with self.subTest(name=name):
                altered = {**jobs, name: {"result": "skipped"}}
                self.assertTrue(CI.check_results(altered, "pull_request", "refs/pull/1/merge"))

    def test_editor_filter_and_cli_are_connected_to_required_summary(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / ".github/workflows/ci.yml").read_text()
        filters = workflow.split("            editors:\n", 1)[1].split("            frontend:\n", 1)[0]
        self.assertIn("- 'editors/**'", filters)
        job = workflow.split("  editors:\n", 1)[1].split("  fmt:\n", 1)[0]
        self.assertIn("needs.changes.outputs.editors == 'true'", job)
        self.assertIn("npm ci --prefix editors/tree-sitter", job)
        self.assertIn("git diff --exit-code -- editors/tree-sitter/src", job)
        self.assertIn("npm test --prefix editors/tree-sitter", job)
        package = (root / "editors/tree-sitter/package.json").read_text()
        self.assertIn('"tree-sitter-cli": "0.26.12"', package)
        self.assertIn("tree-sitter test && python3 test/test_contract.py -v", package)

    def test_feature_push_preserves_existing_cost_policy(self):
        jobs = needs("false", "true", fmt="success")
        self.assertEqual([], CI.check_results(jobs, "push", "refs/heads/feature/test"))

    def test_failed_or_missing_change_detection_cannot_pass(self):
        for result in ("failure", "cancelled", "skipped", None):
            self.assertTrue(CI.check_results(needs(changes=result), "pull_request", "refs/pull/1/merge"))
        self.assertTrue(CI.check_results({}, "pull_request", "refs/pull/1/merge"))

    def test_workflow_filters_all_guide_litmus_inputs_and_gate_scripts(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / ".github/workflows/ci.yml").read_text()
        filters = workflow.split("            rust:\n", 1)[1].split("            frontend:\n", 1)[0]
        source = root / "crates/lang-frontend/tests/guide_litmus.rs"
        inputs = re.findall(r'include_str!\("([^"]+)"\)', source.read_text())
        self.assertTrue(inputs, "Litmus input discovery must not silently match zero files")
        for name in inputs:
            path = (source.parent / name).resolve().relative_to(root).as_posix()
            self.assertIn(f"- '{path}'", filters)
        for path in ("scripts/check_stage_integration.sh", "scripts/check_guide_litmus.sh",
                     "scripts/install_ci_llvm.sh", "scripts/check_ci_results.py",
                     "scripts/tests/test_check_ci_results.py", ".github/actions/setup-llvm/**"):
            self.assertIn(f"- '{path}'", filters)

    def test_workflow_preserves_both_matrices_and_required_summary(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / ".github/workflows/ci.yml").read_text()
        self.assertEqual(2, workflow.count(DYNAMIC_OS))
        self.assertEqual(2, workflow.count("os: [ubuntu-26.04]"))
        self.assertEqual(4, workflow.count("fail-fast: false"))
        for name in ("changes", "rust-size", "dependencies", "docs", "editors", "fmt", "clippy", *TEST_JOBS, *PREVIEW_JOBS):
            self.assertIn(name, workflow.split('  ci-passed:\n', 1)[1].split('    if:', 1)[0])
        self.assertIn("bash scripts/check_integration.sh", workflow)
        core = (root / "scripts/check_core.sh").read_text()
        for package in ("lang-codegen", "lang-cli", "lang-lsp", "lang-std"):
            self.assertIn(f"cargo test --locked -p {package}", core)

    def test_slow_checks_share_fast_prerequisites_and_preview_keeps_independent_consumer(self):
        workflow = (Path(__file__).resolve().parents[2] / ".github/workflows/ci.yml").read_text()
        for name in ("clippy", *TEST_JOBS, "preview-macos-produce", "preview-linux-produce"):
            header = workflow.split(f"\n  {name}:\n", 1)[1].split("    steps:", 1)[0]
            needs = re.search(r"(?m)^    needs: \[(.*)\]$", header)
            self.assertIsNotNone(needs)
            self.assertEqual({"changes", "docs", "fmt"}, set(needs[1].split(", ")))
            self.assertIn("github.event_name == 'pull_request'", header)
        for host in ("macos", "linux"):
            consumer = workflow.split(f"\n  preview-{host}-consume:\n", 1)[1]
            self.assertIn(f"\n    needs: preview-{host}-produce\n", consumer.split("    steps:", 1)[0])

    def test_ownership_iteration_runs_unfiltered_in_existing_test_matrix(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / ".github/workflows/ci.yml").read_text()
        job = workflow.split("  test:\n", 1)[1].split("  ci-passed:\n", 1)[0]
        self.assertIn(DYNAMIC_OS, job)
        self.assertIn("run: bash scripts/check_integration.sh", job)
        composition = (root / "scripts/check_integration.sh").read_text()
        self.assertEqual(1, composition.count(
            "cargo test --locked -p lang-frontend --test ownership_iteration\n"))
        self.assertEqual(1, composition.count(
            "cargo test --locked -p lang-frontend --test unit_iteration_nested_capture_scope\n"))
        self.assertEqual(1, composition.count(
            "cargo test --locked -p lang-frontend --test unit_iteration_sources\n"))
        self.assertEqual(1, composition.count(
            "cargo test --locked -p lang-frontend --test unit_map_iteration_sources\n"))
        self.assertTrue((root / "crates/lang-frontend/tests/unit_map_iteration_sources.rs").is_file())

    def test_ownership_iteration_does_not_expand_frontend_to_all_integrations(self):
        root = Path(__file__).resolve().parents[2]
        for path in ("check_core.sh", "check_integration.sh", "check_stage_integration.sh"):
            commands = (root / "scripts" / path).read_text()
            self.assertNotIn("--workspace", commands)
            self.assertNotIn("-p lang-frontend --tests", commands)

    def test_owned_unit_view_contracts_run_in_stage_integration(self):
        root = Path(__file__).resolve().parents[2]
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        commands = stage.replace("\\\n", " ").splitlines()
        for target in ("owned_compilation_unit_view", "owned_unit_view_compile_contracts"):
            selected = [line for line in commands if f"--test {target}" in line]
            self.assertEqual(1, len(selected), f"{target} must execute exactly once")
            self.assertTrue(selected[0].startswith(
                "run cargo test --locked -p lang-frontend --no-fail-fast "))
            self.assertNotIn(" -- ", selected[0], "contract targets must not be filtered")
            self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())

    def test_const_owned_unit_contracts_run_in_stage_integration(self):
        root = Path(__file__).resolve().parents[2]
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        for target in ("const_owned_compilation_unit_view", "const_owned_unit_view_compile_contracts",
                       "multifile_constant_ownership"):
            selected = stage_target_occurrences(stage, target)
            self.assertEqual(1, len(selected), f"{target} must execute exactly once")
            self.assertTrue(selected[0].startswith(
                "run cargo test --locked -p lang-frontend --no-fail-fast "))
            self.assertNotIn(" -- ", selected[0], "contract targets must not be filtered")
            self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())

    def test_stage_target_count_detects_same_command_duplicates_and_exact_tokens(self):
        target = "const_owned_compilation_unit_view"
        command = f"run cargo test --locked -p lang-frontend --no-fail-fast --test {target}"
        self.assertEqual(1, len(stage_target_occurrences(command, target)))
        self.assertEqual(2, len(stage_target_occurrences(
            f"{command} --test {target}", target)))
        self.assertEqual(2, len(stage_target_occurrences(f"{command}\n{command}", target)))
        self.assertEqual([], stage_target_occurrences(f"{command}_extra", target))
        self.assertEqual([], stage_target_occurrences(f"# {command}", target))
        self.assertEqual([], stage_target_occurrences("run cargo test --locked", target))

    def test_unit_name_snapshot_contracts_run_in_stage_integration(self):
        root = Path(__file__).resolve().parents[2]
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        commands = stage.replace("\\\n", " ").splitlines()
        for target in ("unit_name_snapshot", "unit_name_snapshot_compile_contracts"):
            selected = [line for line in commands
                        if re.search(rf"--test {target}(?:\s|$)", line)]
            self.assertEqual(1, len(selected), f"{target} must execute exactly once")
            self.assertTrue(selected[0].startswith(
                "run cargo test --locked -p lang-frontend --no-fail-fast "))
            self.assertNotIn(" -- ", selected[0], "contract targets must not be filtered")
            self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())

    def test_basic_unit_ownership_contracts_run_in_stage_integration(self):
        root = Path(__file__).resolve().parents[2]
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        commands = stage.replace("\\\n", " ").splitlines()
        for target in ("basic_unit_ownership", "basic_unit_ownership_compile_contracts"):
            selected = [line for line in commands
                        if re.search(rf"--test {target}(?:\s|$)", line)]
            self.assertEqual(1, len(selected), f"{target} must execute exactly once")
            self.assertTrue(selected[0].startswith(
                "run cargo test --locked -p lang-frontend --no-fail-fast "))
            self.assertNotIn(" -- ", selected[0], "contract targets must not be filtered")
            self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())

    def test_unit_single_source_contracts_replace_retired_analysis_facade(self):
        root = Path(__file__).resolve().parents[2]
        stage = (root / "scripts/check_stage_integration.sh").read_text()
        for target in ("unit_single_source_analysis", "single_file_fact_compile_contracts"):
            selected = stage_target_occurrences(stage, target)
            self.assertEqual(1, len(selected), f"{target} must execute exactly once")
            self.assertTrue(selected[0].startswith(
                "run cargo test --locked -p lang-frontend --no-fail-fast "))
            self.assertTrue(stage_command_is_unfiltered(selected[0]))
            self.assertTrue((root / f"crates/lang-frontend/tests/{target}.rs").is_file())
        for target in ("single_file_analysis", "single_file_analysis_compile_contracts"):
            self.assertEqual([], stage_target_occurrences(stage, target))
            self.assertFalse((root / f"crates/lang-frontend/tests/{target}.rs").exists())
        analysis = root / "crates/lang-frontend/src/analysis"
        self.assertFalse((analysis / "single_file.rs").exists())
        module = (analysis / "mod.rs").read_text()
        for retired in ("mod single_file;", "analyze_single_file", "SingleFileAnalysis",
                        "SingleFileAnalysisError", "SingleFileStage", "SingleFileTypedView"):
            self.assertNotIn(retired, module)

    def test_rust_size_guard_is_always_required(self):
        for event, ref in (("pull_request", "refs/pull/1/merge"),
                           ("push", "refs/heads/feature/test"),
                           ("push", "refs/heads/main"),
                           ("workflow_dispatch", "refs/heads/fix/test")):
            for result in ("skipped", "failure", "cancelled", None):
                jobs = needs("true", "true", docs="success", fmt="success",
                             clippy="success", **dict.fromkeys(TEST_JOBS, "success"), **{"rust-size": result})
                with self.subTest(event=event, ref=ref, result=result):
                    self.assertTrue(CI.check_results(jobs, event, ref))

    def test_workflow_runs_size_guard_without_path_filter(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / ".github/workflows/ci.yml").read_text()
        job = workflow.split("  rust-size:\n", 1)[1].split("  docs:\n", 1)[0]
        self.assertNotIn("    if:", job)
        self.assertIn("fetch-depth: 0", job)
        self.assertIn("github.event.pull_request.head.sha || github.sha", job)
        self.assertIn("github.event.pull_request.base.sha", job)
        self.assertIn("github.event.before", job)
        self.assertIn('python3 scripts/check_rust_sizes.py --base "$base"', job)
        self.assertIn("-p test_check_rust_sizes.py", job)

    def test_invalid_or_missing_filter_outputs_cannot_pass(self):
        for value in ("", "unknown", None):
            self.assertTrue(CI.check_results(needs(rust_changed=value), "pull_request", "refs/pull/1/merge"))

    def test_candidate_requires_each_host_producer_and_independent_consumer(self):
        jobs = needs(preview_changed='true', docs='success', fmt='success', clippy='success',
                     **dict.fromkeys(TEST_JOBS, 'success'),
                     **dict.fromkeys(PREVIEW_JOBS, 'success'))
        self.assertEqual([], CI.check_results(jobs, 'pull_request', 'refs/pull/1/merge'))
        for name in PREVIEW_JOBS:
            for result in ('failure', 'cancelled', 'skipped', None):
                with self.subTest(name=name, result=result):
                    self.assertTrue(CI.check_results({**jobs, name: {'result': result}},
                                                     'pull_request', 'refs/pull/1/merge'))
        for name in TEST_JOBS:
            with self.subTest(test_job=name):
                self.assertTrue(CI.check_results({**jobs, name: {'result': 'skipped'}},
                                                 'pull_request', 'refs/pull/1/merge'))

    def test_candidate_skip_is_only_accepted_for_exempt_changes_or_feature_push(self):
        self.assertEqual([], CI.check_results(needs(docs='success'), 'pull_request', 'refs/pull/1/merge'))
        self.assertTrue(CI.check_results(needs(preview_changed=None), 'pull_request', 'refs/pull/1/merge'))
        self.assertEqual([], CI.check_results(needs(preview_changed='true', fmt='success'),
                                            'push', 'refs/heads/feature/preview'))

    def test_consumers_have_no_checkout_or_cargo_build_and_depend_on_matching_producer(self):
        workflow = (Path(__file__).resolve().parents[2] / '.github/workflows/ci.yml').read_text()
        self.assertIn("- 'scripts/check_preview_lifecycle.py'", workflow.split('            preview:\n')[1])
        for host in ('macos', 'linux'):
            name = f'preview-{host}-consume'
            producer = workflow.split(f'  preview-{host}-produce:\n')[1].split(f'  {name}:\n')[0]
            self.assertIn('cp scripts/check_preview_lifecycle.py "$RUNNER_TEMP/preview-producer/"', producer)
            self.assertIn('preview-producer/check_preview_lifecycle.py', producer)
            job = re.split(r'^  [a-z][a-z-]+:\s*$', workflow.split(f'  {name}:\n', 1)[1], maxsplit=1, flags=re.M)[0]
            self.assertIn(f'needs: preview-{host}-produce', job)
            self.assertNotIn('actions/checkout', job)
            self.assertNotIn('cargo ', job)
            self.assertIn('actions/download-artifact', job)
            self.assertIn('--prepare-dependencies', job)
            python = '/usr/bin/python3' if host == 'linux' else 'python3'
            invocation = f'{python} "$RUNNER_TEMP/preview-download/check_preview_lifecycle.py"'
            self.assertLess(job.index('--prepare-dependencies'), job.index(invocation))
            lifecycle = job.split(invocation)[1].split('- name: Preserve installation')[0]
            for argument in ('--archive "$RUNNER_TEMP/preview-download/"*.tar.gz',
                             '--sha256 "$RUNNER_TEMP/preview-download/"*.sha256',
                             '--evidence "$RUNNER_TEMP/preview-consumer-evidence"'):
                self.assertIn(argument, lifecycle)

    def test_linux_preview_uses_system_python_without_loader_environment_injection(self):
        # Both release inspection and downstream CLI commands need the ordinary loader.
        workflow = (Path(__file__).resolve().parents[2] / '.github/workflows/ci.yml').read_text()
        for role in ('produce', 'consume'):
            job = re.split(r'^  [a-z][a-z-]+:\s*$',
                           workflow.split(f'  preview-linux-{role}:\n', 1)[1],
                           maxsplit=1, flags=re.M)[0]
            self.assertNotIn('actions/setup-python', job)
            self.assertIn('/usr/bin/python3 -c', job)
            self.assertIn('sys.version_info[:2] == (3, 12)', job)
            entry = ('/usr/bin/python3 scripts/package_preview.py' if role == 'produce'
                     else '/usr/bin/python3 "$RUNNER_TEMP/preview-download/check_preview_install.py"')
            self.assertIn(entry, job)
            self.assertNotIn('LD_LIBRARY_PATH:', job)

    def test_partial_retry_downloads_the_actual_producer_artifact_and_keeps_failure_reason(self):
        workflow = (Path(__file__).resolve().parents[2] / '.github/workflows/ci.yml').read_text()
        for host in ('macos', 'linux'):
            producer = re.split(r'^  [a-z][a-z-]+:\s*$',
                                workflow.split(f'  preview-{host}-produce:\n', 1)[1],
                                maxsplit=1, flags=re.M)[0]
            consumer = re.split(r'^  [a-z][a-z-]+:\s*$',
                                workflow.split(f'  preview-{host}-consume:\n', 1)[1],
                                maxsplit=1, flags=re.M)[0]
            self.assertIn('artifact-id: ${{ steps.candidate.outputs.artifact-id }}', producer)
            self.assertIn('preview-producer/producer-results.json', producer)
            self.assertIn(f'artifact-ids: ${{{{ needs.preview-{host}-produce.outputs.artifact-id }}}}', consumer)
            self.assertNotIn('github.run_attempt', consumer.split('- name: Install and run', 1)[0])
            self.assertIn('[[ "$PREVIEW_ARTIFACT_ID" =~ ^[1-9][0-9]*$ ]]', consumer)
            self.assertLess(consumer.index('Require the matching producer artifact ID'),
                            consumer.index('actions/download-artifact'))

    def test_conformance_gate_runs_and_preserves_evidence_on_both_hosts(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / '.github/workflows/ci.yml').read_text()
        docs_filters = workflow.split("            docs:\n", 1)[1].split("            rust:\n", 1)[0]
        rust_filters = workflow.split("            rust:\n", 1)[1].split("            editors:\n", 1)[0]
        self.assertIn("- 'conformance/**'", docs_filters)
        for item in ("- 'conformance/**'",
                     "- 'scripts/conformance_gate.py'",
                     "- 'scripts/conformance_matrix.sh'",
                     "- 'scripts/tests/test_conformance_gate.py'"):
            self.assertIn(item, rust_filters)
        job = re.split(r'^  [a-z][a-z-]+:\s*$', workflow.split('  test:\n', 1)[1], maxsplit=1, flags=re.M)[0]
        self.assertIn(DYNAMIC_OS, job)
        self.assertIn('python3 scripts/conformance_gate.py', job)
        self.assertIn('--baseline conformance/baseline-aef3f4f8.tsv', job)
        self.assertIn('--evidence "$RUNNER_TEMP/koven-conformance"', job)
        for artifact in ('conformance', 'native-sanitizers'):
            self.assertIn(f'name: {artifact}-' + '${{ runner.os }}-${{ github.sha }}-${{ github.run_attempt }}', job)


if __name__ == "__main__":
    unittest.main()
