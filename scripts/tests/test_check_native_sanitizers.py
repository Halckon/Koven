"""Detection evidence must reject ordinary failure, missing wiring and empty tests."""
import contextlib
import errno
import importlib.util
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
SPEC = importlib.util.spec_from_file_location("sanitizers", ROOT / "scripts/check_native_sanitizers.py")
GATE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GATE)


class ProcessGroupUsageTests(unittest.TestCase):
    GROUP = 73
    PAGE_BYTES = 4096

    def stat(self, group, pages):
        # State is field 3, pgrp is field 5, and RSS is field 24.
        fields = ["S", "1", str(group), *(["0"] * 18), str(pages)]
        return "123 (worker (with spaces)) " + " ".join(fields)

    @contextlib.contextmanager
    def snapshot(self, *entries):
        proc = mock.MagicMock(spec=Path)
        proc.__truediv__.return_value.is_file.return_value = True
        paths = []
        for entry in entries:
            path = mock.Mock(spec=Path)
            if isinstance(entry, Exception):
                path.read_text.side_effect = entry
            else:
                path.read_text.return_value = entry
            paths.append(path)
        proc.glob.return_value = paths
        with mock.patch.object(GATE, "Path", return_value=proc), \
                mock.patch.object(GATE.os, "sysconf", return_value=self.PAGE_BYTES):
            yield proc, paths

    def test_disappearing_pid_does_not_hide_surviving_group_members(self):
        for number in (errno.ENOENT, errno.ESRCH):
            with self.subTest(errno=number), self.snapshot(
                    self.stat(self.GROUP, 3), OSError(number, "process disappeared"),
                    self.stat(self.GROUP + 1, 1000), self.stat(self.GROUP, 5)) as (proc, paths):
                self.assertEqual(GATE.process_group_usage(self.GROUP), (8 * self.PAGE_BYTES, 2))
                proc.glob.assert_called_once_with("[0-9]*/stat")
                for path in paths:
                    path.read_text.assert_called_once_with()

    def test_other_stat_io_errors_are_not_ignored(self):
        for number in (errno.EACCES, errno.EPERM, errno.EIO):
            error = OSError(number, "controlled stat failure")
            with self.subTest(errno=number), self.snapshot(self.stat(self.GROUP, 3), error):
                with self.assertRaises(OSError) as observed:
                    GATE.process_group_usage(self.GROUP)
                self.assertIs(observed.exception, error)

    def test_missing_proc_accounting_is_not_an_empty_group(self):
        with self.snapshot() as (proc, _paths):
            proc.__truediv__.return_value.is_file.return_value = False
            with self.assertRaisesRegex(OSError, "required Linux /proc accounting is unavailable"):
                GATE.process_group_usage(self.GROUP)
            proc.glob.assert_not_called()

    def test_disappearance_outside_one_stat_read_is_not_ignored(self):
        error = ProcessLookupError(errno.ESRCH, "controlled enumeration failure")
        with self.snapshot() as (proc, _paths):
            proc.glob.side_effect = error
            with self.assertRaises(ProcessLookupError) as observed:
                GATE.process_group_usage(self.GROUP)
            self.assertIs(observed.exception, error)

    def test_malformed_stat_is_not_an_empty_group(self):
        for text, error in (("missing fields", IndexError),
                            (self.stat("not-a-group", 3), ValueError),
                            (self.stat(self.GROUP, "not-rss"), ValueError)):
            with self.subTest(stat=text), self.snapshot(text):
                with self.assertRaises(error):
                    GATE.process_group_usage(self.GROUP)

    def test_disappearing_pid_does_not_bypass_remaining_resource_budgets(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            for suffix in ("stdout", "stderr"):
                (directory / f"sample.{suffix}").touch()
            for number in (errno.ENOENT, errno.ESRCH):
                for limits in ({"rss_bytes": 7 * self.PAGE_BYTES}, {"processes": 1}):
                    with self.subTest(errno=number, limits=limits), self.snapshot(
                            self.stat(self.GROUP, 3), OSError(number, "process disappeared"),
                            self.stat(self.GROUP, 5)):
                        observed = {}
                        with self.assertRaisesRegex(GATE.ResourceLimit, "RSS/process count"):
                            GATE.check_limits(directory, "sample", limits, observed, self.GROUP)
                        self.assertEqual(observed["peak_rss_bytes"], 8 * self.PAGE_BYTES)
                        self.assertEqual(observed["peak_processes"], 2)


class NativeSanitizerGateTests(unittest.TestCase):
    def test_output_written_after_last_sample_is_still_budgeted(self):
        import sys
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            go = directory / "go"
            command = [sys.executable, "-c", f"import os,time; from pathlib import Path; "
                       f"p=Path({str(go)!r});\nwhile not p.exists(): time.sleep(.001)\n"
                       "os.write(1,b'x'*4096); os._exit(0)"]
            def finish_during_last_sample(_group):
                go.touch()
                deadline = time.monotonic() + 2
                while (directory / "late.stdout").stat().st_size < 4096:
                    if time.monotonic() > deadline:
                        self.fail("controlled child did not produce final output")
                    time.sleep(.005)
                time.sleep(.05)
                return 0, 0
            with mock.patch.object(GATE, "process_group_usage", side_effect=finish_during_last_sample):
                with self.assertRaises(GATE.ResourceLimit):
                    GATE.run(command, directory, "late", timeout=3,
                             limits={"output_bytes": 1024, "rss_bytes": 1024*1024})

    def test_generated_output_budget_kills_group_and_marks_truncation(self):
        import sys
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            marker = directory / "escaped"
            child = f"import time; from pathlib import Path; time.sleep(.4); Path({str(marker)!r}).touch()"
            parent = (f"import subprocess,sys,time; subprocess.Popen([sys.executable,'-c',{child!r}]); "
                      "sys.stdout.write('x'*100000); sys.stdout.flush(); time.sleep(30)")
            with self.assertRaises(GATE.ResourceLimit):
                GATE.run([sys.executable, "-c", parent], directory, "limited", timeout=2,
                         limits={"output_bytes": 1024, "artifact_bytes": 1000000})
            import json
            result = json.loads((directory / "limited.result.json").read_text())
            self.assertEqual(result["classification"], "resource_limit")
            self.assertTrue(result["truncated"])
            self.assertLessEqual((directory / "limited.stdout").stat().st_size, 1024)
            time.sleep(.5)
            self.assertFalse(marker.exists())

    def test_generated_artifact_limit_and_missing_proc_are_not_success(self):
        import sys
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            command = [sys.executable, "-c", "import time; time.sleep(30)"]
            (directory / "large.ll").write_bytes(b"x" * 4096)
            with self.assertRaises(GATE.ResourceLimit):
                GATE.run(command, directory, "artifact", timeout=2,
                         limits={"output_bytes": 1024, "artifact_bytes": 2048})
            with mock.patch.object(GATE, "process_group_usage", side_effect=OSError("proc unavailable")):
                with self.assertRaisesRegex(OSError, "proc unavailable"):
                    GATE.run(command, directory, "proc", timeout=2,
                             limits={"rss_bytes": 1024, "processes": 16})

    def test_generated_linux_group_budgets_observe_actual_children(self):
        import sys
        if GATE.platform.system() != "Linux":
            self.skipTest("actual /proc group accounting is Linux-only; exercised in Linux CI")
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            command = [sys.executable, "-c", "import subprocess,sys,time; "
                       "subprocess.Popen([sys.executable,'-c','import time; time.sleep(30)']); time.sleep(30)"]
            with self.assertRaises(GATE.ResourceLimit):
                GATE.run(command, directory, "pids", timeout=2, limits={"processes": 1})
            with self.assertRaises(GATE.ResourceLimit):
                GATE.run([sys.executable, "-c", "import time; x=bytearray(32*1024*1024); time.sleep(30)"],
                         directory, "rss", timeout=2, limits={"rss_bytes": 16*1024*1024})

    def test_detector_requires_failure_and_its_exact_category(self):
        report = b"ERROR: AddressSanitizer: heap-buffer-overflow"
        good = subprocess.CompletedProcess([], 86, b"", report)
        GATE.assert_detected(good, "AddressSanitizer", "heap-buffer-overflow")
        for result in (subprocess.CompletedProcess([], 0, b"", report),
                       subprocess.CompletedProcess([], -11, b"", b"Segmentation fault"),
                       subprocess.CompletedProcess([], 86, b"", b"ERROR: AddressSanitizer: SEGV"),
                       subprocess.CompletedProcess([], 86, b"", report + b"-other"),
                       subprocess.CompletedProcess([], 86, b"", b"ERROR: LeakSanitizer: detected memory leaks")):
            with self.subTest(result=result):
                with self.assertRaises(AssertionError):
                    GATE.assert_detected(result, "AddressSanitizer", "heap-buffer-overflow")

    def test_disabled_detector_cannot_report_a_sanitizer_failure(self):
        GATE.assert_disabled(subprocess.CompletedProcess([], -11, b"", b"Segmentation fault"))
        for report in (b"ERROR: AddressSanitizer: SEGV", b"AddressSanitizer:DEADLYSIGNAL"):
            with self.assertRaises(AssertionError):
                GATE.assert_disabled(subprocess.CompletedProcess([], 86, b"", report))

    def test_exact_exporter_test_must_execute_once_without_ignore(self):
        good = f"test {GATE.EXPORT_TEST} ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 5 filtered out;"
        GATE.assert_export_ran(good)
        for text in ("test result: ok. 0 passed; 0 failed; 0 ignored;", "", good.replace("1 passed", "2 passed"),
                     good.replace("0 ignored", "1 ignored"), good.replace(GATE.EXPORT_TEST, "other")):
            with self.subTest(text=text):
                with self.assertRaises(AssertionError):
                    GATE.assert_export_ran(text)

    def test_ir_check_is_scoped_to_the_actual_function(self):
        text = "define void @other() {\n call void @__asan_report_load4(i64 0)\n}\ndefine void @user() {\n ret void\n}\n"
        with self.assertRaises(AssertionError):
            GATE.assert_instrumented(text, "user", "load", True)
        GATE.assert_instrumented(text, "other", "load", True)
        GATE.assert_instrumented(text, "user", "load", False)
        with self.assertRaises(AssertionError):
            GATE.assert_instrumented(text, "missing", "load", False)

    def test_missing_tool_and_timeout_preserve_failure_evidence(self):
        import sys
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            with self.assertRaises(FileNotFoundError):
                GATE.run([str(directory / "missing")], directory, "missing", timeout=1)
            self.assertTrue((directory / "missing.command.json").is_file())
            with self.assertRaises(subprocess.TimeoutExpired):
                GATE.run([sys.executable, "-c", "import time; time.sleep(30)"], directory, "timeout", timeout=0.1)
            self.assertIn('"timed_out": true', (directory / "timeout.result.json").read_text())

    def test_timeout_terminates_child_processes_too(self):
        import sys
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            marker = directory / "escaped-child"
            child = f"import time; from pathlib import Path; time.sleep(0.5); Path({str(marker)!r}).touch()"
            parent = f"import subprocess,sys,time; subprocess.Popen([sys.executable, '-c', {child!r}]); time.sleep(30)"
            with self.assertRaises(subprocess.TimeoutExpired):
                GATE.run([sys.executable, "-c", parent], directory, "tree", timeout=0.2)
            time.sleep(0.6)
            self.assertFalse(marker.exists(), "a timed-out probe must not leave executable descendants")

    def test_pinned_debian_runtime_uses_resource_linux_layout(self):
        # Clang 21 reports a per-target runtime dir even when Debian only ships
        # the older lib/linux archives that its linker falls back to.
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            resource = directory / "lib/clang/21"
            libraries = resource / "lib/linux"
            libraries.mkdir(parents=True)
            archives = [libraries / f"libclang_rt.{name}-x86_64.a" for name in ("asan", "lsan")]
            for archive in archives:
                archive.touch()

            def query(command, *_args):
                reported = {"--print-resource-dir": resource,
                            "--print-runtime-dir": resource / "lib/x86_64-pc-linux-gnu"}
                return subprocess.CompletedProcess(command, 0, f"{reported[command[1]]}\n".encode(), b"")

            with mock.patch.object(GATE, "checked", side_effect=query):
                self.assertEqual(GATE.linux_runtime_archives(directory, "clang"), archives)
                archives[1].unlink()
                with self.assertRaisesRegex(AssertionError, "libclang_rt.lsan-x86_64.a"):
                    GATE.linux_runtime_archives(directory, "clang")

    def test_lsan_diagnostic_never_replaces_original_missing_detection(self):
        detector = GATE.assert_detected
        report = b"ERROR: LeakSanitizer: detected memory leaks\nDirect leak of 4 byte(s) in 1 object(s)\ntarget"
        outcomes = (subprocess.CompletedProcess([], 87, b"read\ndrop\n", report),
                    subprocess.CompletedProcess([], 0, b"read\ndrop\n", b""),
                    OSError("diagnostic spawn failed"), subprocess.TimeoutExpired("diagnostic", 10))
        for outcome in outcomes:
            with self.subTest(outcome=outcome), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary) / "artifacts"
                failures = []

                def checked(_command, output, name, **_kwargs):
                    stdout = {"llvm-version": b"21.1.8", "clang-version": b"clang version 21.1.8"}.get(name, b"")
                    if name == "export-koven":
                        (output / "fixtures").mkdir()
                        (output / "fixtures/expected.stdout").write_bytes(b"read\ndrop\n")
                        for fixture in ("clean", "leak"):
                            (output / f"fixtures/{fixture}.raw.ll").write_text("define i32 @main() {\n ret i32 0\n}\n")
                    return subprocess.CompletedProcess([], 0, stdout, b"")

                def detect(result, name, category):
                    try:
                        detector(result, name, category)
                    except AssertionError as error:
                        failures.append(error)
                        raise

                def execute(_command, _output, name, **_kwargs):
                    if name == "diagnose-leak-lsan":
                        if isinstance(outcome, Exception):
                            raise outcome
                        return outcome
                    if name in {"run-user-asan", "run-runtime-asan", "run-drop-asan"}:
                        category = "heap-use-after-free" if name == "run-drop-asan" else "heap-buffer-overflow"
                        return subprocess.CompletedProcess([], 86, b"", f"ERROR: AddressSanitizer: {category}\ntarget".encode())
                    # The original leak run remains a missed detection.
                    return subprocess.CompletedProcess([], 0, b"read\ndrop\n", b"")

                with mock.patch.multiple(GATE.platform, system=lambda: "Linux", machine=lambda: "x86_64"), \
                        mock.patch.dict(os.environ, LLVM_SYS_211_PREFIX=temporary), \
                        mock.patch.object(GATE, "checked", side_effect=checked) as builds, \
                        mock.patch.object(GATE, "linux_runtime_archives", return_value=[]), \
                        mock.patch.object(GATE, "fixtures", return_value={name: ("target", "load") for name in GATE.CASES}), \
                        mock.patch.object(GATE, "check_ir"), mock.patch.object(GATE, "assert_export_ran"), \
                        mock.patch.object(GATE, "assert_detected", side_effect=detect), \
                        mock.patch.object(GATE, "run", side_effect=execute) as run:
                    with self.assertRaises(AssertionError) as caught:
                        GATE.check_linux(directory)
                    self.assertEqual(len(failures), 1)
                    self.assertIs(caught.exception, failures[0])
                    diagnoses = [call for call in run.call_args_list if call.args[2] == "diagnose-leak-lsan"]
                    self.assertEqual(len(diagnoses), 1)
                    self.assertEqual(diagnoses[0].kwargs["timeout"], 10)
                    options = diagnoses[0].kwargs["env"]["LSAN_OPTIONS"]
                    self.assertIn("detect_leaks=1", options)
                    for option in ("verbosity=1", "log_threads=1", "log_pointers=1"):
                        self.assertIn(option, options)
                    self.assertNotIn("use_stacks", options)
                    self.assertNotIn("use_registers", options)
                    self.assertFalse((directory / "acceptance.txt").exists())
                    for fixture in ("clean", "leak"):
                        build = [call.args[0] for call in builds.call_args_list
                                 if call.args[2] == f"build-{fixture}-lsan"]
                        self.assertEqual(len(build), 1)
                        self.assertIn("-pthread", build[0])
                        self.assertIn("-Wl,--wrap=main", build[0])
                        self.assertIn(directory / "lsan-entry.c", build[0])
                    self.assertEqual((directory / "lsan-entry.c").read_bytes(),
                                     (ROOT / "scripts/native_lsan_entry.c").read_bytes())

    def test_lsan_adapter_rejects_a_changed_main_abi(self):
        entry = "define i32 @main() {\n ret i32 0\n}\n"
        GATE.assert_lsan_entry(entry)
        for wrong in (entry.replace("@main()", "@main(i32 %argc, ptr %argv)"),
                      entry.replace("define i32", "define void"), entry.replace("@main", "@other"),
                      entry + entry):
            with self.subTest(wrong=wrong):
                with self.assertRaises(AssertionError):
                    GATE.assert_lsan_entry(wrong)

    def test_linux_step_is_required_and_installs_pinned_runtime(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        job = workflow.split("  test:\n", 1)[1].split("  ci-passed:\n", 1)[0]
        self.assertIn("- name: Linux native sanitizer contracts", job)
        step = job.split("- name: Linux native sanitizer contracts", 1)[1].split("      - ", 1)[0]
        self.assertIn("if: runner.os == 'Linux'", step)
        self.assertNotIn("continue-on-error", job)
        self.assertIn("python3 scripts/check_native_sanitizers.py --linux", step)
        self.assertIn('"libclang-rt-21-dev=$version"', (ROOT / "scripts/install_ci_llvm.sh").read_text())
        filters = workflow.split("            rust:\n", 1)[1].split("            frontend:\n", 1)[0]
        for name in ("scripts/check_native_sanitizers.py", "scripts/native_lsan_entry.c",
                     "scripts/tests/test_check_native_sanitizers.py"):
            self.assertIn(f"- '{name}'", filters)


class LsanEntryAdapterTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temporary = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.temporary.cleanup)
        directory = Path(cls.temporary.name)
        oracle = directory / "oracle.c"
        oracle.write_text(r"""
#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static int mode, joined;
static atomic_int calls;
static pthread_t parent;
extern int __wrap_main(void);

int __real_main(void) {
    atomic_fetch_add(&calls, 1);
    if (write(1, "real entry\n", 11) != 11) return 36;
    if (pthread_equal(pthread_self(), parent)) return 31;
    return mode == 3 ? 32 : 0;
}
int probe_create(pthread_t *thread, const pthread_attr_t *attributes,
                 void *(*start)(void *), void *argument) {
    if (mode == 1) {
        if (atomic_load(&calls) != 0) _Exit(37);
        return EAGAIN;
    }
    return pthread_create(thread, attributes, start, argument);
}
int probe_join(pthread_t thread, void **result) {
    if (mode == 2) return EINVAL;
    int status = pthread_join(thread, result);
    joined = status == 0;
    return status;
}
int main(int argc, char **argv) {
    if (argc != 2) return 34;
    mode = atoi(argv[1]);
    parent = pthread_self();
    int status = __wrap_main();
    if (!joined || atomic_load(&calls) != 1) return 33;
    return status;
}
""")
        obj = directory / "entry.o"
        cls.executable = directory / "entry-test"
        for command in (["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-pthread",
                         "-Dpthread_create=probe_create", "-Dpthread_join=probe_join", "-c",
                         ROOT / "scripts/native_lsan_entry.c", "-o", obj],
                        ["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-pthread",
                         oracle, obj, "-o", cls.executable]):
            result = subprocess.run(command, capture_output=True, timeout=30)
            if result.returncode:
                raise AssertionError(f"adapter test build failed: {result.stderr.decode()}")

    def test_real_entry_runs_once_in_worker_with_original_status(self):
        for mode, status in ((0, 0), (3, 32)):
            with self.subTest(status=status):
                result = subprocess.run([self.executable, str(mode)], capture_output=True, timeout=10)
                self.assertEqual(result.returncode, status)
                self.assertEqual(result.stdout, b"real entry\n")
                self.assertEqual(result.stderr, b"")
                if status:
                    with self.assertRaises(AssertionError):
                        GATE.assert_detected(result, "LeakSanitizer", "detected memory leaks")

    def test_thread_failures_cannot_count_as_leak_detection(self):
        for mode, operation in ((1, "pthread_create"), (2, "pthread_join")):
            with self.subTest(operation=operation):
                result = subprocess.run([self.executable, str(mode)], capture_output=True, timeout=10)
                self.assertEqual(result.returncode, 90)
                self.assertIn(f"LSan fixture {operation} failed:".encode(), result.stderr)
                if mode == 1:
                    self.assertEqual(result.stdout, b"", "entry cannot run when thread creation fails")
                with self.assertRaises(AssertionError):
                    GATE.assert_detected(result, "LeakSanitizer", "detected memory leaks")


class ConformanceSanitizerTests(unittest.TestCase):
    def test_requires_all_original_program_and_mode_inputs(self):
        with tempfile.TemporaryDirectory() as temporary:
            export = Path(temporary)
            for program, method in GATE.CONFORMANCE_PROGRAMS.items():
                fixture = ROOT / "conformance/programs" / program
                original = (fixture / "main.ko").read_bytes()
                for mode, source in (("single", original), ("project", b"package app\n" + original)):
                    case = export / f"{program}-{mode}"
                    case.mkdir()
                    (case / "main.ko").write_bytes(source)
                    (case / "expected.txt").write_bytes((fixture / "expected.txt").read_bytes())
                    for name in ("raw.ll", "asan.ll"):
                        (case / name).write_text(name + "\n")
                    package = ".app" if mode == "project" else ""
                    (case / "functions.txt").write_text(f"f7.koven{package}.{method}.s16\n")

            actual = GATE.conformance_identities(export)
            self.assertEqual({row["case"] for row in actual}, {
                "raii_state_machine-single", "raii_state_machine-project",
                "varint_codec-single", "varint_codec-project",
                "word_count-single", "word_count-project",
            })
            project = next(row for row in actual if row["case"] == "varint_codec-project")
            self.assertEqual(project["project_transform"]["target_relpath"], "src/app/main.ko")
            self.assertNotIn("project_toml_sha256", project["project_transform"])
            self.assertEqual(project["project_transform"]["transformed_source_sha256"],
                             project["files"]["main.ko"])
            self.assertEqual(project["asan_witness"], "f7.koven.app.Reader.next.s16")

            case = export / "varint_codec-project"
            for name in ("main.ko", "expected.txt"):
                path = case / name
                original = path.read_bytes()
                with self.subTest(changed=name):
                    path.write_bytes(original + b"\n")
                    with self.assertRaisesRegex(AssertionError, name):
                        GATE.conformance_identities(export)
                    path.write_bytes(original)

            case.rename(export / "duplicate-single")
            with self.assertRaisesRegex(AssertionError, "exactly"):
                GATE.conformance_identities(export)

    def test_both_detectors_require_clean_byte_exact_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            raw = directory / "raw.ll"
            raw.write_text("define i32 @main() {\n  ret i32 0\n}\n")
            marked = directory / "asan.ll"
            adapter = directory / "lsan-entry.c"
            expected = b"line\n"
            clean = subprocess.CompletedProcess([], 0, expected, b"")
            wrong = (subprocess.CompletedProcess([], 0, b"line\r\n", b""),
                     subprocess.CompletedProcess([], 0, expected, b"unexpected\n"),
                     subprocess.CompletedProcess([], 1, expected, b""))

            def check():
                GATE.check_clean_llvm(directory, "case", raw, marked, expected, "clang",
                                      "llvm-symbolizer", {"ASAN_OPTIONS": "detect_leaks=0"}, adapter)

            with mock.patch.object(GATE, "checked") as build, \
                    mock.patch.object(GATE, "run", side_effect=[clean, clean]) as run:
                check()
                asan, lsan = (call.args[0] for call in build.call_args_list)
                self.assertIn("-fsanitize=address", asan)
                self.assertIn(marked, asan)
                self.assertIn("-fsanitize=leak", lsan)
                self.assertIn(raw, lsan)
                self.assertIn(adapter, lsan)
                self.assertEqual([call.args[2] for call in run.call_args_list],
                                 ["run-case-asan", "run-case-lsan"])
            for failure in wrong:
                for results in ([failure, clean], [clean, failure]):
                    with self.subTest(results=results), mock.patch.object(GATE, "checked"), \
                            mock.patch.object(GATE, "run", side_effect=results):
                        with self.assertRaisesRegex(AssertionError, "differs from its independent oracle"):
                            check()


class StaticProviderSelectionContracts(unittest.TestCase):
    def test_resource_provider_export_is_registered_and_linux_consumes_every_case(self):
        # Read-only wiring check; no exporter, sanitizer, mutation or stub execution.
        gate = (ROOT / "scripts/check_native_sanitizers.py").read_text()
        bridge = (ROOT / "crates/lang-codegen/src/native_sanitizer_tests.rs").read_text()
        self.assertIn("mod map_provider {\n", bridge)
        exporter = bridge.split("mod map_provider {\n", 1)[1].split("\n}\n", 1)[0]
        self.assertIn("fn map_provider_resource_histories_export_real_ir()", exporter)
        self.assertIn('for unit in [false, true]', exporter)
        self.assertIn('history_sanitizer_ir(&case, unit)', exporter)
        self.assertIn('assert_eq!(manifest.lines().count(), 12)', exporter)
        self.assertIn('assert_export_ran(provider_export.stdout.decode(), PROVIDER_EXPORT_TEST)', gate)
        self.assertIn('len(labels) != 12 or set(labels) != expected_labels', gate)
        self.assertIn('check_map(output, artifacts, clang, symbolizer, asan_env, lsan_entry)', gate)
        self.assertLess(gate.index('provider-identities.json'), gate.index('    for label in labels:'))


class ConformanceProgramIdentityTests(unittest.TestCase):
    WITNESSES = {
        "raii_state_machine-single": "f4.koven.Session.apply.s27",
        "raii_state_machine-project": "f4.koven.app.Session.apply.s27",
        "varint_codec-single": "f7.koven.Reader.next.s16",
        "varint_codec-project": "f7.koven.app.Reader.next.s16",
        "word_count-single": "f0.koven.countWords.d30",
        "word_count-project": "f0.koven.app.countWords.d30",
    }

    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.export = root / "export"
        self.export.mkdir()
        # These are the function names and layout paths recorded by the rooted exporter.
        for label, witness in self.WITNESSES.items():
            program, mode = label.rsplit("-", 1)
            fixture = ROOT / "conformance/programs" / program
            case = self.export / label
            case.mkdir()
            header = b"package app\n" if mode == "project" else b""
            (case / "main.ko").write_bytes(header + (fixture / "main.ko").read_bytes())
            (case / "expected.txt").write_bytes((fixture / "expected.txt").read_bytes())
            (case / "functions.txt").write_text(witness + "\n")
            (case / "raw.ll").touch()
            (case / "asan.ll").touch()

    def test_rust_exporter_and_identity_gate_register_the_same_programs(self):
        source = (ROOT / "crates/lang-codegen/src/native_sanitizer_tests/conformance.rs").read_text()
        program_loop = source.split("for (name, source, expected) in [", 1)[1].split("]", 1)[0]
        self.assertCountEqual(re.findall(r'program!\("([a-z_]+)"\)', program_loop),
                              GATE.CONFORMANCE_PROGRAMS)

    def test_registered_layouts_use_their_exact_witness(self):
        identities = GATE.conformance_identities(self.export)
        self.assertEqual({row["case"]: row["asan_witness"] for row in identities},
                         self.WITNESSES)

    def test_incomplete_and_unknown_layouts_are_rejected(self):
        case = self.export / "word_count-project"
        parked = case.rename(self.export.parent / case.name)
        with self.assertRaisesRegex(AssertionError, "registered conformance program/mode exports"):
            GATE.conformance_identities(self.export)
        parked.rename(case)
        (self.export / "word_count-unknown").mkdir()
        with self.assertRaisesRegex(AssertionError, "registered conformance program/mode exports"):
            GATE.conformance_identities(self.export)

    def test_wrong_or_duplicate_word_count_witnesses_are_rejected(self):
        definitions = self.export / "word_count-single" / "functions.txt"
        for names in ("f0.koven.main.d30\n", "f0.koven.app.countWords.d30\n",
                      "f0.koven.countWordsExtra.d30\n",
                      "f0.koven.countWords.d30\nf1.koven.countWords.d31\n"):
            with self.subTest(names=names):
                definitions.write_text(names)
                with self.assertRaisesRegex(AssertionError, "word_count-single: expected one emitted countWords"):
                    GATE.conformance_identities(self.export)


if __name__ == "__main__":
    unittest.main()
