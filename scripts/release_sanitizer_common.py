"""Shared Linux sanitizer evidence checks for program and probe releases."""

from pathlib import PurePosixPath
import re

from check_native_sanitizers import assert_lsan_entry, function_body
from check_preview_install import load_json
from conformance_expectations import sha256_bytes


LSAN_WORKER_SOURCE = "scripts/native_lsan_entry.c"
LOCAL_VALUE = r'%(?:[-A-Za-z0-9_.$]+|"(?:[^"\\]|\\[0-9A-Fa-f]{2})+")'
DIRECT_INSTRUCTION = rf"^[ \t]+(?:{LOCAL_VALUE} = )?"
DIRECT_CALL = DIRECT_INSTRUCTION + r"(?:(?:tail|musttail|notail) )?call [^\n@]*@"
MEMORY_INTRINSIC = re.compile(DIRECT_CALL + r"llvm\.(memcpy|memmove|memset)\.[.\w]+\(", re.M)
ASAN_MEMORY_CALL = re.compile(DIRECT_CALL + r"__asan_(memcpy|memmove|memset)\(", re.M)
ASAN_REPORT_CALL = re.compile(DIRECT_CALL + r"__asan_report_(?:load|store)(?:\d+|_n)\(", re.M)


def read_command(case, name, digests, sanitizer_options=None):
    status_file = f"{name}.result.json"
    command_file = f"{name}.command.json"
    status_data = (case / status_file).read_bytes()
    command_data = (case / command_file).read_bytes()
    status, command = load_json(status_data), load_json(command_data)
    if (not isinstance(status, dict) or type(status.get("exit")) is not int
            or status["exit"] != 0 or status.get("timed_out") is not False
            or "signal" not in status or status["signal"] is not None):
        raise ValueError(f"{case.name}: {name} did not finish cleanly")
    argv = command.get("argv") if isinstance(command, dict) else None
    if not isinstance(argv, list) or not argv or any(not isinstance(arg, str) for arg in argv):
        raise ValueError(f"{case.name}: {name} is missing argv")
    if sanitizer_options:
        variable, required = sanitizer_options
        env = command.get("env")
        value = env.get(variable) if isinstance(env, dict) else None
        options = value.split(":") if isinstance(value, str) else []
        for option in required:
            key = option.split("=", 1)[0]
            values = [item for item in options if item.split("=", 1)[0] == key]
            if values != [option]:
                raise ValueError(f"{case.name}: {name} does not record {variable} {option}")
    digests[status_file] = sha256_bytes(status_data)
    digests[command_file] = sha256_bytes(command_data)
    return command


def rooted_entry(llvm, entry):
    # Unit must invoke the selected entry and return zero if that call completes.
    try:
        assert_lsan_entry(llvm)
        wrapper = function_body(llvm, "main")
    except AssertionError as error:
        raise ValueError(str(error)) from error
    call = re.fullmatch(
        rf'(?:entry:\n)?  call void @("?)(f[0-9]+\.koven\.{re.escape(entry)}\.d[0-9]+)\1'
        r'\(\)(?: #[0-9]+)?(?:, !dbg ![0-9]+)?\n  ret i32 0(?:, !dbg ![0-9]+)?', wrapper,
    )
    if not call:
        raise ValueError(f"LLVM wrapper does not invoke the expected {entry} entry")
    name = call[2]
    if not re.search(rf'^define (?:internal )?void @("?){re.escape(name)}\1\(\)'
                     r'(?: #[0-9]+)?(?: !dbg ![0-9]+)? \{$', llvm, re.M):
        raise ValueError(f"LLVM Unit entry {entry} does not define void {name}()")
    function_body(llvm, name)
    return name


def canonical_linux_path(value):
    return (isinstance(value, str) and value.startswith("/") and not value.startswith("//")
            and ".." not in PurePosixPath(value).parts and PurePosixPath(value).as_posix() == value)
