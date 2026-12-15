#!/usr/bin/env python3
"""Post-baseline Guide v0.46/v0.47 and V2 negative coverage probes (batch `z`)."""

from __future__ import annotations

from typing import Any


POST_BASELINE_PROBES: dict[str, dict[str, Any]] = {
    "z01_neg_invalid_int_suffix": {
        "kind": "compile_fail",
        "diagnostic": "L0008",
        "guide_chapter": "01-lexical.md",
        "oracle_derivation": "Guide 01/03 forbids undefined numeric suffix `d` (`10d`), emitting INVALID_NUMERIC_LITERAL L0008",
    },
    "z02_neg_move_closure_borrow_capture": {
        "kind": "compile_fail",
        "diagnostic": "L0138",
        "guide_chapter": "07-calls-lambdas-closures.md",
        "oracle_derivation": "Guide 07/10 forbids a `move` closure from capturing a Borrow parameter, emitting ILLEGAL_OWNED_CAPTURE L0138",
    },
    "z03_neg_box_ordinary_class": {
        "kind": "compile_fail",
        "diagnostic": "L0117",
        "guide_chapter": "08-class-family-members.md",
        "oracle_derivation": "Guide 08 restricts Box<T> to value class or enum class; Box(Ordinary(1)) emits INVALID_BOX_ARGUMENT L0117",
    },
    "z04_neg_destructure_discard": {
        "kind": "compile_fail",
        "diagnostic": "L0042",
        "guide_chapter": "11-copyability-layout-construction.md",
        "oracle_derivation": "Guide 11 forbids `_` discard in local val destructuring (`val (_, b)`), emitting UNSUPPORTED_DESTRUCTURING_FORM L0042",
    },
    "z05_neg_redeclare_result": {
        "kind": "compile_fail",
        "diagnostic": "L0150",
        "guide_chapter": "13-program-runtime-standard-library.md",
        "oracle_derivation": "Guide 13 / SPEC-0349 forbids user top-level redeclaration of builtin Result, emitting EXACT_IMPORT_BINDING_CONFLICT L0150",
    },
    "z06_text_lines_split": {
        "kind": "run_ok",
        "stdout": "text-ok\n",
        "guide_chapter": "13-program-runtime-standard-library.md",
        "oracle_derivation": "Guide 13 v0.47 and SPEC-0731: public koven.text lines()/split()/parseLong('42') yields 42L and prints 'text-ok'",
    },
    "z07_io_path_join": {
        "kind": "run_ok",
        "stdout": "io-path\n",
        "guide_chapter": "13-program-runtime-standard-library.md",
        "spec_refs": ["SPEC-0831"],
        "oracle_derivation": "Guide 13 v0.51 and SPEC-0831: koven.io Path.join('dir', 'file.txt') yields Ok('dir/file.txt') and prints 'io-path'",
    },
    "z08_interface_delegation": {
        "kind": "run_ok",
        "stdout": "delegated\n",
        "guide_chapter": "08-class-family-members.md",
        "oracle_derivation": "Guide 08 ordinary class interface delegation `Greeter by inner` forwards label() and prints 'delegated'",
    },
    "z09_named_destructure": {
        "kind": "run_ok",
        "stdout": "named-destr\n",
        "guide_chapter": "11-copyability-layout-construction.md",
        "oracle_derivation": "Guide 11 value class named destructuring `val (right, left) = Pair2(1, 2)` binds by field name and prints 'named-destr'",
    },
    "z10_main_result_ok": {
        "kind": "run_ok",
        "stdout": "main-result\n",
        "guide_chapter": "13-program-runtime-standard-library.md",
        "oracle_derivation": "Guide 13 and SPEC-0732: canonical Result<Unit, String> main returns Ok of the println result and exits 0",
    },
    # SPEC-0884：Guide v0.54–v0.60 新启用能力的后基线探针；浮点文本期望由 OpenJDK 25 核对。
    "z11_float_display": {
        "kind": "run_ok",
        "stdout": "float-display\n",
        "guide_chapter": "13-program-runtime-standard-library.md",
        "oracle_derivation": "Guide 13 v0.54 / SPEC-0877: Float/Double Display matches JVM shortest round-trip text, keeps -0.0, and spells Infinity",
    },
    "z12_stderr_write": {
        "kind": "run_ok",
        "stdout": "stderr-ok\n",
        "stderr": "diagnostic\n",
        "guide_chapter": "13-program-runtime-standard-library.md",
        "oracle_derivation": "Guide 13 v0.55 / SPEC-0878: koven.io.stderr.write returns Ok and writes only to stderr, leaving stdout untouched",
    },
    "z13_math_basics": {
        "kind": "run_ok",
        "stdout": "math-ok\n",
        "guide_chapter": "13-program-runtime-standard-library.md",
        "oracle_derivation": "Guide 13 v0.56 / SPEC-0879: koven.math abs/max/sqrt follow kotlin.math; checkedAbs(Int MIN) returns null instead of aborting",
    },
    "z14_construction_expected": {
        "kind": "run_ok",
        "stdout": "expected-first\n",
        "guide_chapter": "11-copyability-layout-construction.md",
        "oracle_derivation": "Guide 11 v0.57 / SPEC-0880: a complete expected type Holder<Long> fixes T before operands, so literal 1 is a Long",
    },
    "z15_const_double": {
        "kind": "run_ok",
        "stdout": "const-double\n",
        "guide_chapter": "05-declarations-callables.md",
        "oracle_derivation": "Guide 05 v0.58 / SPEC-0881: const val accepts Double and rematerializes exact bits including -0.0",
    },
    "z16_float_integer_conversion": {
        "kind": "run_ok",
        "stdout": "float-convert\n",
        "guide_chapter": "04-expressions-operators.md",
        "oracle_derivation": "Guide 04 v0.59 / SPEC-0882: Double.toInt truncates toward zero, toIntOrNull yields null out of range, toFloat rounds to nearest even",
    },
    "z17_float_to_int_abort": {
        "kind": "runtime_abort",
        "abort_message": "value out of range for Int",
        "guide_chapter": "04-expressions-operators.md",
        "oracle_derivation": "Guide 04/09 v0.59 / SPEC-0882: NaN.toInt() fails the checked conversion and aborts with the target name",
    },
    "z18_char_code_points": {
        "kind": "run_ok",
        "stdout": "char-code\n",
        "guide_chapter": "04-expressions-operators.md",
        "oracle_derivation": "Guide 04 v0.60 / SPEC-0883: Char.code yields the scalar value, Char(0x4E2D) builds 中, and a surrogate toCharOrNull is null",
    },
    "z19_neg_char_to_int": {
        "kind": "compile_fail",
        "diagnostic": "L0080",
        "guide_chapter": "04-expressions-operators.md",
        "oracle_derivation": "Guide 04 v0.60 / SPEC-0883 keeps Kotlin-deprecated Char.toInt() disabled; the member lookup emits L0080",
    },
    # Post-v0.60 V1 coverage probes ported and renumbered from PR #756 (z20..z28).
    "z20_neg_discard_result": {
        "kind": "compile_fail",
        "diagnostic": "L0171",
        "guide_chapter": "09-nullability-errors.md",
        "oracle_derivation": "Guide 09 / L17 forbids silently discarding a Result return value, emitting DISCARDED_RESULT L0171",
    },
    "z21_neg_missing_return": {
        "kind": "compile_fail",
        "diagnostic": "L0088",
        "guide_chapter": "05-declarations-callables.md",
        "oracle_derivation": "Guide 05/06 / E1b rejects a non-Unit function with a fallthrough path, emitting MISSING_RETURN L0088",
    },
    "z22_val_diverge_return": {
        "kind": "run_ok",
        "stdout": "val-diverge\n",
        "guide_chapter": "06-blocks-control-flow.md",
        "oracle_derivation": "Guide 06 / E1b allows a diverging return branch inside a val initializer; pick(true)==2 and pick(false)==2 prints 'val-diverge'",
    },
    "z23_neg_borrow_escape": {
        "kind": "compile_fail",
        "diagnostic": "L0162",
        "guide_chapter": "10-ownership-borrowing-drop.md",
        "oracle_derivation": "Guide 10 rejects returning a borrow of a local binding under `borrow String from a`, emitting INVALID_BORROW_CONTRACT L0162",
    },
    "z24_interp_scalar_display": {
        "kind": "run_ok",
        "stdout": "interp-scalar\n",
        "guide_chapter": "01-lexical.md",
        "oracle_derivation": "Guide 01/04 / L2 scalar Display interpolation formats Int, Double, and Boolean into '42:1.5:true' and prints 'interp-scalar'",
    },
    "z25_float_arith": {
        "kind": "run_ok",
        "stdout": "float\n",
        "guide_chapter": "03-types-generics.md",
        "oracle_derivation": "Guide 03 / N05 32-bit Float arithmetic 1.5f + 2.5f == 4.0f holds and prints 'float'",
    },
    "z26_mut_capture_multi_call": {
        "kind": "run_ok",
        "stdout": "mut-loop\n",
        "guide_chapter": "07-calls-lambdas-closures.md",
        "oracle_derivation": "Guide 07 / S1 synchronous non-escaping mutating closure invoked twice via higher-order runTwice updates x to 2 and prints 'mut-loop'",
    },
    "z27_safe_call": {
        "kind": "run_ok",
        "stdout": "safe-call\n",
        "guide_chapter": "09-nullability-errors.md",
        "spec_refs": ["SPEC-0931"],
        "oracle_derivation": "Guide 09 v0.76 and SPEC-0931: safe call `n?.v` through a borrowed nullable parameter yields 5 for N(5) and null for null, printing 'safe-call'",
    },
    "z28_box_unbox": {
        "kind": "run_ok",
        "stdout": "unbox\n",
        "guide_chapter": "11-copyability-layout-construction.md",
        "oracle_derivation": "Guide 11 / L8 `Box(V(7)).unbox().n == 7` moves the boxed value out and prints 'unbox'",
    },
    # Guide v0.61–v0.84 and active worktree coverage probes (z29..z45).
    "z29_equatable_bound": {
        "kind": "run_ok",
        "stdout": "eq-bound\n",
        "guide_chapter": "03-types-generics.md",
        "spec_refs": ["SPEC-0896"],
        "oracle_derivation": "Guide 03 v0.66 / SPEC-0896: generic <T : Equatable> supports Int, String, and value class structural ==, printing 'eq-bound'",
    },
    "z30_neg_equatable_ordinary_class": {
        "kind": "compile_fail",
        "diagnostic": "L0085",
        "guide_chapter": "03-types-generics.md",
        "spec_refs": ["SPEC-0897"],
        "oracle_derivation": "Guide 03 / SPEC-0897: ordinary class does not implement Equatable, so `a == b` emits INVALID_OPERAND_TYPES L0085",
    },
    "z31_text_search_trim": {
        "kind": "run_ok",
        "stdout": "text-v2\n",
        "guide_chapter": "13-program-runtime-standard-library.md",
        "spec_refs": ["SPEC-0886", "SPEC-0906", "SPEC-0907"],
        "oracle_derivation": "Guide 13 v0.62–v0.68: koven.text trim/trimStart/trimEnd, startsWith/endsWith/contains/indexOfBytes, parseInt, and toCharArray print 'text-v2'",
    },
    "z32_build_string": {
        "kind": "run_ok",
        "stdout": "build-str\n",
        "guide_chapter": "13-program-runtime-standard-library.md",
        "spec_refs": ["SPEC-0913"],
        "oracle_derivation": "Guide 13 / SPEC-0913: koven.text.buildString passes inout StringBuilder and appends String/Int/Char/Double into 'k=42!1.5', printing 'build-str'",
    },
    "z33_inout_lambda": {
        "kind": "run_ok",
        "stdout": "inout-lambda\n",
        "guide_chapter": "07-calls-lambdas-closures.md",
        "spec_refs": ["SPEC-0912"],
        "oracle_derivation": "Guide 07 / SPEC-0912: higher-order function invokes (inout Counter) -> Unit lambda twice, updating c.n from 1 to 5 and printing 'inout-lambda'",
    },
    "z34_lambda_return_infer": {
        "kind": "run_ok",
        "stdout": "lambda-ret\n",
        "guide_chapter": "07-calls-lambdas-closures.md",
        "spec_refs": ["SPEC-0916"],
        "oracle_derivation": "Guide 07 v0.72 / SPEC-0916: parameterless lambda infers Int return type from explicit return branches, yielding 7 and printing 'lambda-ret'",
    },
    "z35_neg_destructure_non_value": {
        "kind": "compile_fail",
        "diagnostic": "L0172",
        "guide_chapter": "12-collections-destructuring.md",
        "spec_refs": ["SPEC-0923", "SPEC-0924"],
        "oracle_derivation": "Guide 12 v0.73–v0.74 / SPEC-0924: destructuring an Int literal emits DESTRUCTURING_WITHOUT_COMPONENTS L0172",
    },
    "z36_nested_member_assign": {
        "kind": "run_ok",
        "stdout": "nested-assign\n",
        "guide_chapter": "08-class-family-members.md",
        "spec_refs": ["SPEC-0952"],
        "oracle_derivation": "Guide 08 / SPEC-0952: multi-level member assignment `o.inner.count = 9` mutates the leaf field and prints 'nested-assign'",
    },
    "z37_nullable_scalar_field": {
        "kind": "known_unimplemented",
        "allowed_markers": ["BE:UnsupportedNode"],
        "roadmap_blockers": ["N03"],
        "target_stdout": "null-field\n",
        "guide_chapter": "09-nullability-errors.md",
        "spec_refs": ["SPEC-0946"],
        "oracle_derivation": "Guide 09 / SPEC-0946: ordinary class with nullable scalar field `val v: Int?` currently hits BE:UnsupportedNode on main",
    },
    "z38_generic_companion_factory": {
        "kind": "run_ok",
        "stdout": "gen-companion\n",
        "guide_chapter": "08-class-family-members.md",
        "spec_refs": ["SPEC-0951"],
        "oracle_derivation": "Guide 08 / SPEC-0951: generic class companion factory Boxed.of<Int>(11) constructs Boxed<Int> and prints 'gen-companion'",
    },
    "z39_move_enum_consume": {
        "kind": "run_ok",
        "stdout": "drop y\ntook x\ndrop x\ndone\n",
        "guide_chapter": "10-ownership-borrowing-drop.md",
        "spec_refs": ["SPEC-0935"],
        "oracle_derivation": "Guide 10 v0.77 / SPEC-0935: consuming when on MoveOnly enum extracts payload a ('x'), drops unconsumed payload b ('y') immediately, then drops a and prints 'done'",
    },
    "z40_neg_move_enum_use_after_consume": {
        "kind": "compile_fail",
        "diagnostic": "L0131",
        "guide_chapter": "10-ownership-borrowing-drop.md",
        "spec_refs": ["SPEC-0935"],
        "oracle_derivation": "Guide 10 v0.77 / SPEC-0935: using MoveOnly enum p after a consuming `is` branch moved p.r emits USE_AFTER_MOVE L0131",
    },
    "z41_std_error_display": {
        "kind": "run_ok",
        "stdout": "err-display\n",
        "guide_chapter": "09-nullability-errors.md",
        "spec_refs": ["SPEC-0938"],
        "oracle_derivation": "Guide 09/13 v0.78 / SPEC-0938: ParseError implements Display so main(): Result<Unit, ParseError> compiles and prints 'err-display'",
    },
    "z42_net_listener_loopback": {
        "kind": "known_unimplemented",
        "allowed_markers": ["BE:UnsupportedNode"],
        "roadmap_blockers": ["L6"],
        "target_stdout": "net-bound\n",
        "guide_chapter": "13-program-runtime-standard-library.md",
        "spec_refs": ["SPEC-0927"],
        "oracle_derivation": "Guide 13 / SPEC-0927 (net worktree): koven.net TcpListener.bind/close surface currently hits BE:UnsupportedNode on main",
    },
    "z43_when_resource_custody": {
        "kind": "run_ok",
        "stdout": "7\n8\ndrop b\nkeep a\ndrop a\nafter when\ndrop tail\nbetween\nlive\nafter when\ndrop tail\ndrop other\ndone\n",
        "guide_chapter": "10-ownership-borrowing-drop.md",
        "spec_refs": ["SPEC-0935"],
        "oracle_derivation": "Guide 10 / SPEC-0935: joined resource when custody preserves reverse lexical cleanup of tail after 'after when' alongside sibling List loop",
    },
    "z44_net_borrowed_addr_before_close": {
        "kind": "known_unimplemented",
        "allowed_markers": ["BE:UnsupportedNode"],
        "roadmap_blockers": ["L6"],
        "target_stdout": "net-custody\n",
        "guide_chapter": "13-program-runtime-standard-library.md",
        "spec_refs": ["SPEC-0927", "SPEC-0943"],
        "oracle_derivation": "Guide 13 / SPEC-0927+0943 (net worktree): TcpListener.localAddr() before close() currently hits BE:UnsupportedNode on main",
    },
    "z45_neg_loop_lambda_error_order": {
        "kind": "compile_fail",
        "diagnostic": "L0133",
        "guide_chapter": "07-calls-lambdas-closures.md",
        "oracle_derivation": "Guide 07/10: when loop-body lambda fails with MOVE_FROM_BORROWED_BINDING L0133, frontend reports the lambda body error and suppresses outer back-edge L0131",
    },
}

POST_BASELINE_GUIDE_CHAPTERS: dict[str, str] = {
    name: spec["guide_chapter"] for name, spec in POST_BASELINE_PROBES.items()
}

POST_BASELINE_ROADMAP_BLOCKERS: dict[str, list[str]] = {
    name: list(spec["roadmap_blockers"])
    for name, spec in POST_BASELINE_PROBES.items()
    if spec["kind"] == "known_unimplemented"
}

POST_BASELINE_ORACLE_DERIVATIONS: dict[str, str] = {
    name: spec["oracle_derivation"] for name, spec in POST_BASELINE_PROBES.items()
}
