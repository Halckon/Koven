"""Check original probe selection and the LLVM witness contract."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from scripts import check_v1_run_ok_probe_sanitizers as producer
from scripts import release_probe_sanitizers as release


def result_entry(name):
    carrier = "%koven.enum.t0"
    return (
        f"{carrier} = type {{ i32, [3 x i64] }}\n"
        f"define internal {carrier} @{name}() {{\n  ret {carrier} zeroinitializer\n}}\n"
        "define i32 @main() {\nentry:\n"
        f"  %result = call {carrier} @{name}()\n"
        f"  %result.tag = extractvalue {carrier} %result, 0\n"
        "  %result.is_err = icmp eq i32 %result.tag, 1\n"
        "  br i1 %result.is_err, label %result.err, label %result.cleanup\n"
        "result.err:\n"
        f"  %result.payload.owner = alloca {carrier}, align 8\n"
        f"  store {carrier} %result, ptr %result.payload.owner, align 8\n"
        f"  %result.payload = getelementptr inbounds nuw {carrier}, ptr %result.payload.owner, i32 0, i32 1\n"
        "  %result.error = getelementptr inbounds nuw %koven.t1, ptr %result.payload, i32 0, i32 0\n"
        "  %result.error.value = load %koven.string.t2, ptr %result.error, align 8\n"
        "  %result.text.bytes = extractvalue %koven.string.t2 %result.error.value, 0\n"
        "  %result.text.length = extractvalue %koven.string.t2 %result.error.value, 1\n"
        "  %entry.sigpipe.previous = call ptr @signal(i32 13, ptr inttoptr (i64 1 to ptr))\n"
        "  %entry.sigpipe.address = ptrtoint ptr %entry.sigpipe.previous to i64\n"
        "  %entry.sigpipe.failed = icmp eq i64 %entry.sigpipe.address, -1\n"
        "  br i1 %entry.sigpipe.failed, label %entry.error.done, label %entry.error.write\n"
        "result.cleanup:\n"
        f"  call void @koven.drop.t0({carrier} %result)\n"
        "  %result.status = zext i1 %result.is_err to i32\n"
        "  ret i32 %result.status\n"
        "entry.error.write:\n"
        "  call void @koven.abort.write(ptr @entry.error.prefix, i64 7)\n"
        "  call void @koven.abort.write(ptr %result.text.bytes, i64 %result.text.length)\n"
        "  call void @koven.abort.write(ptr @entry.error.newline, i64 1)\n"
        "  %0 = call ptr @signal(i32 13, ptr %entry.sigpipe.previous)\n"
        "  br label %entry.error.done\n"
        "entry.error.done:\n"
        "  br label %result.cleanup\n}\n"
    )


class RunOkProbeSanitizers(unittest.TestCase):
    def test_release_binds_the_automatic_exporter_to_the_tested_checkout(self):
        commit = "a" * 40
        checkout = "/workspace/Koven"
        binary = "/target/debug/deps/lang_codegen-0123456789abcdef"
        invocation = {"argv": [binary, release.RUN_OK_EXPORT_TEST, "--exact", "--nocapture"], "cwd": checkout}
        artifact = {"reason": "compiler-artifact", "target": {"name": "lang_codegen"},
                    "profile": {"test": True}, "executable": binary}
        commands = {
            "compiler-head": ["git", "rev-parse", "HEAD"],
            "build-exporter": list(release.BUILD_RUN_OK_EXPORTER),
        }
        with TemporaryDirectory() as temporary:
            batch = Path(temporary)
            for name, argv in commands.items():
                (batch / f"{name}.command.json").write_text(json.dumps({"argv": argv, "cwd": checkout, "env": {}}))
                (batch / f"{name}.result.json").write_text(json.dumps({"exit": 0, "signal": None, "timed_out": False}))
            (batch / "compiler-head.stdout").write_text(commit + "\n")
            (batch / "build-exporter.stdout").write_text(json.dumps(artifact) + "\n")
            digests = {}
            self.assertEqual(release.verify_batch_exporter_checkout(batch, invocation, digests, commit), commit)
            self.assertEqual(set(digests), {f"{name}.{extension}" for name in commands
                                            for extension in ("command.json", "result.json", "stdout")})
            with self.assertRaisesRegex(ValueError, "checkout differs from the tested commit"):
                release.verify_batch_exporter_checkout(batch, invocation, {}, "b" * 40)
            with self.assertRaisesRegex(ValueError, "did not build its exporter from the recorded checkout"):
                release.verify_batch_exporter_checkout(batch, {**invocation, "cwd": "/other/Koven"}, {}, commit)
            with self.assertRaisesRegex(ValueError, "different executable"):
                release.verify_batch_exporter_checkout(batch, {**invocation, "argv": [binary + "0"]}, {}, commit)
            another = {**artifact, "executable": binary + "0"}
            (batch / "build-exporter.stdout").write_text(json.dumps(artifact) + "\n" + json.dumps(another) + "\n")
            with self.assertRaisesRegex(ValueError, "exactly one Cargo lib-test exporter"):
                release.verify_batch_exporter_checkout(batch, invocation, {}, commit)
            (batch / "compiler-head.command.json").unlink()
            with self.assertRaises(FileNotFoundError):
                release.verify_batch_exporter_checkout(batch, invocation, {}, commit)

    def test_selected_original_layout_preserves_candidate_bytes_and_oracle(self):
        probes = producer.select_probes(["p16_result_q", "p28_companion", "p35_value_eq"])
        with self.assertRaisesRegex(ValueError, "no duplicates"):
            producer.select_probes(["p35_value_eq", "p35_value_eq"])
        with self.assertRaisesRegex(ValueError, "live run_ok oracle"):
            producer.select_probes(["not_a_probe"])
        with TemporaryDirectory() as temporary:
            export = Path(temporary)
            for name in probes:
                source = (producer.ROOT / f"conformance/probes/{name}.ko").read_bytes()
                for mode, text in (("single", source), ("project", b"package app\n" + source)):
                    case = export / f"{name}-{mode}"
                    case.mkdir()
                    (case / "main.ko").write_bytes(text)
                    for file in ("raw.ll", "asan.ll", "functions.txt"):
                        (case / file).write_text("unused by source check")
            rows = producer.verify_exports(export, probes)
            self.assertEqual([row["entry"] for row in rows], ["main", "app.main"] * 3)
            project = export / "p35_value_eq-project"
            self.assertEqual((project / "expected.txt").read_bytes(), b"veq\n")
            (project / "main.ko").write_bytes(b"package other\n")
            with self.assertRaisesRegex(ValueError, "source differs"):
                producer.verify_exports(export, probes)

    def test_all_run_ok_selects_every_live_oracle_so_new_probes_cannot_be_skipped(self):
        # SPEC-0953：手写清单曾漏掉 22 个 run_ok probe；门禁必须按 oracle 全集选择。
        expectations = json.loads((producer.ROOT / "conformance/expectations.json").read_text())["probes"]
        live = sorted(name for name, spec in expectations.items() if spec["kind"] == "run_ok")
        self.assertEqual(sorted(producer.select_all_run_ok()), live)
        self.assertIn("s02_pair_builtin", live)
        self.assertNotIn("p27_thread", producer.select_all_run_ok())

    def test_standard_sources_of_pair_and_path_probes_are_bound_sidecars(self):
        # SPEC-0953：Pair 与独立 import Path 的 probe 需要随导出一起核对的标准源输入。
        inputs = release.STANDARD_PROBE_INPUTS
        self.assertEqual(inputs["pair.ko"], ("crates/lang-std/koven/core/pair.ko",
                                             frozenset({"s02_pair_builtin", "s03_to_pair"})))
        self.assertIn("z07_io_path_join", inputs["path.ko"][1])
        self.assertIn("z12_stderr_write", inputs["path.ko"][1])

    def test_fixed_stack_registry_keeps_every_previously_registered_probe(self):
        # SPEC-0953 回归：增补固定栈登记时曾误删 z06，导致其应用访存在 Linux 上失去 ASan 见证。
        for probe in ("z06_text_lines_split", "z10_main_result_ok", "p03b_byte_literal_cmp",
                      "s02_pair_builtin", "s03_to_pair", "z16_float_integer_conversion",
                      "z18_char_code_points", "z25_float_arith"):
            self.assertIn(probe, release.FIXED_STACK_PROBES)

    def test_debug_functions_retain_exact_asan_attributes_and_attachment(self):
        raw = "define void @probe() !dbg !3 {\n  ret void\n}\n"
        marked = raw.replace("!dbg", "#0 !dbg", 1) + "attributes #0 = { sanitize_address }\n"
        normalized = release.llvm_before_asan(raw, "probe-single", marked=False)
        self.assertEqual(release.llvm_before_asan(marked, "probe-single", marked=True), normalized)
        for invalid in (marked.replace("#0 !dbg", "#9 !dbg"), raw, marked.replace("sanitize_address", "nounwind")):
            with self.subTest(invalid=invalid), self.assertRaisesRegex(ValueError, "unexpected ASan function attributes"):
                release.llvm_before_asan(invalid, "probe-single", marked=True)
        changed = marked.replace("!dbg !3", "!dbg !4")
        self.assertNotEqual(release.llvm_before_asan(changed, "probe-single", marked=True), normalized)

    def test_debug_stack_witness_keeps_other_layout_classification_and_address_binding(self):
        name = "f0.koven.main.d0"
        start = f"define void @{name}() {{\n"
        raw = start + "  %slot = alloca i32, align 4, !dbg !1\n  store i32 3, ptr %slot, align 4, !dbg !1\n}\n"
        instrumented = start + """  %slot = alloca i32, align 4, !dbg !2
  %address = ptrtoint ptr %slot to i64, !dbg !2
  %shadow = lshr i64 %address, 3, !dbg !2
  %shadow.pointer = inttoptr i64 %shadow to ptr, !dbg !2
  %shadow.byte = load i8, ptr %shadow.pointer, align 1, !dbg !2
  %is.poisoned = icmp ne i8 %shadow.byte, 0, !dbg !2
  br i1 %is.poisoned, label %report, label %access, !dbg !2, !prof !3
report:
  call void @__asan_report_store4(i64 %address), !dbg !2
  unreachable
access:
  store i32 3, ptr %slot, align 4, !dbg !2
  ret void
}
"""
        result = release.access_evidence(raw, instrumented, "p35_value_eq-single")
        self.assertEqual(result["user_local_stack_operations"], {name: 1})
        self.assertEqual(result["user_asan_checks"], {name: 1})
        historical = release.access_evidence(raw, instrumented, "p16_result_q-single")
        self.assertEqual(historical["user_local_stack_operations"], {})
        self.assertEqual(historical["user_asan_checks"], {name: 1})
        for changed in (instrumented.replace("store i32 3", "store i32 4"),
                        instrumented.replace("store i32 3, ptr %slot", "store i32 3, ptr null")):
            with self.assertRaisesRegex(ValueError, "no ASan report for an original stack access"):
                release.access_evidence(raw, changed, "p35_value_eq-single")

    def test_registered_standard_sidecar_is_bound_to_exact_candidate_bytes(self):
        name = "y01_import_take_for_sum"
        probes = producer.select_probes([name])
        source = (producer.ROOT / f"conformance/probes/{name}.ko").read_bytes()
        standard_bytes = (producer.ROOT / release.RANGE_SOURCE).read_bytes()
        with TemporaryDirectory() as temporary:
            export = Path(temporary)
            for mode, text in (("single", source), ("project", b"package app\n" + source)):
                case = export / f"{name}-{mode}"
                case.mkdir()
                (case / "main.ko").write_bytes(text)
                for filename in ("raw.ll", "asan.ll", "functions.txt"):
                    (case / filename).write_text("unused by source check")
                (case / "ranges.ko").write_bytes(standard_bytes)

            rows = producer.verify_exports(export, probes)
            self.assertEqual([row["files"]["ranges.ko"] for row in rows],
                             [release.sha256_bytes(standard_bytes)] * 2)
            project = export / f"{name}-project"
            sidecar = project / "ranges.ko"
            sidecar.write_bytes(standard_bytes + b"\n")
            with self.assertRaisesRegex(ValueError, "ranges.ko differs from the candidate source"):
                producer.verify_exports(export, probes)
            sidecar.unlink()
            with self.assertRaisesRegex(ValueError, "ranges.ko must be a regular export"):
                producer.verify_exports(export, probes)
            sidecar.symlink_to(producer.ROOT / release.RANGE_SOURCE)
            with self.assertRaisesRegex(ValueError, "ranges.ko must be a regular export"):
                producer.verify_exports(export, probes)
            sidecar.unlink()
            sidecar.write_bytes(standard_bytes)
            (project / "text.ko").symlink_to(project / "missing")
            with self.assertRaisesRegex(ValueError, "unexpected text.ko input"):
                producer.verify_exports(export, probes)

    def test_result_wrapper_is_bound_to_the_source_entry_and_its_error_status(self):
        name = "f0.koven.app.main.d0"
        llvm = result_entry(name)
        self.assertEqual(release.rooted_result_entry(llvm, "app.main"), name)
        with self.assertRaisesRegex(ValueError, "expected main entry"):
            release.rooted_result_entry(llvm, "main")
        with self.assertRaisesRegex(ValueError, "expected app.main entry"):
            release.rooted_entry(llvm, "app.main")

        for original, changed in (
            (f"%result = call %koven.enum.t0 @{name}()", f"  %result = call %koven.enum.t0 @{name}(i32 1)"),
            ("[3 x i64]", "[1 x i64]"),
            ("  %result = call", "  call void @unrelated()\n  %result = call"),
            ("%result.tag, 1", "%result.tag, 0"),
            ("label %result.err, label %result.cleanup", "label %result.cleanup, label %result.err"),
            ("  call void @koven.abort.write(ptr @entry.error.newline, i64 1)\n", ""),
            ("  %0 = call ptr @signal(i32 13, ptr %entry.sigpipe.previous)\n", ""),
            ("@koven.drop.t0(%koven.enum.t0 %result)", "@koven.drop.t0(%koven.enum.t0 zeroinitializer)"),
            ("ret i32 %result.status", "ret i32 0"),
        ):
            with self.subTest(changed=original), self.assertRaises(ValueError):
                release.rooted_result_entry(llvm.replace(original, changed), "app.main")

    def test_result_asan_guard_rejects_unrelated_shadow_or_report_address(self):
        blocks = {
            "result.err": (
                "  %9 = ptrtoint ptr %5 to i64\n"
                "  %10 = lshr i64 %9, 3\n"
                "  %11 = add i64 %10, 2147450880\n"
                "  %12 = inttoptr i64 %11 to ptr\n"
                "  %13 = load i8, ptr %12, align 1\n"
                "  %14 = icmp ne i8 %13, 0\n"
                "  br i1 %14, label %15, label %20, !prof !1"
            ),
            "15": (
                "  %16 = and i64 %9, 7\n"
                "  %17 = trunc i64 %16 to i8\n"
                "  %18 = icmp sge i8 %17, %13\n"
                "  br i1 %18, label %19, label %20"
            ),
            "19": "  call void @__asan_report_store_n(i64 %9, i64 32) #5\n  unreachable",
            "20": "  store %koven.enum.t4 %result, ptr %5, align 8",
        }
        self.assertEqual(release.result_asan_guard(blocks, "result.err", "store", 32, set()), ("%5", "20"))
        for block, old, new in (
            ("result.err", "ptr %12, align 1", "ptr %8, align 1"),
            ("result.err", "icmp ne i8 %13", "icmp ne i8 %8"),
            ("15", "icmp sge i8 %17, %13", "icmp sge i8 %17, %8"),
            ("19", "i64 %9, i64 32", "i64 %8, i64 32"),
        ):
            changed = blocks | {block: blocks[block].replace(old, new)}
            with self.subTest(block=block, replaced=old):
                self.assertIsNone(release.result_asan_guard(changed, "result.err", "store", 32, set()))

    def test_missing_batch_preserves_frozen_denominator(self):
        with TemporaryDirectory() as temporary:
            report = release.verify_v1_probe_sanitizers(Path(temporary), producer.ROOT / "conformance")
            self.assertEqual((report["probes_passed"], report["layouts_passed"]), (0, 0))
            self.assertEqual((report["probes_total"], report["layouts_total"]), (157, 314))
            with self.assertRaisesRegex(release.ProbeSanitizerGap, "probes_passed=0/157 layouts_passed=0/314"):
                release.require_v1_probe_sanitizers(report)
