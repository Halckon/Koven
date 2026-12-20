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
        "%koven.string.t2 = type { ptr, i64, i64 }\n"
        "%koven.t1 = type { %koven.string.t2 }\n"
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


def framed_result_entry(name):
    # ASan's static frame around an entry-block Err payload owner, as exported by clang 21.
    carrier = "%koven.enum.t0"
    return (
        "%koven.string.t2 = type { ptr, i64, i64 }\n"
        "%koven.t1 = type { %koven.string.t2 }\n"
        f"{carrier} = type {{ i32, [3 x i64] }}\n"
        f"define internal {carrier} @{name}() {{\n  ret {carrier} zeroinitializer\n}}\n"
        "define i32 @main() {\n"
        "entry:\n"
        "  %asan_local_stack_base = alloca i64, align 8\n"
        "  %0 = load i32, ptr @__asan_option_detect_stack_use_after_return, align 4\n"
        "  %1 = icmp ne i32 %0, 0\n"
        "  br i1 %1, label %2, label %4\n"
        "2:\n"
        "  %3 = call i64 @__asan_stack_malloc_1(i64 96)\n"
        "  br label %4\n"
        "4:\n"
        "  %5 = phi i64 [ 0, %entry ], [ %3, %2 ]\n"
        "  %6 = icmp eq i64 %5, 0\n"
        "  br i1 %6, label %7, label %9\n"
        "7:\n"
        "  %MyAlloca = alloca i8, i64 96, align 32\n"
        "  %8 = ptrtoint ptr %MyAlloca to i64\n"
        "  br label %9\n"
        "9:\n"
        "  %10 = phi i64 [ %5, %4 ], [ %8, %7 ]\n"
        "  store i64 %10, ptr %asan_local_stack_base, align 8\n"
        "  %11 = add i64 %10, 32\n"
        "  %12 = inttoptr i64 %11 to ptr\n"
        "  %13 = inttoptr i64 %10 to ptr\n"
        "  store i64 1102416563, ptr %13, align 8\n"
        "  %14 = add i64 %10, 8\n"
        "  %15 = inttoptr i64 %14 to ptr\n"
        "  store i64 ptrtoint (ptr @___asan_gen_stack.0 to i64), ptr %15, align 8\n"
        "  %16 = add i64 %10, 16\n"
        "  %17 = inttoptr i64 %16 to ptr\n"
        "  store i64 ptrtoint (ptr @main to i64), ptr %17, align 8\n"
        "  %18 = lshr i64 %10, 3\n"
        "  %19 = add i64 %18, 2147450880\n"
        "  %20 = add i64 %19, 0\n"
        "  %21 = inttoptr i64 %20 to ptr\n"
        "  store i32 -235802127, ptr %21, align 1\n"
        "  %22 = add i64 %19, 8\n"
        "  %23 = inttoptr i64 %22 to ptr\n"
        "  store i32 -202116109, ptr %23, align 1\n"
        f"  %result = call {carrier} @{name}()\n"
        f"  %result.tag = extractvalue {carrier} %result, 0\n"
        "  %result.is_err = icmp eq i32 %result.tag, 1\n"
        "  br i1 %result.is_err, label %result.err, label %result.cleanup\n"
        "result.err:\n"
        "  %24 = ptrtoint ptr %12 to i64\n"
        "  %25 = add i64 %24, 31\n"
        "  %26 = inttoptr i64 %25 to ptr\n"
        "  %27 = ptrtoint ptr %12 to i64\n"
        "  %28 = lshr i64 %27, 3\n"
        "  %29 = add i64 %28, 2147450880\n"
        "  %30 = inttoptr i64 %29 to ptr\n"
        "  %31 = load i8, ptr %30, align 1\n"
        "  %32 = icmp ne i8 %31, 0\n"
        "  br i1 %32, label %33, label %38\n"
        "33:\n"
        "  %34 = and i64 %27, 7\n"
        "  %35 = trunc i64 %34 to i8\n"
        "  %36 = icmp sge i8 %35, %31\n"
        "  br i1 %36, label %37, label %38\n"
        "37:\n"
        "  call void @__asan_report_store_n(i64 %27, i64 32)\n"
        "  unreachable\n"
        "38:\n"
        "  %39 = ptrtoint ptr %26 to i64\n"
        "  %40 = lshr i64 %39, 3\n"
        "  %41 = add i64 %40, 2147450880\n"
        "  %42 = inttoptr i64 %41 to ptr\n"
        "  %43 = load i8, ptr %42, align 1\n"
        "  %44 = icmp ne i8 %43, 0\n"
        "  br i1 %44, label %45, label %50\n"
        "45:\n"
        "  %46 = and i64 %39, 7\n"
        "  %47 = trunc i64 %46 to i8\n"
        "  %48 = icmp sge i8 %47, %43\n"
        "  br i1 %48, label %49, label %50\n"
        "49:\n"
        "  call void @__asan_report_store_n(i64 %39, i64 32)\n"
        "  unreachable\n"
        "50:\n"
        f"  store {carrier} %result, ptr %12, align 8\n"
        f"  %result.payload = getelementptr inbounds nuw {carrier}, ptr %12, i32 0, i32 1\n"
        "  %result.error = getelementptr inbounds nuw %koven.t1, ptr %result.payload, i32 0, i32 0\n"
        "  %51 = ptrtoint ptr %result.error to i64\n"
        "  %52 = add i64 %51, 23\n"
        "  %53 = inttoptr i64 %52 to ptr\n"
        "  %54 = ptrtoint ptr %result.error to i64\n"
        "  %55 = lshr i64 %54, 3\n"
        "  %56 = add i64 %55, 2147450880\n"
        "  %57 = inttoptr i64 %56 to ptr\n"
        "  %58 = load i8, ptr %57, align 1\n"
        "  %59 = icmp ne i8 %58, 0\n"
        "  br i1 %59, label %60, label %65\n"
        "60:\n"
        "  %61 = and i64 %54, 7\n"
        "  %62 = trunc i64 %61 to i8\n"
        "  %63 = icmp sge i8 %62, %58\n"
        "  br i1 %63, label %64, label %65\n"
        "64:\n"
        "  call void @__asan_report_load_n(i64 %54, i64 24)\n"
        "  unreachable\n"
        "65:\n"
        "  %66 = ptrtoint ptr %53 to i64\n"
        "  %67 = lshr i64 %66, 3\n"
        "  %68 = add i64 %67, 2147450880\n"
        "  %69 = inttoptr i64 %68 to ptr\n"
        "  %70 = load i8, ptr %69, align 1\n"
        "  %71 = icmp ne i8 %70, 0\n"
        "  br i1 %71, label %72, label %77\n"
        "72:\n"
        "  %73 = and i64 %66, 7\n"
        "  %74 = trunc i64 %73 to i8\n"
        "  %75 = icmp sge i8 %74, %70\n"
        "  br i1 %75, label %76, label %77\n"
        "76:\n"
        "  call void @__asan_report_load_n(i64 %66, i64 24)\n"
        "  unreachable\n"
        "77:\n"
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
        "  store i64 1172321806, ptr %13, align 8\n"
        "  %78 = icmp ne i64 %5, 0\n"
        "  br i1 %78, label %79, label %88\n"
        "79:\n"
        "  %80 = add i64 %19, 0\n"
        "  %81 = inttoptr i64 %80 to ptr\n"
        "  store i64 -723401728380766731, ptr %81, align 1\n"
        "  %82 = add i64 %19, 8\n"
        "  %83 = inttoptr i64 %82 to ptr\n"
        "  store i64 -723401728380766731, ptr %83, align 1\n"
        "  %84 = add i64 %5, 120\n"
        "  %85 = inttoptr i64 %84 to ptr\n"
        "  %86 = load i64, ptr %85, align 8\n"
        "  %87 = inttoptr i64 %86 to ptr\n"
        "  store i8 0, ptr %87, align 1\n"
        "  br label %93\n"
        "88:\n"
        "  %89 = add i64 %19, 0\n"
        "  %90 = inttoptr i64 %89 to ptr\n"
        "  store i32 0, ptr %90, align 1\n"
        "  %91 = add i64 %19, 8\n"
        "  %92 = inttoptr i64 %91 to ptr\n"
        "  store i32 0, ptr %92, align 1\n"
        "  br label %93\n"
        "93:\n"
        "  ret i32 %result.status\n"
        "entry.error.write:\n"
        "  call void @koven.abort.write(ptr @entry.error.prefix, i64 7)\n"
        "  call void @koven.abort.write(ptr %result.text.bytes, i64 %result.text.length)\n"
        "  call void @koven.abort.write(ptr @entry.error.newline, i64 1)\n"
        "  %94 = call ptr @signal(i32 13, ptr %entry.sigpipe.previous)\n"
        "  br label %entry.error.done\n"
        "entry.error.done:\n"
        "  br label %result.cleanup\n"
        "}\n"
    )


def display_result_entry(name, display):
    error_type = "%koven.t15 = type { ptr }\n" if ".NetError." in display else (
        "%koven.t15 = type { %koven.enum.t7 }\n"
        + ("%koven.enum.t7 = type { i32, [4 x i64] }\n" if ".AppError." in display
           else "%koven.enum.t7 = type { i32, [1 x i32] }\n")
    )
    return (
        error_type + "%koven.string.t0 = type { ptr, i64, i64 }\n"
        "%koven.enum.t16 = type { i32, [2 x i32] }\n"
        "define %koven.string.t0 @" + display + "(ptr %self) {\n"
        "entry:\n"
        "  ret %koven.string.t0 zeroinitializer\n"
        "}\n"
        "define %koven.enum.t16 @" + name + "() {\n"
        "entry:\n"
        "  ret %koven.enum.t16 zeroinitializer\n"
        "}\n"
        "define i32 @main() {\n"
        "entry:\n"
        "  %result.payload.owner = alloca %koven.enum.t16, align 8\n"
        "  %result = call %koven.enum.t16 @" + name + "()\n"
        "  %result.tag = extractvalue %koven.enum.t16 %result, 0\n"
        "  %result.is_err = icmp eq i32 %result.tag, 1\n"
        "  br i1 %result.is_err, label %result.err, label %result.cleanup\n"
        "result.err:\n"
        "  store %koven.enum.t16 %result, ptr %result.payload.owner, align 4\n"
        "  %result.payload = getelementptr inbounds nuw %koven.enum.t16, ptr %result.payload.owner, i32 0, i32 1\n"
        "  %result.error = getelementptr inbounds nuw %koven.t15, ptr %result.payload, i32 0, i32 0\n"
        "  %result.formatted = call %koven.string.t0 @" + display + "(ptr %result.error)\n"
        "  %result.text.bytes = extractvalue %koven.string.t0 %result.formatted, 0\n"
        "  %result.text.length = extractvalue %koven.string.t0 %result.formatted, 1\n"
        "  %entry.sigpipe.previous = call ptr @signal(i32 13, ptr inttoptr (i64 1 to ptr))\n"
        "  %entry.sigpipe.address = ptrtoint ptr %entry.sigpipe.previous to i64\n"
        "  %entry.sigpipe.failed = icmp eq i64 %entry.sigpipe.address, -1\n"
        "  br i1 %entry.sigpipe.failed, label %entry.error.done, label %entry.error.write\n"
        "result.cleanup:\n"
        "  %result.status = zext i1 %result.is_err to i32\n"
        "  ret i32 %result.status\n"
        "entry.error.write:\n"
        "  call void @koven.abort.write(ptr @entry.error.prefix, i64 7)\n"
        "  call void @koven.abort.write(ptr %result.text.bytes, i64 %result.text.length)\n"
        "  call void @koven.abort.write(ptr @entry.error.newline, i64 1)\n"
        "  %0 = call ptr @signal(i32 13, ptr %entry.sigpipe.previous)\n"
        "  br label %entry.error.done\n"
        "entry.error.done:\n"
        "  call void @koven.drop.t0(%koven.string.t0 %result.formatted)\n"
        "  br label %result.cleanup\n"
        "}\n"
    )


class RunOkProbeSanitizers(unittest.TestCase):
    def test_unit_wrapper_requires_a_real_call_and_zero_exit(self):
        name = "f0.koven.main.d0"
        llvm = (f"define void @{name}() {{\n  ret void\n}}\n"
                f"define i32 @main() {{\nentry:\n  call void @{name}()\n  ret i32 0\n}}\n")
        self.assertEqual(release.rooted_entry(llvm, "main"), name)
        for replaced in (llvm.replace("  call void", "  ; call void"),
                         llvm.replace("ret i32 0", "ret i32 9"),
                         llvm.replace("define void", "define i32")):
            with self.subTest(llvm=replaced), self.assertRaises(ValueError):
                release.rooted_entry(replaced, "main")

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
        expectations = producer.load_expectations(producer.ROOT / "conformance/expectations.json")["probes"]
        live = sorted(name for name, spec in expectations.items() if spec["kind"] == "run_ok")
        self.assertEqual(sorted(producer.select_all_run_ok()), live)
        self.assertIn("s02_pair_builtin", live)
        # 非 run_ok 的 oracle（compile_fail、runtime_abort、known_unimplemented）不得被选中；
        # 从 oracle 动态取例，避免某个 probe 转为 run_ok 后断言失效（p27_thread 已由 SPEC-0963 转为 run_ok）。
        others = sorted(name for name, spec in expectations.items() if spec["kind"] != "run_ok")
        self.assertTrue(others)
        self.assertTrue(set(others).isdisjoint(producer.select_all_run_ok()))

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
        self.assertEqual(release.rooted_result_entry(llvm, "app.main").name, name)
        with self.assertRaisesRegex(ValueError, "expected main entry"):
            release.rooted_result_entry(llvm, "main")
        with self.assertRaisesRegex(ValueError, "expected app.main entry"):
            release.rooted_entry(llvm, "app.main")

        for original, changed in (
            (f"%result = call %koven.enum.t0 @{name}()", f"  %result = call %koven.enum.t0 @{name}(i32 1)"),
            ("[3 x i64]", "[1 x i64]"),
            ("  %result = call", "  call void @unrelated()\n  %result = call"),
            ("%result.tag, 1", "%result.tag, 0"),
            ("%result.payload.owner = alloca", "%result_payload_owner = alloca"),
            ("label %result.err, label %result.cleanup", "label %result.cleanup, label %result.err"),
            ("  call void @koven.abort.write(ptr @entry.error.newline, i64 1)\n", ""),
            ("  %0 = call ptr @signal(i32 13, ptr %entry.sigpipe.previous)\n", ""),
            ("@koven.drop.t0(%koven.enum.t0 %result)", "@koven.drop.t0(%koven.enum.t0 zeroinitializer)"),
            ("ret i32 %result.status", "ret i32 0"),
        ):
            with self.subTest(changed=original), self.assertRaises(ValueError):
                release.rooted_result_entry(llvm.replace(original, changed), "app.main")

    def test_result_wrapper_accepts_entry_block_payload_owner(self):
        name = "f0.koven.app.main.d0"
        carrier = "%koven.enum.t0"
        owner = f"  %result.payload.owner = alloca {carrier}, align 8\n"
        llvm = result_entry(name).replace(owner, "").replace(
            "define i32 @main() {\nentry:\n", "define i32 @main() {\nentry:\n" + owner)
        self.assertEqual(release.rooted_result_entry(llvm, "app.main").name, name)
        # The owner lives in exactly one block.
        doubled = llvm.replace("result.err:\n", "result.err:\n" + owner)
        with self.assertRaises(ValueError):
            release.rooted_result_entry(doubled, "app.main")

    def test_result_wrapper_accepts_static_asan_frame_for_payload_owner(self):
        name = "f0.koven.app.main.d0"
        llvm = framed_result_entry(name)
        self.assertEqual(release.rooted_result_entry(llvm, "app.main", instrumented=True).name, name)
        with self.assertRaises(ValueError):
            release.rooted_result_entry(llvm, "app.main")

        for original, changed in (
            ("  store i64 1102416563, ptr %13, align 8\n", ""),
            ("@__asan_stack_malloc_1(i64 96)", "@__asan_stack_malloc_1(i64 64)"),
            ("  store %koven.enum.t0 %result, ptr %12, align 8", "  store %koven.enum.t0 %result, ptr %13, align 8"),
            ("  %result = call", "  call void @unrelated()\n  %result = call"),
            ("  store i64 1172321806, ptr %13, align 8\n", ""),
            ("  store i8 0, ptr %87, align 1\n", "  store i8 1, ptr %87, align 1\n"),
            ("93:\n  ret i32 %result.status", "93:\n  ret i32 0"),
            ("@koven.drop.t0(%koven.enum.t0 %result)", "@koven.drop.t0(%koven.enum.t0 zeroinitializer)"),
        ):
            with self.subTest(changed=original), self.assertRaises(ValueError):
                release.rooted_result_entry(llvm.replace(original, changed, 1), "app.main", instrumented=True)

    def test_result_wrapper_accepts_display_error_formatter(self):
        name = "f3.koven.main.d37"
        display = "f4.koven.koven.text.ParseError.toString.s121"
        base = display_result_entry(name, display)
        self.assertEqual(release.rooted_result_entry(base, "main").name, name)
        with_drop = base.replace(
            "result.cleanup:\n",
            "result.cleanup:\n  call void @koven.drop.t16(%koven.enum.t16 %result)\n",
        )
        self.assertEqual(release.rooted_result_entry(with_drop, "main").name, name)
        for original, changed in (
            (f"@{display}(ptr %result.error)", f"@{display}(ptr null)"),
            ("  call void @koven.drop.t0(%koven.string.t0 %result.formatted)\n", ""),
            ("toString.s121", "format.s121"),
        ):
            with self.subTest(changed=original), self.assertRaises(ValueError):
                release.rooted_result_entry(base.replace(original, changed), "main")

    def test_catalog_defines_the_error_even_if_all_ir_variants_agree(self):
        name = "f1.koven.app.main.d3"
        parse = display_result_entry(name, "f4.koven.koven.text.ParseError.toString.s121")
        app = display_result_entry(name, "f4.koven.app.AppError.toString.s121").replace("2 x i32", "5 x i64")
        owned = app.replace("result.cleanup:\n", "result.cleanup:\n"
                            "  call void @koven.drop.t16(%koven.enum.t16 %result)\n")
        program = "text_log_summary-project"
        self.assertEqual(release.verify_rooted_entries(owned, owned, owned, "app.main", program), name)
        for label, llvm in (
            (program, app),
            (program, owned.replace("app.AppError", "AppError")),
            (program, owned.replace("[5 x i64]", "[2 x i32]")),
            (program, owned.replace("[4 x i64]", "[9 x i64]")),
            (program, owned.replace("{ %koven.enum.t7 }", "{ %koven.string.t0 }")),
            (program, owned.replace("entry.error.done:", "entry.error.done: br label %result.cleanup")),
            (program, owned.replace("result.cleanup:", "result.cleanup: ret i32 0")),
            (program, framed_result_entry(name)),
            ("z41_std_error_display-project", parse.replace("koven.text.ParseError", "koven.net.NetError")),
            ("z10_main_result_ok-project", parse),
            ("z06_text_lines_split-project", parse),
        ):
            with self.subTest(label=label, llvm=llvm[:150]), self.assertRaisesRegex(ValueError, "entry"):
                release.verify_rooted_entries(llvm, llvm, llvm, "app.main", label)
        for renamed in ("%koven.t15", "%koven.enum.t7"):
            with self.subTest(renamed=renamed), self.assertRaisesRegex(ValueError, "entry"):
                release.verify_rooted_entries(owned, owned, owned.replace(renamed, renamed + "0"), "app.main", program)
        for modified in (owned.replace("result.cleanup:\n  call void", "result.cleanup: ;  call void"),
                         owned.replace("@koven.abort.write", "@koven_abort_write"),
                         owned.replace("@entry.error.prefix", "@entry_error_prefix"),
                         owned.replace("%entry.sigpipe.previous", "%entry_sigpipe_previous")):
            self.assertNotEqual(owned, modified)
            with self.subTest(), self.assertRaisesRegex(ValueError, "entry"):
                release.verify_rooted_entries(owned, owned, modified, "app.main", program)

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
            self.assertEqual((report["probes_total"], report["layouts_total"]), (171, 342))
            with self.assertRaisesRegex(release.ProbeSanitizerGap, "probes_passed=0/171 layouts_passed=0/342"):
                release.require_v1_probe_sanitizers(report)
