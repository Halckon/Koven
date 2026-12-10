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
        "kind": "known_unimplemented",
        "allowed_markers": ["FE:L0165"],
        "target_stdout": "safe-call\n",
        "guide_chapter": "09-nullability-errors.md",
        "roadmap_blockers": ["N03"],
        "oracle_derivation": "Guide 09 / N03 safe call `n?.v` yields 5 for N(5) and null for null, printing 'safe-call' (blocked by N03)",
    },
    "z28_box_unbox": {
        "kind": "run_ok",
        "stdout": "unbox\n",
        "guide_chapter": "11-copyability-layout-construction.md",
        "oracle_derivation": "Guide 11 / L8 `Box(V(7)).unbox().n == 7` moves the boxed value out and prints 'unbox'",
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
