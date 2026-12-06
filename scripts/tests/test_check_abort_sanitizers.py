"""Expected language aborts must retain their exact signal, output and entry."""

import json
from hashlib import sha256
from pathlib import Path, PurePosixPath
import sys
import tempfile
import unittest
from zipfile import ZipFile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from check_abort_sanitizers import ASAN_OPTIONS, ROOT, probe_layouts, verify_expected_abort, verify_export
from release_program_sanitizers import bind_sanitizer_zip_members


class AbortSanitizerTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.case = Path(temporary.name)
        self.target = PurePosixPath("/proof/abort-probes/p45_abort_message-single/asan")
        self.env = {"ASAN_OPTIONS": ASAN_OPTIONS}
        self.expected = b"abort: boom\n  at p45_abort_message.ko:1:20\n"

    def test_zip_binds_the_exact_abort_subtree_and_accepts_other_sections(self):
        path = self.case / "sanitizer.zip"
        member = "expected-aborts/abort-probes/p45_abort_message-single/run-asan.stderr"
        members = {member: self.expected, "acceptance.txt": b"ready\n"}
        digests = {name: sha256(data).hexdigest() for name, data in members.items()}

        def bind(extra):
            with ZipFile(path, "w") as archive:
                for name, data in members.items() | extra.items():
                    archive.writestr(name, data)
            bind_sanitizer_zip_members(path, sha256(path.read_bytes()).hexdigest(), digests,
                                       exact_subdirectory="expected-aborts")

        bind({"expected-aborts/": b"", "expected-aborts/abort-probes/": b"", "run-ok-probes/selection.txt": b""})
        with self.assertRaisesRegex(ValueError, "unexpected sanitizer ZIP member: expected-aborts/foreign"):
            bind({"expected-aborts/foreign": b"wrong"})

    def record_run(self, *, exit_status=-6, signal=6, timeout=False, stdout=b"", stderr=None, argv=None, env=None):
        (self.case / "run-asan.command.json").write_text(json.dumps({
            "argv": [str(self.target)] if argv is None else argv, "env": self.env if env is None else env,
        }))
        (self.case / "run-asan.result.json").write_text(json.dumps({
            "exit": exit_status, "signal": signal, "timed_out": timeout,
        }))
        (self.case / "run-asan.stdout").write_bytes(stdout)
        (self.case / "run-asan.stderr").write_bytes(self.expected if stderr is None else stderr)

    def test_original_probes_have_exact_single_and_project_source_positions(self):
        layouts = {label: (entry, stderr) for label, entry, _, stderr in probe_layouts(ROOT / "conformance")}
        self.assertEqual(layouts, {
            "p04_overflow-single": ("main", b"abort: integer overflow in +\n  at p04_overflow.ko:1:44\n"),
            "p04_overflow-project": ("app.main", b"abort: integer overflow in +\n  at src/app/main.ko:2:44\n"),
            "p45_abort_message-single": ("main", self.expected),
            "p45_abort_message-project": ("app.main", b"abort: boom\n  at src/app/main.ko:2:20\n"),
            "v12_convert_abort-single": ("main", b"abort: value out of range for ULong\n  at v12_convert_abort.ko:1:45\n"),
            "v12_convert_abort-project": ("app.main", b"abort: value out of range for ULong\n  at src/app/main.ko:2:45\n"),
            "z17_float_to_int_abort-single": (
                "main", b"abort: value out of range for Int\n  at z17_float_to_int_abort.ko:3:16\n",
            ),
            "z17_float_to_int_abort-project": (
                "app.main", b"abort: value out of range for Int\n  at src/app/main.ko:4:16\n",
            ),
        })

    def test_native_sigabrt_with_exact_output_qualifies(self):
        self.record_run()
        digests = {}
        verify_expected_abort(self.case, "asan", self.target, self.env, self.expected, digests)
        self.assertEqual(set(digests), {
            "run-asan.command.json", "run-asan.result.json", "run-asan.stdout", "run-asan.stderr",
        })

    def test_crash_timeout_and_shell_exit_assume_no_abort_credit(self):
        for exit_status, signal, timeout in (
            (86, None, False), (134, None, False), (-11, 11, False), (-6, 6, True), (-6, 6.0, False),
        ):
            with self.subTest(exit_status=exit_status, timeout=timeout):
                self.record_run(exit_status=exit_status, signal=signal, timeout=timeout)
                with self.assertRaisesRegex(ValueError, "required command or exit"):
                    verify_expected_abort(self.case, "asan", self.target, self.env, self.expected, {})
        (self.case / "run-asan.result.json").write_text('{"timed_out":true,"classification":"timeout"}')
        with self.assertRaisesRegex(ValueError, "required command or exit"):
            verify_expected_abort(self.case, "asan", self.target, self.env, self.expected, {})

    def test_exact_abort_output_rejects_sanitizer_report_extra_stdout_and_wrong_frame(self):
        for stdout, stderr in (
            (b"printed", self.expected),
            (b"", self.expected + b"ERROR: AddressSanitizer: global-buffer-overflow\n"),
            (b"", self.expected.replace(b":1:20", b":1:21")),
            (b"", b"abort: boom\n"),
        ):
            with self.subTest(stdout=stdout, stderr=stderr):
                self.record_run(stdout=stdout, stderr=stderr)
                with self.assertRaisesRegex(ValueError, "exact oracle"):
                    verify_expected_abort(self.case, "asan", self.target, self.env, self.expected, {})

    def test_rejects_wrong_binary_and_disabled_asan(self):
        for changes in ({"argv": [str(self.target.with_name("plain"))]},
                        {"env": {"ASAN_OPTIONS": ASAN_OPTIONS + ":halt_on_error=0"}}):
            with self.subTest(changes=changes):
                self.record_run(**changes)
                with self.assertRaisesRegex(ValueError, "required command or exit"):
                    verify_expected_abort(self.case, "asan", self.target, self.env, self.expected, {})

    def test_export_requires_project_entry_and_actual_helper_marks(self):
        source = b"package app\nfun main(): Unit { error(\"boom\") }\n"
        files = {
            "main.ko": source,
            "functions.txt": b"f1.koven.app.main.d7\nkoven.abort.report\nkoven.abort.write\n",
        }
        raw = b'''target triple = "x86_64-unknown-linux-gnu"

define i32 @main() {
  call void @f1.koven.app.main.d7()
  ret i32 0
}

define void @f1.koven.app.main.d7() #0 {
  call void @koven.abort.report()
  unreachable
}

define internal void @koven.abort.report() #0 {
  call void @koven.abort.write()
  call void @abort()
  unreachable
}

define internal void @koven.abort.write() #0 {
  call i64 @write(i32 2, ptr null, i64 0)
  ret void
}
'''
        marked = raw + b"\nattributes #0 = { sanitize_address }\n"
        instrumented = marked + b'''
@llvm.global_ctors = appending global [1 x { i32, ptr, ptr }] [{ i32, ptr, ptr } { i32 1, ptr @asan.module_ctor, ptr null }]
@__asan_global_abort.prefix = private global i64 1, section "asan_globals"
@__asan_global_abort.location = private global i64 1, section "asan_globals"

define internal void @asan.module_ctor() {
  call void @__asan_init()
  call void @__asan_register_elf_globals()
  ret void
}
'''
        files.update({"raw.ll": raw, "asan.ll": marked, "asan.instrumented.ll": instrumented})
        for filename, data in files.items():
            (self.case / filename).write_bytes(data)
        verify_export(self.case, source, "app.main", {})
        with self.assertRaisesRegex(ValueError, "expected main entry"):
            verify_export(self.case, source, "main", {})
        (self.case / "asan.ll").write_bytes(marked.replace(b"@koven.abort.write() #0", b"@koven.abort.write() #1"))
        with self.assertRaisesRegex(ValueError, "missing sanitize_address on koven.abort.write"):
            verify_export(self.case, source, "app.main", {})
        (self.case / "asan.ll").write_bytes(marked)
        (self.case / "asan.instrumented.ll").write_bytes(instrumented.replace(b"call void @__asan_register_elf_globals()", b""))
        with self.assertRaisesRegex(ValueError, "missing Clang ASan initialization or global registration"):
            verify_export(self.case, source, "app.main", {})
        (self.case / "asan.instrumented.ll").write_bytes(instrumented.replace(b"@__asan_global_abort.location", b"@other"))
        with self.assertRaisesRegex(ValueError, "registration missing actual abort.location bytes"):
            verify_export(self.case, source, "app.main", {})


if __name__ == "__main__":
    unittest.main()
