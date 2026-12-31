"""Validate original run_ok probe batches for the Linux sanitizer release gate."""

from collections import Counter
from pathlib import Path, PurePosixPath
import re
from typing import NamedTuple

from check_generated_owners import Failure as CargoArtifactError, test_binary
from check_native_sanitizers import assert_export_ran, assert_lsan_entry, function_body
from check_preview_install import load_json
from conformance_catalogs import POST_BASELINE_PROBES
from conformance_expectations import load_expectations, parse_tsv_matrix, sha256_bytes
from conformance_runner import build_project_source
from release_sanitizer_common import (
    ASAN_MEMORY_CALL, ASAN_REPORT_CALL, DIRECT_CALL, DIRECT_INSTRUCTION, LOCAL_VALUE, LSAN_WORKER_SOURCE,
    MEMORY_INTRINSIC, canonical_linux_path, read_command, rooted_entry,
)

FROZEN_BASELINE_SHA256 = "b75deee477fca8b27f26b361753311c9be1dec00fbc707feeb7bf2af43bd15d0"
FROZEN_PROBE_CLASSIFICATION_SHA256 = "e618cc89b5430921d3985cdd02e8e20af3130de7fd9c8c9b38b6037cbff14ae2"
RUN_OK_EXPORT_TEST = "native_sanitizer_tests::conformance::v1_run_ok_probe_batch_exports_verified_ir"
RUN_OK_BATCH = "run-ok-probes"
BUILD_RUN_OK_EXPORTER = (
    "bash", "scripts/run_codegen_default_tests.sh", "--offline", "--no-run", "--message-format=json",
)
USER_DEFINITION = re.compile(r'^define [^@\n]+@"?(f\d+\.[^"\s(]+)"?\(', re.M)
DIRECT_ACCESS = re.compile(DIRECT_INSTRUCTION + r"(?:load|store|atomicrmw|cmpxchg)\s[^\n]*$", re.M)
PREDECESSOR_COMMENT = re.compile(r"^([\w.$-]+:) +; preds = [^\n]*$")
ATTRIBUTE_GROUP = re.compile(r"^attributes #(\d+) = \{ ([^\n]*) \}$", re.M)
ATTRIBUTE_REF = re.compile(r" #(\d+)(?= \{$|$)")
LOCAL_ALLOCA = re.compile(rf"^  ({LOCAL_VALUE}) = alloca ([^ ,]+), align (\d+)$", re.M)
LOCAL_ACCESS = re.compile(
    rf"^  (?:{LOCAL_VALUE} = load ([^ ,]+),|store ([^ ,]+) [^\n]*,)"
    rf" ptr ({LOCAL_VALUE}), align (\d+)$"
)
RANGE_SOURCE = "crates/lang-std/koven/algorithms/ranges.ko"
TEXT_SOURCE = "crates/lang-std/koven/text/text.ko"
RANGE_PROBES = frozenset({
    "y01_import_take_for_sum", "y03_method_take_for", "y04_take_for_println",
    "y05_take_borrow_val_call", "y06_take_borrow_val_for",
})
TEXT_SEGMENTATION_PROBE = "z06_text_lines_split"
STANDARD_PROBE_INPUTS = {
    "ranges.ko": (RANGE_SOURCE, RANGE_PROBES),
    "text.ko": (
        TEXT_SOURCE,
        frozenset({
            TEXT_SEGMENTATION_PROBE,
            "z31_text_search_trim",
            "z32_build_string",
            "z41_std_error_display",
        }),
    ),
    # SPEC-0884：v0.55/v0.56 标准库探针，输入与 CLI 授权的同一份源码。
    "path.ko": ("crates/lang-std/koven/io/path.ko", frozenset({"z07_io_path_join", "z12_stderr_write"})),
    "stderr.ko": ("crates/lang-std/koven/io/stderr.ko", frozenset({"z12_stderr_write"})),
    # SPEC-1594：stderr.info() 用 file 源声明的 StreamInfo/StreamKind，随导出核对同一份源码。
    "file.ko": ("crates/lang-std/koven/io/file.ko", frozenset({"z12_stderr_write"})),
    # SPEC-1034：net.ko import koven.time，time.ko 又 import koven.math；net 探针随导出核对这两份源。
    "math.ko": (
        "crates/lang-std/koven/math/math.ko",
        frozenset({"z13_math_basics", "z42_net_listener_loopback", "z44_net_borrowed_addr_before_close"}),
    ),
    # SPEC-0953：内建 Pair 的标准源，与 CLI 授权的同一份源码。
    "pair.ko": ("crates/lang-std/koven/core/pair.ko", frozenset({"s02_pair_builtin", "s03_to_pair"})),
    # SPEC-0963：p27_thread 显式 import koven.concurrent.*，需随导出核对同一份标准源。
    "concurrent.ko": ("crates/lang-std/koven/concurrent/concurrent.ko", frozenset({"p27_thread"})),
    # SPEC-0997：koven.net 探针，输入与 CLI 授权的同一份源码。
    "net.ko": (
        "crates/lang-std/koven/net/net.ko",
        frozenset({"z42_net_listener_loopback", "z44_net_borrowed_addr_before_close"}),
    ),
    "time.ko": (
        "crates/lang-std/koven/time/time.ko",
        frozenset({"z42_net_listener_loopback", "z44_net_borrowed_addr_before_close"}),
    ),
}
STANDARD_INPUT_SOURCES = tuple(path for path, _ in STANDARD_PROBE_INPUTS.values())
FIXED_STACK_PROBES = frozenset({
    # SPEC-0953 增补 p03b、s02、s03、z16、z18、z25：本机 LLVM 21.1.8 试跑确认其用户 ASan 见证只落在固定栈槽。
    "e02_enum_when_stmt_println",
    "e03_enum_when_bool_val",
    "p03_long_uint",
    "p03b_byte_literal_cmp",
    "p05_double",
    "p06_char",
    "p07_while_var",
    "p10_generic_fn",
    "p11_interface_bound",
    "p13_value_class_copy",
    "p14c_nullable_int",
    "p33_range_in",
    "p34_for_range",
    "p35_value_eq",
    "p36_conversion",
    "p37_is_generic_case",
    "p48_nested_loops_break",
    "q12_companion_const",
    "q13_if_expr_value",
    "q14_when_subjectless",
    "q16_interface_static",
    "q18_value_class_generic",
    "s01_result_builtin",
    "s02_pair_builtin",
    "s03_to_pair",
    "t07_short_circuit_plain",
    "v01_assign_unit_value",
    "v05_range_in",
    "v06_for_range_sum",
    "v07_range_max",
    "v08_long_range",
    "v09_reverse_empty",
    "v11_convert_ok",
    "v13_while_nullable_int",
    "v17_convert_in_loop",
    "v19_stmt_when_mixed",
    "v23_nested_range_break",
    "z09_named_destructure",
    "z10_main_result_ok",
    "z16_float_integer_conversion",
    "z18_char_code_points",
    "z25_float_arith",
    TEXT_SEGMENTATION_PROBE,
})
DEFINITION_ATTRIBUTE_REF = re.compile(r" #(\d+)(?=(?: !dbg !\d+)? \{$)")
STACK_INSTRUCTION_DEBUG = re.compile(r", !dbg ![0-9]+(?=(?:, !prof ![0-9]+)?$)", re.M)
STACK_ASAN_BLOCK = re.compile(r"^([\w.$-]+):[ \t]*(?:;[^\n]*)?\n", re.M)
STACK_ASAN_CAST = re.compile(rf"^  ({LOCAL_VALUE}) = ptrtoint ptr ({LOCAL_VALUE}) to i64$", re.M)
STACK_ASAN_BRANCH = re.compile(
    rf"^  br i1 ({LOCAL_VALUE}|true|false), label ({LOCAL_VALUE}), label ({LOCAL_VALUE})(?:, !prof !\d+)?\Z", re.M,
)
STACK_ASAN_JUMP = re.compile(rf"^  br label ({LOCAL_VALUE})\Z", re.M)
STACK_ASAN_REPORT = re.compile(
    rf"  call void @__asan_report_(load|store)(?:\d+|_n)"
    rf"\(i64 ({LOCAL_VALUE})(?:, i64 \d+)?\)(?: #\d+)?\n  unreachable",
)

BARE_USER_FUNCTION = r"f[0-9]+\.koven\.[-A-Za-z0-9_.$]+"
ROOTED_ENTRY_CALL = re.compile(
    rf'{DIRECT_CALL}(?P<quote>"?)(?P<callee>{BARE_USER_FUNCTION})(?P=quote)\(', re.M,
)
TEXT_SEGMENTATION_CALL = re.compile(
    rf'{DIRECT_CALL}(?P<quote>"?)(f\d+\.koven\.koven\.text\.'
    r'(lines|split|parseLong)\.d\d+)(?P=quote)\(', re.M,
)
RESULT_RETURN_TYPE = r"%koven\.enum\.t[0-9]+"
# The frozen source catalogs select the formatter, payload and cleanup independently of the IR.
RESULT_ERRORS = {
    "z10_main_result_ok": (None, "[3 x i64]", True),
    "z41_std_error_display": ("koven.text.ParseError", "[2 x i32]", False),
    "z42_net_listener_loopback": ("koven.net.NetError", "[1 x i64]", True),
    "z44_net_borrowed_addr_before_close": ("koven.net.NetError", "[1 x i64]", True),
    "text_pipeline_v2": ("koven.text.ParseError", "[2 x i32]", False),
    "net_listener_lifecycle": ("koven.net.NetError", "[1 x i64]", True),
    "text_log_summary": ("AppError", "[5 x i64]", True),
}
RESULT_ASAN_NUMBER = r"%[0-9]+"
RESULT_ASAN_SHADOW = re.compile(
    rf"^  (?P<address>{RESULT_ASAN_NUMBER}) = ptrtoint ptr (?P<pointer>{LOCAL_VALUE}) to i64\n"
    rf"  (?P<index>{RESULT_ASAN_NUMBER}) = lshr i64 (?P=address), 3\n"
    rf"  (?P<mapping>{RESULT_ASAN_NUMBER}) = add i64 (?P=index), 2147450880\n"
    rf"  (?P<shadow_ptr>{RESULT_ASAN_NUMBER}) = inttoptr i64 (?P=mapping) to ptr\n"
    rf"  (?P<shadow>{RESULT_ASAN_NUMBER}) = load i8, ptr (?P=shadow_ptr), align 1\n"
    rf"  (?P<test>{RESULT_ASAN_NUMBER}) = icmp ne i8 (?P=shadow), 0\Z",
    re.M,
)
RESULT_SIGPIPE_TAIL = (
    r"  %entry\.sigpipe\.previous = call ptr @signal\(i32 13, ptr inttoptr \(i64 1 to ptr\)\)\n"
    r"  %entry\.sigpipe\.address = ptrtoint ptr %entry\.sigpipe\.previous to i64\n"
    r"  %entry\.sigpipe\.failed = icmp eq i64 %entry\.sigpipe\.address, -1\n"
    r"  br i1 %entry\.sigpipe\.failed, label %entry\.error\.done, label %entry\.error\.write"
)
RESULT_ERROR_TAIL = re.compile(
    r"  %result\.error\.value = load (?P<string>%koven\.string\.t[0-9]+), ptr %result\.error, align 8\n"
    r"  %result\.text\.bytes = extractvalue (?P=string) %result\.error\.value, 0\n"
    r"  %result\.text\.length = extractvalue (?P=string) %result\.error\.value, 1\n"
    + RESULT_SIGPIPE_TAIL
)


class ResultEntry(NamedTuple):
    name: str
    carrier: str
    payload: str
    formatter: str | None
    string: str
    drops_carrier: bool
    error: str
    field: str


def result_error_layout(llvm, wrapper, string, payload):
    """Check the concrete single-field Err projection that the wrapper actually reads."""
    def definition(symbol):
        definitions = re.findall(rf"^{re.escape(symbol)} = type \{{ (.+) \}}$", llvm, re.M)
        if len(definitions) != 1:
            raise ValueError(f"Result entry requires one definition of {symbol}")
        return definitions[0]

    error = re.search(r"^  %result\.error = getelementptr inbounds nuw (%koven\.t[0-9]+),", wrapper, re.M)
    if not error or definition(string) != "ptr, i64, i64":
        raise ValueError("Result entry has an invalid error projection or String representation")
    field = definition(error[1])
    if payload == "[3 x i64]":
        valid = field == string
    elif payload == "[1 x i64]":
        valid = field == "ptr"
    else:
        nested = {"[2 x i32]": "i32, [1 x i32]", "[5 x i64]": "i32, [4 x i64]"}
        valid = re.fullmatch(RESULT_RETURN_TYPE, field) and definition(field) == nested.get(payload)
    if not valid:
        raise ValueError("Result entry Err field does not match the carrier layout")
    return error[1], field


def result_drop_line(carrier):
    return f"  call void @koven.drop.{carrier.removeprefix('%koven.enum.')}({carrier} %result)\n"


def rooted_result_entry(llvm, entry, *, instrumented=False):
    # Match the source entry selected by the no-argument C wrapper, not an unused definition.
    try:
        assert_lsan_entry(llvm)
    except AssertionError as error:
        raise ValueError(str(error)) from error
    wrapper = function_body(llvm, "main")
    calls = list(ROOTED_ENTRY_CALL.finditer(wrapper))
    if len(calls) not in (1, 2):
        raise ValueError(f"LLVM wrapper does not invoke the expected {entry} entry")
    name = calls[0]["callee"]
    if not re.fullmatch(rf"f[0-9]+\.koven\.{re.escape(entry)}\.d[0-9]+", name):
        raise ValueError(f"LLVM wrapper does not invoke the expected {entry} entry")
    symbol = f'{calls[0]["quote"]}{re.escape(name)}{calls[0]["quote"]}'
    call = re.fullmatch(
        rf"  %result = call (?P<carrier>{RESULT_RETURN_TYPE}) @{symbol}"
        rf"\(\)(?: #[0-9]+)?(?:, !dbg ![0-9]+)?",
        wrapper[calls[0].start():].splitlines()[0],
    )
    if call is None:
        raise ValueError(f"LLVM wrapper does not invoke the expected {entry} entry")
    display = None
    display_name = None
    if len(calls) == 2:
        display_name = calls[1]["callee"]
        if not re.fullmatch(r"f[0-9]+\.koven\.[-A-Za-z0-9_.$]+\.toString\.[sd][0-9]+", display_name):
            raise ValueError(f"LLVM wrapper does not invoke the expected {entry} entry")
        display_symbol = f'{calls[1]["quote"]}{re.escape(display_name)}{calls[1]["quote"]}'
        display_call = re.fullmatch(
            rf"  %result\.formatted = call (?P<string>%koven\.string\.t[0-9]+) @{display_symbol}"
            r"\(ptr %result\.error\)(?: #[0-9]+)?(?:, !dbg ![0-9]+)?",
            wrapper[calls[1].start():].splitlines()[0],
        )
        if display_call is None or not re.search(
                rf'^define (?:internal )?{re.escape(display_call["string"])} @{display_symbol}'
                rf'\(ptr {LOCAL_VALUE}\)(?: #[0-9]+)?(?: !dbg ![0-9]+)? \{{$', llvm, re.M):
            raise ValueError(f"LLVM wrapper does not invoke the expected {entry} entry")
        function_body(llvm, display_name)
        display = (display_call[0], display_call["string"])
    body = function_body(llvm, name)
    carrier = call["carrier"]
    return_type = re.escape(carrier)
    signatures = re.findall(
        rf'^define (?:internal )?([^@\n ]+) @("?)'
        rf'{re.escape(name)}\2\(\)(?: #[0-9]+)?(?: !dbg ![0-9]+)? \{{$',
        llvm, re.M,
    )
    returns = re.findall(r"^  ret ([^ \n]+)", body, re.M)
    payload_type = r"\[[0-9]+ x i(?:8|16|32|64)\]" if display is not None else r"\[3 x i64\]"
    types = re.findall(rf"^{return_type} = type \{{ i32, ({payload_type}) \}}$", llvm, re.M)
    if ([ty for ty, _ in signatures] != [carrier] or len(types) != 1
            or not returns or any(ty != carrier for ty in returns)):
        raise ValueError(f"LLVM Result entry {entry} does not define and return {carrier}")
    prefix, *labeled = STACK_ASAN_BLOCK.split(wrapper)
    blocks = dict(zip(labeled[::2], labeled[1::2], strict=True))
    if (prefix or len(blocks) * 2 != len(labeled)
            or not result_entry_flow(blocks, call[0], carrier, instrumented=instrumented, display=display)):
        raise ValueError(f"LLVM Result entry {entry} does not consume its returned tag and status")
    string = display[1] if display else RESULT_ERROR_TAIL.search(wrapper)["string"]
    error, field = result_error_layout(llvm, wrapper, string, types[0])
    drops_carrier = blocks["result.cleanup"].startswith(result_drop_line(carrier))
    return ResultEntry(name, carrier, types[0], display_name, string, drops_carrier, error, field)


def result_entry_flow(blocks, call, carrier, *, instrumented, display=None):
    # Support both String Err wrappers (z10) and Display.toString() Err wrappers (z41/z42/z44).
    named_blocks = {"entry", "result.err", "result.cleanup", "entry.error.write", "entry.error.done"}
    extra = blocks.keys() - named_blocks
    if (not named_blocks <= blocks.keys()
            or (extra and not instrumented) or any(not re.fullmatch(r"[0-9]+", name) for name in extra)):
        return False
    # Current exporters keep the Err payload owner in the entry block, so ASan gives it a fixed frame slot.
    frame = result_asan_frame(blocks) if instrumented else None
    call_text = frame["call_text"] if frame else blocks["entry"].rstrip()
    # Clang may zero a dynamic stack bookkeeping slot. Older exporters also set stdout SIGPIPE.
    stack_slot = (
        r"(?:  (?P<asan_slot>%[0-9]+) = alloca i64, align 32\n"
        r"  store i64 0, ptr (?P=asan_slot), align 8\n)?"
    ) if instrumented and not frame else ""
    owner = "" if frame else (
        rf"(?P<owner>  %result\.payload\.owner = alloca {re.escape(carrier)}, align 8\n)?"
    )
    stdout_sigpipe = (
        r"(?:  %entry\.stdout\.sigpipe = call ptr @signal\(i32 13, ptr inttoptr \(i64 1 to ptr\)\)\n)?"
    )
    entry = "\n".join((
        call,
        f"  %result.tag = extractvalue {carrier} %result, 0",
        "  %result.is_err = icmp eq i32 %result.tag, 1",
        "  br i1 %result.is_err, label %result.err, label %result.cleanup",
    ))
    entry_flow = re.fullmatch(stack_slot + owner + stdout_sigpipe + re.escape(entry), call_text)
    if entry_flow is None:
        return False

    error_write = (
        r"  call void @koven\.abort\.write\(ptr @entry\.error\.prefix, i64 7\)\n"
        r"  call void @koven\.abort\.write\(ptr %result\.text\.bytes, i64 %result\.text\.length\)\n"
        r"  call void @koven\.abort\.write\(ptr @entry\.error\.newline, i64 1\)\n"
        r"  %[0-9]+ = call ptr @signal\(i32 13, ptr %entry\.sigpipe\.previous\)\n"
        r"  br label %entry\.error\.done"
    )
    expected_done = "  br label %result.cleanup"
    if display is not None:
        string_type = display[1]
        expected_done = (
            f"  call void @koven.drop.{string_type.removeprefix('%koven.string.')}"
            f"({string_type} %result.formatted)\n"
            + expected_done
        )
    if (not re.fullmatch(error_write, blocks["entry.error.write"].rstrip())
            or blocks["entry.error.done"].rstrip() != expected_done):
        return False

    drop_line = result_drop_line(carrier)
    status_line = "  %result.status = zext i1 %result.is_err to i32\n"
    cleanup = blocks["result.cleanup"].rstrip()
    if cleanup.startswith(drop_line + status_line):
        cleanup_prefix = drop_line + status_line
    elif display is not None and cleanup.startswith(status_line):
        cleanup_prefix = status_line
    else:
        return False
    if frame:
        epilogue = result_asan_frame_exit(blocks, cleanup.removeprefix(cleanup_prefix), frame)
        if epilogue is None:
            return False
        frame_blocks = frame["blocks"] | epilogue
    else:
        asan_slot = entry_flow["asan_slot"] if instrumented else None
        unpoison = (
            r"  (?P<address>%[0-9]+) = ptrtoint ptr %[0-9]+ to i64\n"
            rf"  (?P<start>%[0-9]+) = load i64, ptr {re.escape(asan_slot)}, align 8\n"
            r"  call void @__asan_allocas_unpoison\(i64 (?P=start), i64 (?P=address)\)\n"
        ) if asan_slot else ""
        if not re.fullmatch(re.escape(cleanup_prefix) + unpoison + r"  ret i32 %result\.status", cleanup):
            return False
        frame_blocks = set()
    error_names = ("result.err", *sorted(extra - frame_blocks))
    error_blocks = {name: blocks[name].rstrip() for name in error_names}
    hoisted = frame is not None or entry_flow["owner"] is not None
    return result_error_flow(error_blocks, carrier, hoisted=hoisted,
                             slot=frame["slot"] if frame else None, display=display)


def result_asan_frame(blocks):
    # ASan's static frame for the hoisted payload owner: optional fake stack, real stack fallback, frame header.
    def number(name):
        return rf"(?P<{name}>{RESULT_ASAN_NUMBER})"

    def label(name):
        return rf"label %(?P<{name}>[0-9]+)"

    start = re.fullmatch(
        r"  %asan_local_stack_base = alloca i64, align 8\n"
        rf"  {number('flag')} = load i32, ptr @__asan_option_detect_stack_use_after_return, align 4\n"
        rf"  {number('enabled')} = icmp ne i32 (?P=flag), 0\n"
        rf"  br i1 (?P=enabled), {label('fake_block')}, {label('join_block')}",
        blocks["entry"].rstrip(),
    )
    if start is None:
        return None
    fake_block, join_block = start["fake_block"], start["join_block"]
    fake = re.fullmatch(
        rf"  {number('fake')} = call i64 @__asan_stack_malloc_[0-9]+\(i64 (?P<size>[0-9]+)\)\n"
        rf"  br label %{join_block}",
        blocks.get(fake_block, "").rstrip(),
    )
    if fake is None:
        return None
    join = re.fullmatch(
        rf"  {number('base')} = phi i64 \[ 0, %entry \], \[ {fake['fake']}, %{fake_block} \]\n"
        rf"  {number('missing')} = icmp eq i64 (?P=base), 0\n"
        rf"  br i1 (?P=missing), {label('real_block')}, {label('frame_block')}",
        blocks.get(join_block, "").rstrip(),
    )
    if join is None:
        return None
    real_block, frame_block = join["real_block"], join["frame_block"]
    real = re.fullmatch(
        rf"  %MyAlloca = alloca i8, i64 {fake['size']}, align 32\n"
        rf"  {number('real')} = ptrtoint ptr %MyAlloca to i64\n"
        rf"  br label %{frame_block}",
        blocks.get(real_block, "").rstrip(),
    )
    if real is None:
        return None
    header = re.match(
        rf"  {number('top')} = phi i64 \[ {join['base']}, %{join_block} \], \[ {real['real']}, %{real_block} \]\n"
        r"  store i64 (?P=top), ptr %asan_local_stack_base, align 8\n"
        rf"  {number('slot_at')} = add i64 (?P=top), [0-9]+\n"
        rf"  {number('slot')} = inttoptr i64 (?P=slot_at) to ptr\n"
        rf"  {number('header')} = inttoptr i64 (?P=top) to ptr\n"
        r"  store i64 1102416563, ptr (?P=header), align 8\n"
        rf"  {number('name_at')} = add i64 (?P=top), 8\n"
        rf"  {number('name')} = inttoptr i64 (?P=name_at) to ptr\n"
        r"  store i64 ptrtoint \(ptr @___asan_gen_stack(?:\.[0-9]+)? to i64\), ptr (?P=name), align 8\n"
        rf"  {number('function_at')} = add i64 (?P=top), 16\n"
        rf"  {number('function')} = inttoptr i64 (?P=function_at) to ptr\n"
        r"  store i64 ptrtoint \(ptr @main to i64\), ptr (?P=function), align 8\n"
        rf"  {number('shadow_at')} = lshr i64 (?P=top), 3\n"
        rf"  {number('shadow')} = add i64 (?P=shadow_at), 2147450880\n",
        blocks.get(frame_block, ""),
    )
    if header is None:
        return None
    body = blocks[frame_block]
    end = result_asan_shadow_stores(body, header.end(), header["shadow"])
    if end is None or end == header.end():
        return None
    return {
        "blocks": {fake_block, join_block, real_block, frame_block},
        "call_text": body[end:].rstrip(),
        "base": join["base"], "header": header["header"], "shadow": header["shadow"], "slot": header["slot"],
    }


def result_asan_shadow_stores(body, position, shadow):
    # Consume consecutive frame shadow writes (poison on entry, unpoison on exit) at constant offsets.
    store = re.compile(
        rf"  (?P<at>{RESULT_ASAN_NUMBER}) = add i64 {re.escape(shadow)}, [0-9]+\n"
        rf"  (?P<pointer>{RESULT_ASAN_NUMBER}) = inttoptr i64 (?P=at) to ptr\n"
        r"  store i(?:8|16|32|64) -?[0-9]+, ptr (?P=pointer), align 1\n"
    )
    while (match := store.match(body, position)) is not None:
        position = match.end()
    return position


def result_asan_frame_exit(blocks, tail, frame):
    # Retire the frame header, then release the fake stack or clear the real-stack shadow before returning.
    split = re.fullmatch(
        rf"  store i64 1172321806, ptr {re.escape(frame['header'])}, align 8\n"
        rf"  (?P<fake>{RESULT_ASAN_NUMBER}) = icmp ne i64 {re.escape(frame['base'])}, 0\n"
        r"  br i1 (?P=fake), label %(?P<fake_exit>[0-9]+), label %(?P<real_exit>[0-9]+)",
        tail,
    )
    if split is None:
        return None
    fake_exit, real_exit = split["fake_exit"], split["real_exit"]
    exits = []
    for name in (fake_exit, real_exit):
        body = blocks.get(name, "")
        end = result_asan_shadow_stores(body, 0, frame["shadow"])
        if end is None or end == 0:
            return None
        exits.append(body[end:].rstrip())
    base = re.escape(frame["base"])
    release = (
        rf"(?:  (?P<flag_at>{RESULT_ASAN_NUMBER}) = add i64 {base}, [0-9]+\n"
        rf"  (?P<flag_ptr>{RESULT_ASAN_NUMBER}) = inttoptr i64 (?P=flag_at) to ptr\n"
        rf"  (?P<flag>{RESULT_ASAN_NUMBER}) = load i64, ptr (?P=flag_ptr), align 8\n"
        rf"  (?P<flag_byte>{RESULT_ASAN_NUMBER}) = inttoptr i64 (?P=flag) to ptr\n"
        r"  store i8 0, ptr (?P=flag_byte), align 1\n"
        rf"|  call void @__asan_stack_free_[0-9]+\(i64 {base}, i64 [0-9]+\)\n)"
        r"  br label %(?P<done>[0-9]+)"
    )
    fake = re.fullmatch(release, exits[0])
    if fake is None or exits[1] != f"  br label %{fake['done']}":
        return None
    done = fake["done"]
    if blocks.get(done, "").rstrip() != "  ret i32 %result.status" or len({fake_exit, real_exit, done}) != 3:
        return None
    return {fake_exit, real_exit, done}


def result_asan_guard(blocks, name, direction, size, seen):
    # Follow the fast check, matching slow shadow-byte comparison, and its fatal report.
    body = blocks.get(name, "")
    fast = STACK_ASAN_BRANCH.search(body)
    if fast is None:
        return None
    shadow = RESULT_ASAN_SHADOW.search(body[:fast.start()].rstrip())
    condition, slow_name, success = (value.removeprefix("%") for value in fast.groups())
    if shadow is None or "%" + condition != shadow["test"]:
        return None
    slow_name_body = blocks.get(slow_name, "")
    slow = STACK_ASAN_BRANCH.search(slow_name_body)
    if slow is None:
        return None
    address, shadow_byte = shadow["address"], shadow["shadow"]
    slow_prefix = (
        rf"  (?P<offset>{RESULT_ASAN_NUMBER}) = and i64 {address}, 7\n"
        rf"  (?P<byte>{RESULT_ASAN_NUMBER}) = trunc i64 (?P=offset) to i8\n"
        rf"  {re.escape(slow[1])} = icmp sge i8 (?P=byte), {shadow_byte}\n"
    )
    report = slow[2].removeprefix("%")
    guard_blocks = {name, slow_name, report}
    diagnostic = (
        rf"  call void @__asan_report_{direction}_n\(i64 {address}, i64 {size}\)"
        r"(?: #[0-9]+)?\n  unreachable"
    )
    if (len(guard_blocks) != 3 or guard_blocks & seen or success in guard_blocks | seen
            or slow[3] != "%" + success or success not in blocks
            or not re.fullmatch(slow_prefix, slow_name_body[:slow.start()])
            or not re.fullmatch(diagnostic, blocks.get(report, ""))):
        return None
    seen.update(guard_blocks)
    return shadow["pointer"], success


def result_asan_access(blocks, name, direction, size, seen):
    first = result_asan_guard(blocks, name, direction, size, seen)
    if first is None:
        return None
    pointer, end_check = first
    last = result_asan_guard(blocks, end_check, direction, size, seen)
    if last is None:
        return None
    last_pointer, access = last
    # The second shadow check must guard the last byte of the same aggregate access.
    end_address = (
        rf"^  (?P<base>{RESULT_ASAN_NUMBER}) = ptrtoint ptr {re.escape(pointer)} to i64\n"
        rf"  (?P<end>{RESULT_ASAN_NUMBER}) = add i64 (?P=base), {size - 1}\n"
        rf"  {re.escape(last_pointer)} = inttoptr i64 (?P=end) to ptr$"
    )
    return (pointer, access) if re.search(end_address, blocks[name], re.M) else None


def result_error_flow(blocks, carrier, *, hoisted=False, slot=None, display=None):
    def payload(pointer):
        ptr = re.escape(pointer)
        align = r"(?:1|2|4|8)" if display is not None else "8"
        return (
            rf"  store {re.escape(carrier)} %result, ptr {ptr}, align {align}\n"
            rf"  %result\.payload = getelementptr inbounds nuw {re.escape(carrier)}, ptr {ptr}, i32 0, i32 1\n"
            r"  %result\.error = getelementptr inbounds nuw %koven\.t[0-9]+, ptr %result\.payload, i32 0, i32 0\n"
        )

    if display is None:
        tail = RESULT_ERROR_TAIL
    else:
        display_call, string_type = display
        tail = re.compile(
            re.escape(display_call) + "\n"
            + rf"  %result\.text\.bytes = extractvalue {re.escape(string_type)} %result\.formatted, 0\n"
            + rf"  %result\.text\.length = extractvalue {re.escape(string_type)} %result\.formatted, 1\n"
            + RESULT_SIGPIPE_TAIL
        )

    if len(blocks) == 1:
        original = "" if hoisted else rf"  %result\.payload\.owner = alloca {re.escape(carrier)}, align 8\n"
        return re.fullmatch(original + payload("%result.payload.owner") + tail.pattern,
                            blocks["result.err"]) is not None

    seen = set()
    store = result_asan_access(blocks, "result.err", "store", 32, seen)
    if store is None:
        return False
    pointer, store_block = store
    if (slot is not None and pointer != slot) or not re.match(payload(pointer), blocks[store_block]):
        return False
    load = result_asan_access(blocks, store_block, "load", 24, seen)
    if load is None:
        return False
    pointer, load_block = load
    return (pointer == "%result.error" and seen | {load_block} == blocks.keys()
            and tail.fullmatch(blocks[load_block]) is not None)


def fixed_stack_accesses(body, operations):
    """Count same-type accesses to single, unescaped allocas with matching alignment."""
    if "llvm.stackrestore" in body:
        return 0
    allocations = {slot: (type_name, int(alignment))
                   for slot, type_name, alignment in LOCAL_ALLOCA.findall(body)}
    references = Counter(re.findall(LOCAL_VALUE, body))
    accesses = Counter()
    for operation in operations:
        match = LOCAL_ACCESS.fullmatch(operation)
        if match is None:
            continue
        load_type, store_type, slot, alignment = match.groups()
        allocation = allocations.get(slot)
        if allocation is not None and allocation[0] == (load_type or store_type) and allocation[1] >= int(alignment):
            accesses[slot] += 1
    # Only the defining alloca and matched accesses may refer to the slot.
    return sum(count for slot, count in accesses.items() if references[slot] == count + 1)


def reachable_stack_blocks(blocks, branches):
    """Walk the direct and conditional branches printed for this probe batch."""
    pending = list(blocks)[:1]
    reachable = set()
    while pending:
        label = pending.pop()
        if label in reachable or label not in blocks:
            continue
        reachable.add(label)
        if label in branches:
            condition, yes, no = branches[label]
            if condition != "false":
                pending.append(yes)
            if condition != "true":
                pending.append(no)
        elif jump := STACK_ASAN_JUMP.search(blocks[label]):
            pending.append(jump[1])
    return reachable


def has_stack_access_witness(operations, instrumented_body):
    # Clang rewrites stack pointers while retaining the application instructions
    # around those operands. Check the next access on the real success edge.
    original = {
        (line[:access.start(3)], line[access.end(3):])
        for line in operations if (access := LOCAL_ACCESS.fullmatch(line)) is not None
    }
    prefix, *labeled = STACK_ASAN_BLOCK.split(instrumented_body)
    blocks = {"": prefix.rstrip("\n")} if prefix.strip() else {}
    blocks.update({f"%{label}": block.rstrip("\n")
                   for label, block in zip(labeled[::2], labeled[1::2], strict=True)})
    branches = {label: branch.groups() for label, block in blocks.items()
                if (branch := STACK_ASAN_BRANCH.search(block))}
    guards = {label: (yes, no) for label, (condition, yes, no) in branches.items()
              if condition.startswith("%")}
    reports = {label: report.groups() for label, block in blocks.items()
               if (report := STACK_ASAN_REPORT.fullmatch(block))}
    pointers = dict(STACK_ASAN_CAST.findall(instrumented_body))
    reachable = reachable_stack_blocks(blocks, branches)
    for source in reachable & guards.keys():
        failure, success = guards[source]
        if failure not in reports:
            continue
        report_direction, address = reports[failure]
        if address not in pointers:
            continue
        pointer = pointers[address]
        destinations = [success]
        later_failure, later_success = guards.get(success, (None, None))
        slow_failure, slow_success = guards.get(later_failure, (None, None))
        # For an aggregate access, ASan checks both ends. The second check may
        # branch directly to a report or use a slow arm with the same continuation.
        if later_failure in reports or (slow_failure in reports and slow_success == later_success):
            destinations.append(later_success)
        for destination in destinations:
            access = next(
                (access for line in DIRECT_ACCESS.findall(blocks.get(destination, ""))
                 if (access := LOCAL_ACCESS.fullmatch(line)) and access[3] == pointer),
                None,
            )
            if access is not None:
                direction = "load" if access[1] else "store"
                stem = (access[0][:access.start(3)], access[0][access.end(3):])
                if direction == report_direction and stem in original:
                    return True
                break
    return False


def access_evidence(raw, instrumented, label):
    """Recompute user ASan evidence from the actual LLVM definitions."""
    user_functions = USER_DEFINITION.findall(raw)
    if not user_functions or set(user_functions) != set(USER_DEFINITION.findall(instrumented)):
        raise ValueError(f"{label}: raw and instrumented IR differ in Koven user definitions")
    memory, local_stack, checks = {}, {}, {}
    unexplained_access = False
    probe, _, layout = label.rpartition("-")
    fixed_stack_probe = layout in ("single", "project") and probe in FIXED_STACK_PROBES
    text_entry = None
    if probe == TEXT_SEGMENTATION_PROBE and layout in ("single", "project"):
        # z06 defines only main. The standard generator lambdas lack a package in their symbols.
        text_entry = rooted_entry(raw, "app.main" if layout == "project" else "main")
    for function in user_functions:
        raw_body = function_body(raw, function)
        instrumented_body = function_body(instrumented, function)
        if fixed_stack_probe:
            # Clang can renumber debug locations while retaining the access and control flow.
            raw_body = STACK_INSTRUCTION_DEBUG.sub("", raw_body)
            instrumented_body = STACK_INSTRUCTION_DEBUG.sub("", instrumented_body)
        operations = DIRECT_ACCESS.findall(raw_body)
        intrinsics = Counter(MEMORY_INTRINSIC.findall(raw_body))
        checked_intrinsics = Counter(ASAN_MEMORY_CALL.findall(instrumented_body))
        reports = len(ASAN_REPORT_CALL.findall(instrumented_body))
        if (checked_intrinsics - intrinsics or (reports and not operations)
                or ASAN_REPORT_CALL.search(raw_body) or ASAN_MEMORY_CALL.search(raw_body)):
            raise ValueError(f"{label}: {function} has an ASan check without the corresponding raw access")
        # Trusted library definitions are checked above but cannot supply application witnesses.
        if text_entry is not None and function != text_entry:
            continue
        if probe in RANGE_PROBES and layout in ("single", "project") and re.match(
                r"f\d+\.koven\.koven\.algorithms\.", function):
            continue
        if operations or intrinsics:
            memory[function] = len(operations) + sum(intrinsics.values())
        local_accesses = fixed_stack_accesses(raw_body, operations)
        if local_accesses:
            local_stack[function] = local_accesses
        if check_count := reports + sum(checked_intrinsics.values()):
            if fixed_stack_probe and not has_stack_access_witness(operations, instrumented_body):
                raise ValueError(f"{label}: {function} has no ASan report for an original stack access")
            checks[function] = check_count
        else:
            instrumented_operations = DIRECT_ACCESS.findall(instrumented_body)
            unexplained_access |= (
                operations != instrumented_operations
                or len(instrumented_operations) != fixed_stack_accesses(
                    instrumented_body, instrumented_operations)
                or bool(MEMORY_INTRINSIC.search(instrumented_body))
            )
    if checks:
        classification = "user_memory_instrumented"
    else:
        if unexplained_access or memory != local_stack:
            raise ValueError(f"{label}: no compiled user ASan check in a definition with direct user memory")
        classification = "local_stack_access_only" if memory else "no_direct_user_memory"
    return dict(classification=classification, user_memory_operations=memory,
                user_local_stack_operations=local_stack, user_asan_checks=checks,
                asan_witness=min(checks) if checks else None)


def llvm_before_asan(llvm, label, *, marked):
    # The exporter reparses LLVM, adds one function attribute and prints the module.
    # Printing may renumber attribute groups and reorder block predecessor comments.
    attributes = dict(ATTRIBUTE_GROUP.findall(llvm))
    lines = []
    for line in llvm.splitlines():
        if line.startswith(("; ModuleID = ", "; Function Attrs: ", "attributes #")):
            continue
        definition = line.startswith("define ")
        if definition or line.startswith("declare ") or re.match(DIRECT_CALL, line):
            reference = (DEFINITION_ATTRIBUTE_REF if definition else ATTRIBUTE_REF).search(line)
            flags = attributes.get(reference[1]) if reference else ""
            if flags is None or ("sanitize_address" in flags.split()) != (marked and definition):
                raise ValueError(f"{label}: unexpected ASan function attributes")
            if reference:
                flags = re.sub(r"(?:^| )sanitize_address(?= |$)", "", flags).strip()
                flags = f" {{{flags}}}" if flags else ""
                line = line[:reference.start()] + flags + line[reference.end():]
        lines.append(PREDECESSOR_COMMENT.sub(r"\1", line))
    return lines


def verify_rooted_entries(raw, marked, instrumented, entry, label):
    """Bind all three exports to the entry contract selected by the caller's catalog."""
    variants = ((raw, False), (marked, False), (instrumented, True))
    case, _, layout = label.rpartition("-")
    expected = RESULT_ERRORS.get(case)
    if expected:
        entries = {rooted_result_entry(llvm, entry, instrumented=compiled) for llvm, compiled in variants}
    else:
        entries = {rooted_entry(llvm, entry) for llvm, _ in variants}
    if len(entries) != 1:
        raise ValueError(f"{label}: raw, marked and instrumented IR do not call the same entry")
    actual = entries.pop()
    if not expected:
        return actual
    receiver, payload, drop = expected
    if receiver == "AppError" and layout == "project":
        receiver = "app.AppError"
    if ((actual.payload, actual.drops_carrier) != (payload, drop)
            or (receiver is None) != (actual.formatter is None)
            or (receiver and not re.fullmatch(
                rf"f[0-9]+\.koven\.{re.escape(receiver)}\.toString\.[sd][0-9]+", actual.formatter))):
        raise ValueError(f"{label}: Result entry differs from the expected error layout")
    return actual.name


def verify_batch_ir(raw, marked, instrumented, entry, label):
    symbol = verify_rooted_entries(raw, marked, instrumented, entry, label)
    if label in (f"{TEXT_SEGMENTATION_PROBE}-single", f"{TEXT_SEGMENTATION_PROBE}-project"):
        calls = [
            TEXT_SEGMENTATION_CALL.findall(function_body(llvm, symbol)) for llvm in (raw, marked, instrumented)
        ]
        raw_calls = [(target, name) for _, target, name in calls[0]]
        if ([name for _, name in raw_calls] != ["lines", "split", "parseLong"]
                or any([(target, name) for _, target, name in variant] != raw_calls for variant in calls[1:])):
            raise ValueError(f"{label}: application entry does not retain the three original text calls")
        for target, _ in raw_calls:
            function_body(raw, target)
    if llvm_before_asan(raw, label, marked=False) != llvm_before_asan(marked, label, marked=True):
        raise ValueError(f"{label}: marked IR changes the raw LLVM beyond ASan attributes")
    constructor = function_body(instrumented, "asan.module_ctor")
    if (not re.search(r"^  call void @__asan_init\(\)$", constructor, re.M)
            or not re.search(r"^@llvm\.global_ctors = .*\{ i32 \d+, ptr @asan\.module_ctor, ptr [^}]+ \}", instrumented, re.M)):
        raise ValueError(f"{label}: compiled IR does not initialize the ASan runtime")
    return access_evidence(raw, instrumented, label)


def batch_asan_command(clang, marked, instrumented, label, *, retain_fixed_stack_checks=True):
    command = [str(clang), "-O0", "-g", "-fno-omit-frame-pointer", "-fsanitize=address"]
    probe, _, layout = label.rpartition("-")
    if layout in ("single", "project"):
        fixed_stack = retain_fixed_stack_checks and probe in FIXED_STACK_PROBES
        if fixed_stack:
            command.extend(("-mllvm", "-asan-use-stack-safety=false"))
        # These layouts have direct application accesses to register-promotable stack slots.
        if fixed_stack:
            command.extend(("-mllvm", "-asan-skip-promotable-allocas=false"))
    return [*command, "-S", "-emit-llvm", str(marked), "-o", str(instrumented)]


def require_catalog(actual, expected, section):
    if actual != expected:
        missing = sorted(expected - actual)
        extra = sorted(actual - expected)
        raise ValueError(f"candidate differs from the V1 {section} catalog; missing={missing}, extra={extra}")


def normal_probe_names(probes, corpus):
    baseline = (corpus / "baseline-aef3f4f8.tsv").read_bytes()
    if sha256_bytes(baseline) != FROZEN_BASELINE_SHA256:
        raise ValueError("candidate does not contain the frozen V1 probe baseline")
    expected = parse_tsv_matrix(baseline.decode("utf-8")).keys() | POST_BASELINE_PROBES.keys()
    require_catalog(probes.keys(), expected, "probe")
    require_catalog({file.stem for file in (corpus / "probes").glob("*.ko")}, expected, "probe source")
    # A waiver changes readiness, while the frozen public outcome stays the same.
    kinds = {
        name: "run_ok" if spec["kind"] == "known_unimplemented" else spec["kind"]
        for name, spec in probes.items()
    }
    classification = "".join(f"{name}\t{kinds[name]}\n" for name in sorted(kinds)).encode("ascii")
    if sha256_bytes(classification) != FROZEN_PROBE_CLASSIFICATION_SHA256:
        raise ValueError("candidate changes the frozen V1 probe outcome classification")
    return {name for name, kind in kinds.items() if kind == "run_ok"}


def verify_batch_toolchain(directory, digests, worker_source):
    def read(name):
        data = (directory / name).read_bytes()
        digests[name] = sha256_bytes(data)
        return data

    host = load_json(read("host.json"))
    if not isinstance(host, dict) or (host.get("system"), host.get("machine")) != ("Linux", "x86_64"):
        raise ValueError("run_ok sanitizer batch must be recorded on Linux x86_64")
    clang_version = read_command(directory, "clang-version", digests)["argv"]
    clang = PurePosixPath(clang_version[0])
    if (not canonical_linux_path(clang_version[0]) or clang.name != "clang"
            or clang_version[1:] != ["--version"]
            or not re.search(rb"\bclang version 21\.1\.8(?:\s|$)", read("clang-version.stdout"))):
        raise ValueError("run_ok sanitizer batch does not record Clang 21.1.8")
    for tool, name, pattern in (
        ("llvm-config", "llvm-version", rb"^21\.1\.8$"),
        ("llvm-symbolizer", "symbolizer-version", rb"\bLLVM version 21\.1\.8(?:\s|$)"),
    ):
        version = read_command(directory, name, digests)["argv"]
        if version != [str(clang.with_name(tool)), "--version"] or not re.search(pattern, read(f"{name}.stdout").strip()):
            raise ValueError(f"run_ok sanitizer batch does not record {tool} 21.1.8")
    if read_command(directory, "resource-directory", digests)["argv"] != [str(clang), "--print-resource-dir"]:
        raise ValueError("run_ok sanitizer runtime path differs from the batch compiler")
    resource = read("resource-directory.stdout").decode("utf-8").removesuffix("\n")
    if not canonical_linux_path(resource) or "\n" in resource:
        raise ValueError("run_ok sanitizer batch compiler resource path is invalid")
    archives = {str(PurePosixPath(resource) / f"lib/linux/libclang_rt.{kind}-x86_64.a") for kind in ("asan", "lsan")}
    runtime = load_json(read("runtime-sha256.json"))
    if (not isinstance(runtime, dict) or runtime.keys() != archives
            or any(not isinstance(value, str) or not re.fullmatch(r"[a-f0-9]{64}", value) for value in runtime.values())):
        raise ValueError("run_ok sanitizer batch does not record the exact ASan and LSan archives")
    if read("lsan-entry.c") != worker_source.read_bytes():
        raise ValueError("run_ok sanitizer batch LSan worker source differs from the shared adapter")
    if not re.fullmatch(rb"[a-f0-9]{64}\n", read("exporter-sha256.txt")):
        raise ValueError("run_ok sanitizer batch is missing the recorded exporter identity")
    return str(clang)


def verify_batch_exporter_checkout(directory, export, digests, expected_test_commit):
    checkout = read_command(directory, "compiler-head", digests)
    build = read_command(directory, "build-exporter", digests)
    cwd = export.get("cwd")
    if (not canonical_linux_path(cwd) or checkout.get("cwd") != cwd or build.get("cwd") != cwd
            or checkout["argv"] != ["git", "rev-parse", "HEAD"] or checkout.get("env") != {}
            or build["argv"] != list(BUILD_RUN_OK_EXPORTER) or build.get("env") != {}):
        raise ValueError("run_ok sanitizer batch did not build its exporter from the recorded checkout")
    streams = ("compiler-head.stdout", "build-exporter.stdout")
    head, build_output = ((directory / name).read_bytes() for name in streams)
    if not re.fullmatch(rb"[a-f0-9]{40}\n", head):
        raise ValueError("run_ok sanitizer batch does not record a full compiler checkout commit")
    commit = head.decode("ascii").rstrip("\n")
    if expected_test_commit is not None and commit != expected_test_commit:
        raise ValueError("run_ok sanitizer checkout differs from the tested commit")
    try:
        binary = test_binary(build_output.decode("utf-8"))
    except CargoArtifactError as error:
        raise ValueError("run_ok sanitizer batch does not record exactly one Cargo lib-test exporter") from error
    if str(binary) != export["argv"][0]:
        raise ValueError("run_ok sanitizer batch invoked a different executable from the Cargo build")
    digests.update({name: sha256_bytes(data) for name, data in zip(streams, (head, build_output), strict=True)})
    return commit


def verify_run_ok_batch(directory, corpus, probes, eligible, *, expected_test_commit=None):
    """Verify an original probe batch without changing its recorded Linux paths."""
    selection = (directory / "probe-selection.txt").read_bytes()
    identities = (directory / "probe-identities.json").read_bytes()
    exporter = (directory / "export-probes.stdout").read_bytes()
    digests = {name: sha256_bytes(data) for name, data in (
        ("probe-selection.txt", selection), ("probe-identities.json", identities), ("export-probes.stdout", exporter),
    )}
    export = read_command(directory, "export-probes", digests)
    argv, env = export["argv"], export.get("env")
    recorded = env.get("KOVEN_SANITIZER_RUN_OK_ARTIFACTS") if isinstance(env, dict) else None
    if (not canonical_linux_path(recorded) or not canonical_linux_path(argv[0])
            or argv[1:] != [RUN_OK_EXPORT_TEST, "--exact", "--nocapture"]):
        raise ValueError("run_ok sanitizer batch did not invoke the exact exporter into its recorded directory")
    assert_export_ran(exporter.decode("utf-8"), RUN_OK_EXPORT_TEST)
    provenance = {}
    if expected_test_commit is not None or (directory / "compiler-head.command.json").exists():
        provenance["compiler_checkout"] = verify_batch_exporter_checkout(directory, export, digests, expected_test_commit)
    names = selection.decode("ascii").splitlines()
    if (not names or len(set(names)) != len(names) or selection != ("\n".join(names) + "\n").encode("ascii")
            or any(name not in eligible or probes[name]["kind"] != "run_ok" for name in names)):
        raise ValueError("run_ok sanitizer batch selection must contain distinct eligible original probes")
    layouts = {f"{name}-{mode}": (name, mode) for name in names for mode in ("single", "project")}
    rows = load_json(identities)
    if (not isinstance(rows, list) or any(not isinstance(row, dict) or not isinstance(row.get("case"), str) for row in rows)
            or Counter(row["case"] for row in rows) != Counter(layouts.keys())):
        raise ValueError("run_ok sanitizer batch identities differ from the selected layouts")
    fixtures = directory / "probe-fixtures"
    if {path.name for path in fixtures.iterdir()} != layouts.keys():
        raise ValueError("run_ok sanitizer batch directories differ from the selected layouts")
    batch = PurePosixPath(recorded), verify_batch_toolchain(directory, digests, corpus.parent / LSAN_WORKER_SOURCE)
    access = {}
    for row in rows:
        label = row["case"]
        name, mode = layouts[label]
        files = verify_probe_layout(fixtures / label, row, name, mode, probes[name], corpus, batch)
        digests.update({f"probe-fixtures/{label}/{file}": digest for file, digest in files.items()})
        access[label] = {"classification": row["classification"], "asan_witness": row["asan_witness"]}
    return {"layouts_with_clean_runs": len(access),
            "layouts_with_user_asan_witness": sum(item["asan_witness"] is not None for item in access.values()),
            "layouts": access, "artifacts_sha256": digests, **provenance}


def standard_inputs(case, name, source_root):
    files = {}
    for filename, (path, probes) in STANDARD_PROBE_INPUTS.items():
        artifact = case / filename
        if name not in probes:
            if artifact.exists() or artifact.is_symlink():
                raise ValueError(f"{case.name}: unexpected {filename} input")
            continue
        if artifact.is_symlink() or not artifact.is_file():
            raise ValueError(f"{case.name}: {filename} must be a regular export")
        exported = artifact.read_bytes()
        if exported != (source_root / path).read_bytes():
            raise ValueError(f"{case.name}: {filename} differs from the candidate source")
        files[filename] = exported
    return files


def verify_probe_layout(case, row, name, mode, spec, corpus, batch):
    fixture = f"probes/{name}.ko"
    source = (corpus / fixture).read_bytes()
    if spec["kind"] != "run_ok" or sha256_bytes(source) != spec["source_sha256"]:
        raise ValueError(f"{case.name}: candidate does not declare this case's exact run_ok oracle")
    expected = spec["stdout"].encode("utf-8")
    transform = None
    entry = "main"
    if mode == "project":
        source, transform = build_project_source(source)
        del transform["project_toml_sha256"]
        entry = "app.main"
    if (row.get("fixture") != f"conformance/{fixture}" or row.get("mode") != mode
            or row.get("entry") != entry or row.get("input_kind") != "rooted Unit"
            or row.get("project_transform") != transform):
        raise ValueError(f"{case.name}: layout identity differs from the candidate")
    files = {name: (case / name).read_bytes() for name in (
        "main.ko", "expected.txt", "raw.ll", "asan.ll", "functions.txt", "asan.instrumented.ll", "asan.o",
    )}
    if files["main.ko"] != source or files["expected.txt"] != expected or not files["asan.o"]:
        raise ValueError(f"{case.name}: export source, oracle or ASan object differs from the case")
    files.update(standard_inputs(case, name, corpus.parent))
    digests = {file: sha256_bytes(data) for file, data in files.items()}
    if row.get("files") != {file: digest for file, digest in digests.items()
                            if file not in ("asan.instrumented.ll", "asan.o")}:
        raise ValueError(f"{case.name}: export hashes differ from the recorded layout")
    raw, marked, instrumented = (files[file].decode("utf-8")
                                 for file in ("raw.ll", "asan.ll", "asan.instrumented.ll"))
    definitions = files["functions.txt"].decode("utf-8").splitlines()
    if Counter(name for name in definitions if re.fullmatch(r"f\d+\..+", name)) != Counter(USER_DEFINITION.findall(raw)):
        raise ValueError(f"{case.name}: listed user functions differ from the raw IR")
    access = verify_batch_ir(raw, marked, instrumented, entry, case.name)
    if any(key not in row or row[key] != value for key, value in access.items()):
        raise ValueError(f"{case.name}: batch ASan access classification differs from the IR")
    # SPEC-0884：标准错误流探针（如 z12）的 stderr 同属 oracle；其余探针仍要求为空。
    expected_stderr = spec.get("stderr", "").encode("utf-8")
    verify_probe_runs(case, batch, expected, access["classification"], digests, expected_stderr)
    return digests


def verify_probe_runs(case, batch, expected, classification, digests, expected_stderr=b""):
    root, clang = batch
    label = case.name
    directory = root / "probe-fixtures" / label
    compiler = [clang, "-O0", "-g", "-fno-omit-frame-pointer"]
    symbolizer = str(PurePosixPath(clang).with_name("llvm-symbolizer"))
    instrument = read_command(case, "instrument-asan", digests)["argv"]
    instrument_args = (clang, directory / "asan.ll", directory / "asan.instrumented.ll", label)
    expected_instruments = [batch_asan_command(*instrument_args)]
    if classification == "local_stack_access_only":
        # Historical default-stack instrumentation can still prove the clean executions.
        expected_instruments.append(batch_asan_command(*instrument_args, retain_fixed_stack_checks=False))
    assembler = read_command(case, "build-asan-object", digests)["argv"]
    if (instrument not in expected_instruments
            or assembler != [*compiler, "-c", str(directory / "asan.instrumented.ll"), "-o", str(directory / "asan.o")]):
        raise ValueError(f"{label}: ASan commands differ from the batch compiler and IR")
    sanitizers = (
        ("asan", ["-fsanitize=address", str(directory / "asan.o")],
         {"ASAN_OPTIONS": "detect_leaks=0:halt_on_error=1:abort_on_error=0:exitcode=86",
          "ASAN_SYMBOLIZER_PATH": symbolizer}),
        ("lsan", ["-fsanitize=leak", "-pthread", "-Wl,--wrap=main", str(directory / "raw.ll"),
                  str(root / "lsan-entry.c")],
         {"LSAN_OPTIONS": f"detect_leaks=1:exitcode=87:external_symbolizer_path={symbolizer}"}),
    )
    for kind, inputs, run_env in sanitizers:
        binary = f"{label}-{kind}"
        target = str(directory / binary)
        build = read_command(case, f"build-{binary}", digests)
        run = read_command(case, f"run-{binary}", digests)
        if build["argv"] != [*compiler, *inputs, "-o", target]:
            raise ValueError(f"{label}: {kind} link command differs from the batch compiler and inputs")
        if run["argv"] != [target] or run.get("env") != run_env:
            raise ValueError(f"{label}: {kind} run command differs from the batch binary and options")
        for stream, oracle in (("stdout", expected), ("stderr", expected_stderr)):
            filename = f"run-{binary}.{stream}"
            data = (case / filename).read_bytes()
            if data != oracle:
                raise ValueError(f"{label}: {kind} {stream} differs from the oracle")
            digests[filename] = sha256_bytes(data)
        data = (case / binary).read_bytes()
        if not data:
            raise ValueError(f"{label}: {kind} binary is empty")
        digests[binary] = sha256_bytes(data)


class ProbeSanitizerGap(ValueError):
    """Verified probe evidence does not cover every required layout."""


def verify_v1_probe_sanitizers(directory, corpus, *, expected_test_commit=None):
    probes = load_expectations(corpus / "expectations.json")["probes"]
    required = normal_probe_names(probes, corpus)
    batch_dir = directory / RUN_OK_BATCH
    batch = (verify_run_ok_batch(batch_dir, corpus, probes, required, expected_test_commit=expected_test_commit)
             if batch_dir.exists() else None)
    passed = {label for label, row in batch["layouts"].items() if row["asan_witness"] is not None} if batch else set()
    layouts = {f"{probe}-{mode}" for probe in required for mode in ("single", "project")}
    report = {
        "probes_total": len(required),
        "probes_passed": sum(f"{probe}-single" in passed and f"{probe}-project" in passed for probe in required),
        "layouts_total": len(layouts),
        "layouts_passed": len(passed),
        "missing_layouts": sorted(layouts - passed),
    }
    if batch is not None:
        report["run_ok_batch"] = batch
    return report


def require_v1_probe_sanitizers(report):
    if report["missing_layouts"]:
        raise ProbeSanitizerGap(
            f"probes_passed={report['probes_passed']}/{report['probes_total']} "
            f"layouts_passed={report['layouts_passed']}/{report['layouts_total']}; "
            f"missing {', '.join(report['missing_layouts'])}"
        )
