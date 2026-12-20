import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import zipfile
from unittest import mock


SCRIPTS = Path(__file__).resolve().parents[1]
SCRIPT = SCRIPTS / "check_release_evidence.py"
sys.path.insert(0, str(SCRIPTS))
import check_release_evidence as release
import conformance_gate as gate
from conformance_catalogs import PROGRAM_GUIDE_CHAPTERS
from conformance_evidence import render_evidence_summary_markdown


class ReleaseEvidenceTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.repo = Path(temp.name)
        self.git("init", "-q")
        self.git("config", "user.name", "Evidence Test")
        self.git("config", "user.email", "evidence@example.invalid")
        self.git("config", "commit.gpgsign", "false")
        lock = b"fixture lock\n"
        (self.repo / "Cargo.lock").write_bytes(lock)
        self.git("add", "Cargo.lock")
        self.git("commit", "-qm", "base")
        base = self.git("rev-parse", "HEAD")
        (self.repo / "source").write_text("candidate\n")
        self.git("add", "source")
        self.git("commit", "-qm", "candidate")
        self.source = self.git("rev-parse", "HEAD")
        self.tree = self.git("rev-parse", "HEAD^{tree}")
        self.merge = self.git("commit-tree", self.tree, "-p", base, "-p", self.source, "-m", "test merge")

        self.preview = {
            "schema": "koven.preview.release-receipt.v1",
            "source_commit": self.source,
            "source_tree": self.tree,
            "lock_sha256": hashlib.sha256(lock).hexdigest(),
        }
        self.sanitizer_status = {"exit": 0, "signal": None, "timed_out": False}
        for name in ("linux", "macos", "sanitizer"):
            (self.repo / name).mkdir()
        self.write_json("preview.json", self.preview)
        self.write_json("sanitizer/compiler-sha.result.json", self.sanitizer_status)
        self.write_json("sanitizer/host.json", {"system": "Linux", "machine": "x86_64"})
        (self.repo / "sanitizer/acceptance.txt").write_bytes(b"Bounded sanitizer summary\n")
        self.set_test_commit(self.merge)

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo).decode().strip()

    def write_json(self, filename, value):
        (self.repo / filename).write_text(json.dumps(value))

    def conformance(self, lane, commit, system, machine):
        self.write_json(f"{lane}/results.json", {
            "schema": "koven.conformance-results.v1",
            "host": {"system": system, "machine": machine},
            "compiler": {"commit": commit, "sha256": hashlib.sha256(system.encode()).hexdigest()},
        })

    def set_test_commit(self, commit):
        (self.repo / "sanitizer/compiler-sha.stdout").write_text(commit + "\n")
        self.conformance("linux", commit[:8], "Linux", "x86_64")
        self.conformance("macos", commit, "Darwin", "arm64")

    def run_check(self, *options):
        return subprocess.run([
            sys.executable, str(SCRIPT), "--source-commit", self.source,
            "--preview-receipt", "preview.json", "--sanitizer-evidence", "sanitizer",
            "--macos-conformance", "macos", "--linux-conformance", "linux", *options,
        ], cwd=self.repo, capture_output=True, text=True)

    def assert_rejected(self, message):
        result = self.run_check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertIn(message, result.stderr)

    def test_probe_sidecars_come_from_candidate_git_blobs_only_in_probe_mode(self):
        fixture = self.repo / "conformance/probe.ko"
        fixture.parent.mkdir()
        fixture.write_bytes(b"probe")
        std_inputs = [self.repo / source for source in release.STANDARD_INPUT_SOURCES]
        for path in std_inputs:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(path.name.encode())
        self.git("add", "conformance", "crates")
        self.git("commit", "-qm", "record probe inputs")
        tree = self.git("rev-parse", "HEAD^{tree}")
        for path in std_inputs:
            path.write_bytes(b"different worktree bytes")

        def git(*args):
            return subprocess.check_output(["git", *args], cwd=self.repo)

        with mock.patch.object(release, "git", side_effect=git):
            for probe_mode in (True, False):
                with self.subTest(probe_mode=probe_mode), tempfile.TemporaryDirectory() as temporary:
                    unpacked = Path(temporary)
                    corpus = release.materialize_candidate_corpus(tree, unpacked, include_probe_inputs=probe_mode)
                    self.assertEqual((corpus / "probe.ko").read_bytes(), b"probe")
                    for path in std_inputs:
                        materialized = unpacked / path.relative_to(self.repo)
                        if probe_mode:
                            self.assertEqual(materialized.read_bytes(), path.name.encode())
                        else:
                            self.assertFalse(materialized.exists())

    def test_valid_merge_and_identical_source(self):
        for commit in (self.merge, self.source):
            with self.subTest(commit=commit):
                self.set_test_commit(commit)
                result = self.run_check()
                self.assertEqual(result.returncode, 0, result.stderr)
                receipt = json.loads(result.stdout)
                self.assertEqual(receipt["source_commit"], self.source)
                self.assertEqual(receipt["test_commit"], commit)
                self.assertEqual(receipt["source_tree"], self.tree)
                self.assertEqual(receipt["sanitizer_sha256"]["acceptance.txt"],
                                 hashlib.sha256(b"Bounded sanitizer summary\n").hexdigest())

    def test_same_candidate_merge_with_different_tree_is_rejected(self):
        base = self.git("rev-parse", "HEAD^")
        base_tree = self.git("rev-parse", "HEAD^^{tree}")
        different_tree = self.git("commit-tree", base_tree, "-p", base, "-p", self.source, "-m", "changed")
        self.set_test_commit(different_tree)
        self.assert_rejected("test checkout tree differs")

    def test_unrelated_commit_with_same_tree_is_rejected(self):
        unrelated = self.git("commit-tree", self.tree, "-m", "unrelated checkout")
        self.set_test_commit(unrelated)
        self.assert_rejected("not the candidate or its test merge")

    def test_mismatched_conformance_identity_or_host_is_rejected(self):
        self.conformance("linux", self.source, "Linux", "x86_64")
        self.assert_rejected("Linux conformance checkout differs")
        self.conformance("linux", self.merge, "Darwin", "arm64")
        self.assert_rejected("Linux conformance host differs")

    def test_forged_preview_lock_is_rejected(self):
        self.preview["lock_sha256"] = "f" * 64
        self.write_json("preview.json", self.preview)
        self.assert_rejected("preview lock does not match")

    def test_capability_mode_reads_candidate_tree_instead_of_working_corpus(self):
        corpus = self.repo / "conformance"
        corpus.mkdir()
        (corpus / "expectations.json").write_text("{}")
        result = self.run_check("--require-v1-capabilities")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertTrue(result.stderr.startswith("release capability evidence:"), result.stderr)
        self.assertIn("candidate Git tree has no conformance files", result.stderr)

    def test_capability_mode_accepts_different_spellings_of_the_bound_checkout(self):
        self.candidate_with_evidence()
        linux = json.loads((self.repo / "linux/results.json").read_bytes())
        for abbreviation in (self.source[:8], self.source[:12]):
            with self.subTest(abbreviation=abbreviation):
                linux["compiler"]["commit"] = abbreviation
                self.write_json("linux/results.json", linux)
                (self.repo / "linux/SUMMARY.md").write_text(render_evidence_summary_markdown(linux), encoding="utf-8")
                result = self.run_check("--require-v1-capabilities")
                self.assertEqual(result.returncode, 0, result.stderr)
                receipt = json.loads(result.stdout)
                self.assertEqual(receipt["test_commit"], self.source)
                self.assertEqual(receipt["conformance_capabilities"]["probe_capability_passed"], 1)

        other_commit = self.git("commit-tree", self.tree, "-m", "different checkout, same tree")
        wrong_suffix = self.source[:-1] + ("0" if self.source[-1] != "0" else "1")
        for commit in (other_commit, wrong_suffix):
            with self.subTest(commit=commit):
                linux["compiler"]["commit"] = commit
                self.write_json("linux/results.json", linux)
                result = self.run_check("--require-v1-capabilities")
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertEqual(result.stdout, "")
                self.assertIn("Linux conformance checkout differs", result.stderr)

    def test_conformance_prefix_must_resolve_uniquely_to_the_bound_checkout(self):
        abbreviation = self.merge[:8]
        self.conformance("linux", abbreviation, "Linux", "x86_64")
        for matching in ([], [self.source], [self.merge, self.source]):
            with self.subTest(matching=matching):
                # Exercise the possible Git resolution results using IDs from this fixture's repository.
                objects = b"".join(f"{commit}\n".encode() for commit in matching)
                with mock.patch.object(release, "git", return_value=objects) as git:
                    with self.assertRaisesRegex(ValueError, "abbreviation must identify one Git object"):
                        release.conformance_identity(self.repo / "linux", "Linux conformance",
                                                     ("Linux", "x86_64"), self.merge)
                git.assert_called_once_with("rev-parse", "--disambiguate=" + abbreviation)

    def test_capability_mode_rejects_the_same_compiler_bytes_for_both_hosts(self):
        self.candidate_with_evidence()
        option = "--require-v1-capabilities"
        valid = self.run_check(option)
        self.assertEqual(valid.returncode, 0, valid.stderr)

        macos = json.loads((self.repo / "macos/results.json").read_bytes())
        linux = json.loads((self.repo / "linux/results.json").read_bytes())
        self.assertNotEqual(linux["compiler"]["sha256"], macos["compiler"]["sha256"])
        linux["compiler"]["sha256"] = macos["compiler"]["sha256"]
        self.write_json("linux/results.json", linux)
        (self.repo / "linux/SUMMARY.md").write_text(render_evidence_summary_markdown(linux), encoding="utf-8")

        rejected = self.run_check(option)
        self.assertEqual(rejected.returncode, 1, rejected.stderr)
        self.assertEqual(rejected.stdout, "")
        self.assertIn("macOS and Linux conformance record the same compiler SHA-256", rejected.stderr)

    def candidate_with_evidence(self, attributes="", program_names=("word_count",)):
        corpus = self.repo / "conformance"
        (corpus / "probes").mkdir(parents=True, exist_ok=True)
        source = b'fun main(): Unit { println("ok") }\n'
        probe = b"// $Format:%H$\n" + source
        stdout = b"ok\n"
        (corpus / "probes/p01_ok.ko").write_bytes(probe)
        for name in program_names:
            program = corpus / "programs" / name
            program.mkdir(parents=True, exist_ok=True)
            (program / "main.ko").write_bytes(source)
            (program / "expected.txt").write_bytes(stdout)
        self.write_json("conformance/expectations.json", {
            "schema": "koven.conformance-expectations.v1",
            "probes": {"p01_ok": {
                "kind": "run_ok", "stdout": stdout.decode(), "source_sha256": hashlib.sha256(probe).hexdigest(),
            }},
            "programs": {
                name: {"kind": "run_ok", "source_sha256": hashlib.sha256(source).hexdigest(),
                       "expected_file": f"programs/{name}/expected.txt",
                       "expected_sha256": hashlib.sha256(stdout).hexdigest()}
                for name in program_names
            },
        })
        baseline = corpus / "baseline-aef3f4f8.tsv"
        baseline.write_text("p01_ok\tOK\tOK\n")
        (self.repo / ".gitattributes").write_text(attributes)
        self.git("add", ".gitattributes", "conformance")
        self.git("commit", "-qm", "public candidate corpus")
        self.source = self.git("rev-parse", "HEAD")
        self.tree = self.git("rev-parse", "HEAD^{tree}")
        self.preview.update(source_commit=self.source, source_tree=self.tree)
        self.write_json("preview.json", self.preview)
        self.set_test_commit(self.source)
        for lane, system, machine in (("macos", "Darwin", "arm64"), ("linux", "Linux", "x86_64")):
            compiler = self.repo / f"mock-kovenc-{lane}"
            compiler.write_text(f"#!/usr/bin/env python3\n# {lane}\nprint('ok')\n")
            compiler.chmod(0o700)
            host = {"system": system, "machine": machine, "platform": f"{system}-{machine}"}
            with mock.patch("conformance_runner.detect_host", return_value=host):
                gate.evaluate_suite(
                    compiler, corpus, corpus / "expectations.json", baseline_path=baseline,
                    compiler_commit=self.source, evidence_dir=self.repo / lane,
                )

    def test_candidate_uses_literal_blobs_even_with_git_export_attributes(self):
        for attributes in (
            "conformance/expectations.json export-ignore\n",
            "conformance/probes/p01_ok.ko export-subst\n",
        ):
            with self.subTest(attributes=attributes):
                self.candidate_with_evidence(attributes)
                result = self.run_check("--require-v1-capabilities")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(json.loads(result.stdout)["conformance_capabilities"], {
                    "total_probes": 1, "probe_capability_passed": 1,
                    "total_programs": 1, "program_run_passed": 1,
                })

    def test_capability_comparison_uses_the_results_bytes_bound_to_identity(self):
        from check_release_evidence import verify_v1_candidate

        self.candidate_with_evidence()
        identity = self.run_check()
        self.assertEqual(identity.returncode, 0, identity.stderr)
        receipt = json.loads(identity.stdout)
        corpus = self.repo / "conformance"
        macos, linux = self.repo / "macos", self.repo / "linux"
        self.assertEqual(verify_v1_candidate(receipt, corpus, macos, linux)["probe_capability_passed"], 1)

        results = json.loads((linux / "results.json").read_bytes())
        results["compiler"]["commit"] = self.source[:8]
        self.write_json("linux/results.json", results)
        (linux / "SUMMARY.md").write_text(render_evidence_summary_markdown(results), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "results.json changed after release identity verification"):
            verify_v1_candidate(receipt, corpus, macos, linux)

    def test_malformed_entries_use_capability_evidence_error(self):
        self.candidate_with_evidence()
        path = self.repo / "macos/results.json"
        original = path.read_bytes()
        for section, malformed in (("probes", "not an object"), ("programs", {"execution": []})):
            with self.subTest(section=section):
                ledger = json.loads(original)
                ledger[section][0] = malformed
                self.write_json("macos/results.json", ledger)
                result = self.run_check("--require-v1-capabilities")
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertEqual(result.stdout, "")
                self.assertEqual(result.stderr, f"release capability evidence: malformed entry in results.json {section}\n")

    def test_malformed_execution_status_is_a_capability_evidence_error(self):
        self.candidate_with_evidence()
        path = "macos/raw/p01_ok.single.status.json"
        original = json.loads((self.repo / path).read_bytes())
        for raw in ([], {"exit": False, "timed_out": False}, {"exit": 0, "timed_out": 0}, {"timed_out": False}):
            with self.subTest(raw=raw):
                self.write_json(path, raw)
                result = self.run_check("--require-v1-capabilities")
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertEqual(result.stdout, "")
                self.assertEqual(result.stderr,
                                 "release capability evidence: malformed status.json for probes.p01_ok.single\n")

        self.write_json(path, original)
        path = "macos/results.json"
        ledger = json.loads((self.repo / path).read_bytes())
        ledger["probes"][0]["execution"]["single"]["exit"] = False
        self.write_json(path, ledger)
        result = self.run_check("--require-v1-capabilities")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertEqual(result.stderr,
                         "release capability evidence: malformed execution status in results.json for probes.p01_ok.single\n")

    def test_incomplete_sanitizer_artifact_is_rejected(self):
        (self.repo / "sanitizer/acceptance.txt").unlink()
        self.assert_rejected("acceptance.txt")
        (self.repo / "sanitizer/acceptance.txt").write_bytes(b"summary\n")
        self.write_json("sanitizer/compiler-sha.result.json", dict(self.sanitizer_status, timed_out=True))
        self.assert_rejected("sanitizer Git command did not complete successfully")

    def test_program_sanitizer_mode_requires_raw_evidence_for_both_layouts(self):
        from check_native_sanitizers import CONFORMANCE_EXPORT_TEST, CONFORMANCE_PROGRAMS
        from scripts.tests.test_v1_run_ok_probe_sanitizers import display_result_entry, framed_result_entry

        directory = self.repo / "sanitizer"
        worker = directory / "lsan-entry.c"
        worker_source = (SCRIPTS / "native_lsan_entry.c").read_bytes()
        worker.write_bytes(worker_source)
        checkout_worker = self.repo / "scripts/native_lsan_entry.c"
        checkout_worker.parent.mkdir()
        checkout_worker.write_bytes(worker_source)
        self.git("add", "scripts/native_lsan_entry.c")
        self.candidate_with_evidence("scripts/native_lsan_entry.c export-ignore\n", PROGRAM_GUIDE_CHAPTERS)

        def command(at, label, argv, env=None):
            (at / f"{label}.result.json").write_text(json.dumps(self.sanitizer_status))
            (at / f"{label}.command.json").write_text(json.dumps({"argv": argv, "cwd": "/runner/checkout", "env": env or {}}))

        command(directory, "compiler-sha", ["git", "rev-parse", "HEAD"])
        command(directory, "export-conformance", [
            "bash", "scripts/run_codegen_default_tests.sh", "--offline",
            CONFORMANCE_EXPORT_TEST, "--", "--exact", "--nocapture",
        ], {"KOVEN_SANITIZER_CONFORMANCE_ARTIFACTS": "/runner/conformance-fixtures"})
        (directory / "export-conformance.stdout").write_text(
            f"test {CONFORMANCE_EXPORT_TEST} ... ok\n"
            "test result: ok. 1 passed; 0 failed; 0 ignored;\n"
        )
        rows = []
        inputs = [(name, f"programs/{name}", f"programs/{name}/main.ko") for name in PROGRAM_GUIDE_CHAPTERS]
        corpus = self.repo / "conformance"
        for case_name, fixture, source_file in inputs:
            original = (corpus / source_file).read_bytes()
            for mode in ("single", "project"):
                label = f"{case_name}-{mode}"
                case = directory / "conformance-fixtures" / label
                case.mkdir(parents=True)
                source, transform = original, None
                if mode == "project":
                    source, transform = gate.build_project_source(original)
                    del transform["project_toml_sha256"]
                method = CONFORMANCE_PROGRAMS.get(case_name, "fixtureMethod")
                package = ".app" if mode == "project" else ""
                witness = f"f0.koven{package}.{method}.d2"
                entry = "app.main" if mode == "project" else "main"
                entry_symbol = f"f1.koven.{entry}.d3"
                wrapper = f"define i32 @main() {{\n  call void @{entry_symbol}()\n  ret i32 0\n}}\n"
                functions = [entry_symbol, witness]
                # Mirror the real corpus entry signatures, independently of the release verifier's dispatch.
                fixture_source = (SCRIPTS.parent / "conformance" / source_file).read_bytes()
                if b"fun main(): Result<" in fixture_source:
                    receiver, payload, needs_drop = {
                        "text_log_summary": ("app.AppError" if package else "AppError", "5 x i64", True),
                        "text_pipeline_v2": ("koven.text.ParseError", "2 x i32", False),
                        "net_listener_lifecycle": ("koven.net.NetError", "1 x i64", True),
                    }[case_name]
                    display = f"f4.koven.{receiver}.toString.s121"
                    functions.append(display)
                    raw = display_result_entry(entry_symbol, display).replace("2 x i32", payload)
                    if needs_drop:
                        raw = raw.replace("result.cleanup:\n", "result.cleanup:\n"
                                          "  call void @koven.drop.t16(%koven.enum.t16 %result)\n")
                    instrumented = raw
                else:
                    raw = instrumented = wrapper + f"define void @{entry_symbol}() {{\n  ret void\n}}\n"
                raw += f"define void @{witness}() {{\n  ret void\n}}\n"
                contents = {
                    "main.ko": source,
                    "expected.txt": b"ok\n",
                    "functions.txt": ("\n".join(functions) + "\n").encode(),
                    "asan.ll": raw.encode(),
                    "raw.ll": raw.encode(),
                }
                for name, data in contents.items():
                    (case / name).write_bytes(data)
                (case / "asan.instrumented.ll").write_text(
                    instrumented + f"define void @{witness}() {{\n  call void @__asan_report_load1(1)\n}}\n"
                )
                (case / "asan.o").write_bytes(b"object bytes")
                rows.append({
                    "case": label, "fixture": f"conformance/{fixture}", "mode": mode,
                    "entry": "app.main" if mode == "project" else "main",
                    "input_kind": "rooted Unit", "project_transform": transform, "asan_witness": witness,
                    "files": {name: hashlib.sha256(data).hexdigest() for name, data in contents.items()},
                })
                exported = f"/runner/conformance-fixtures/{label}"
                command(case, "instrument-asan", ["clang", "-fsanitize=address", "-emit-llvm",
                        f"{exported}/asan.ll", "-o", f"{exported}/asan.instrumented.ll"])
                command(case, "build-asan-object", ["clang", "-c", f"{exported}/asan.instrumented.ll",
                        "-o", f"{exported}/asan.o"])
                for kind, flag, llvm_input in (("asan", "address", "asan.o"), ("lsan", "leak", "raw.ll")):
                    binary = f"{label}-{kind}"
                    (case / binary).write_bytes(b"binary bytes")
                    compiler = ["clang"]
                    flags = [f"-fsanitize={flag}"]
                    link_inputs = [f"{exported}/{llvm_input}"]
                    if kind == "lsan":
                        compiler.extend(["-O0", "-g", "-fno-omit-frame-pointer"])
                        flags.extend(["-pthread", "-Wl,--wrap=main"])
                        link_inputs.append("/runner/lsan-entry.c")
                    command(case, f"build-{binary}", [*compiler, *flags, *link_inputs, "-o", f"{exported}/{binary}"])
                    env = (
                        {"ASAN_OPTIONS": "detect_leaks=0:halt_on_error=1:exitcode=86"} if kind == "asan"
                        else {"LSAN_OPTIONS": "detect_leaks=1:exitcode=87"}
                    )
                    command(case, f"run-{binary}", [f"{exported}/{binary}"], env)
                    (case / f"run-{binary}.stdout").write_bytes(b"ok\n")
                    (case / f"run-{binary}.stderr").write_bytes(b"")
        self.write_json("sanitizer/conformance-identities.json", rows)
        archive = self.repo / "evidence.zip"
        with zipfile.ZipFile(archive, "w") as zipped:
            for file in sorted(directory.rglob("*")):
                if file.is_file():
                    zipped.write(file, file.relative_to(directory))
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        flags = ("--require-v1-program-sanitizers", "--sanitizer-artifact-zip", str(archive),
                 "--sanitizer-artifact-sha256", f"sha256:{digest}")
        checkout_worker.write_bytes(worker_source + b"// working tree edit\n")
        result = self.run_check("--require-v1-capabilities", *flags)
        checkout_worker.write_bytes(worker_source)
        self.assertEqual(result.returncode, 0, result.stderr)
        receipt = json.loads(result.stdout)["program_sanitizers"]
        self.assertEqual(receipt["layouts_passed"], 26)
        self.assertEqual(receipt["programs_passed"], 13)
        self.assertEqual(receipt["artifact_zip_sha256"], digest)
        self.assertEqual(receipt["lsan_worker_sha256"], hashlib.sha256(worker_source).hexdigest())

        # A valid witness cannot replace the Result entry or its error exit status.
        ir = directory / "conformance-fixtures/text_log_summary-project/asan.instrumented.ll"
        original_ir = ir.read_text()
        for changed in (
            original_ir.replace("ret i32 %result.status", "ret i32 0"),
            original_ir.replace("app.main.d3", "main.d3"),
            original_ir.replace("app.main.d3", "app.main.d7"),
            original_ir.replace("[5 x i64]", "[99 x i64]"),
            original_ir.replace("app.AppError", "koven.net.NetError"),
            original_ir.replace("toString.s121", "toString.s122"),
            original_ir.replace("  call void @koven.drop.t16(%koven.enum.t16 %result)\n", ""),
            framed_result_entry("f1.koven.app.main.d3") + original_ir[original_ir.index("define void @f0.koven"):],
        ):
            try:
                self.assertNotEqual(original_ir, changed)
                ir.write_text(changed)
                with self.subTest(mutation=hashlib.sha256(changed.encode()).hexdigest()):
                    with self.assertRaisesRegex(ValueError, "entry"):
                        release.verify_v1_program_sanitizers(directory, corpus)
            finally:
                ir.write_text(original_ir)

        exporter = directory / "export-conformance.command.json"
        exporter_original = exporter.read_bytes()
        expected_command = json.loads(exporter_original)
        with self.subTest("unrelated exporter command"):
            try:
                exporter.write_text(json.dumps(dict(expected_command, argv=["cargo", "--version"])))
                with self.assertRaisesRegex(ValueError, "conformance exporter command"):
                    release.verify_v1_program_sanitizers(directory, corpus)
            finally:
                exporter.write_bytes(exporter_original)

        checkout = directory / "compiler-sha.command.json"
        original = checkout.read_bytes()
        checkout_command = json.loads(original)
        for changed, expected in (
            (None, "compiler-sha.command.json"),
            (json.dumps(dict(checkout_command, cwd="/runner/checkout-other")).encode(),
             "exporter cwd differs from the checkout command"),
            (json.dumps(dict(checkout_command, argv=["git", "rev-parse", "ORIG_HEAD"])).encode(),
             "checkout evidence does not record git rev-parse HEAD"),
            (original + b"\n", "sanitizer ZIP member differs from verified evidence: compiler-sha.command.json"),
        ):
            with self.subTest(expected=expected):
                if changed is None:
                    checkout.unlink()
                else:
                    checkout.write_bytes(changed)
                result = self.run_check(*flags)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertEqual(result.stdout, "")
                self.assertIn(expected, result.stderr)
        checkout.write_bytes(original)
        self.assertEqual(receipt["exporter_sha256"].get(checkout.name), hashlib.sha256(original).hexdigest())

        identities = directory / "conformance-identities.json"
        identities_original = identities.read_bytes()
        for row in (row for row in rows if row["fixture"] == "conformance/programs/word_count"):
            with self.subTest(witness=row["case"]):
                wrong = dict(row, asan_witness=f"f1.koven.{row['entry']}.d3")
                identities.write_text(json.dumps([wrong if item is row else item for item in rows]))
                try:
                    with self.assertRaisesRegex(ValueError, "ASan witness.*countWords"):
                        release.verify_v1_program_sanitizers(directory, corpus)
                finally:
                    identities.write_bytes(identities_original)

        case = directory / "conformance-fixtures/word_count-project"
        project = next(row for row in rows if row["case"] == "word_count-project")
        original_files = {}
        wrong = dict(project, asan_witness="f0.koven.countWords.d2", files=dict(project["files"]))
        for name in ("functions.txt", "raw.ll", "asan.ll", "asan.instrumented.ll"):
            path = case / name
            original_files[path] = path.read_bytes()
            path.write_bytes(original_files[path].replace(project["asan_witness"].encode(),
                                                           wrong["asan_witness"].encode()))
            if name in wrong["files"]:
                wrong["files"][name] = hashlib.sha256(path.read_bytes()).hexdigest()
        identities.write_text(json.dumps([wrong if item is project else item for item in rows]))
        try:
            with self.assertRaisesRegex(ValueError, "word_count-project: ASan witness.*countWords"):
                release.verify_v1_program_sanitizers(directory, corpus)
        finally:
            for path, data in original_files.items():
                path.write_bytes(data)
            identities.write_bytes(identities_original)

        for step, phase in (
            ("build-asan-object", "assembly"),
            ("build-word_count-project-asan", "linking"),
        ):
            with self.subTest(step=step):
                driver = case / f"{step}.command.json"
                driver_original = driver.read_bytes()
                record = json.loads(driver_original)
                record["argv"][0] = "/usr/bin/cc"
                driver.write_text(json.dumps(record))
                try:
                    with self.assertRaisesRegex(ValueError, rf"ASan compiler differs.*{phase}"):
                        release.verify_v1_program_sanitizers(directory, corpus)
                finally:
                    driver.write_bytes(driver_original)

        stdout = case / "run-word_count-project-lsan.stdout"
        stdout.write_bytes(b"wrong\n")
        result = self.run_check(*flags)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertIn("word_count-project: lsan stdout differs", result.stderr)


if __name__ == "__main__":
    unittest.main()
