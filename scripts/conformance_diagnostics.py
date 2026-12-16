"""Public primary diagnostic ranges for compile-fail conformance oracles."""

from __future__ import annotations

import re
from typing import Any

from conformance_catalogs import DIAGNOSTIC_RE

# Coordinates are one-based Unicode scalar positions in the original source.
# Each row holds (code, start line, start column, end line, end column).
PRIMARY_DIAGNOSTIC_RANGES: dict[str, tuple[tuple[str, int, int, int, int], ...]] = {
    "p01_int_print": (("L0084", 1, 44, 1, 45),),
    "p23_global_var": (("L0167", 1, 1, 1, 4),),
    "p25_linked_iter": (("L0133", 4, 15, 4, 19), ("L0132", 5, 60, 5, 64)),
    "p43_if_join_any": (("L0112", 1, 55, 1, 58),),
    "q17_generic_class": (("L0164", 1, 43, 1, 49), ("L0164", 2, 49, 2, 56)),
    "r01_bogus_member": (("L0080", 1, 41, 1, 47),),
    "r02_bogus_member_str": (("L0080", 1, 45, 1, 51),),
    "s04_question_on_nullable": (("L0085", 1, 33, 1, 34),),
    "v02_assign_chain": (("L0084", 1, 46, 1, 51),),
    "v04_stmt_if_mixed": (("L0089", 1, 47, 1, 51),),
    "w06_map_mutate_in_loop": (("L0135", 1, 92, 1, 93),),
    "y02_take_no_import": (("L0080", 1, 67, 1, 71),),
    "z01_neg_invalid_int_suffix": (("L0008", 2, 13, 2, 16),),
    "z02_neg_move_closure_borrow_capture": (("L0138", 3, 51, 3, 52),),
    "z03_neg_box_ordinary_class": (("L0117", 4, 17, 4, 28),),
    "z04_neg_destructure_discard": (("L0042", 4, 10, 4, 11),),
    "z05_neg_redeclare_result": (("L0150", 1, 12, 1, 18),),
    "z19_neg_char_to_int": (("L0080", 2, 20, 2, 25),),
    "z20_neg_discard_result": (("L0171", 4, 5, 4, 17),),
    "z21_neg_missing_return": (("L0088", 5, 1, 5, 2),),
    "z23_neg_borrow_escape": (("L0162", 5, 12, 5, 15),),
    "z30_neg_equatable_ordinary_class": (("L0085", 6, 11, 6, 13),),
    "z35_neg_destructure_non_value": (("L0172", 2, 9, 2, 15),),
    "z40_neg_move_enum_use_after_consume": (("L0131", 12, 9, 12, 10),),
    "z45_neg_loop_lambda_error_order": (("L0133", 8, 19, 8, 20),),
}

_PRIMARY_DIAGNOSTIC = re.compile(
    rb"error\[(L[0-9]{4})\] ([^\r\n]+?):"
    rb"([1-9][0-9]*):([1-9][0-9]*)-([1-9][0-9]*):([1-9][0-9]*): "
)


def primary_diagnostic_ranges(
    stderr: bytes, source_path: str | None, line_offset: int
) -> list[list[str | int]] | None:
    """Read every primary error, including repeated codes, in emitted order."""
    expected_path = source_path.encode("utf-8") if source_path is not None else None
    ranges: list[list[str | int]] = []
    for line in stderr.split(b"\n"):
        if not DIAGNOSTIC_RE.match(line):
            continue
        header = _PRIMARY_DIAGNOSTIC.match(line)
        if header is None or (expected_path is not None and header[2] != expected_path):
            return None
        try:
            start_line, start_column, end_line, end_column = map(int, header.groups()[2:])
        except ValueError:
            return None
        ranges.append([
            header[1].decode("ascii"),
            start_line - line_offset, start_column,
            end_line - line_offset, end_column,
        ])
    return ranges


def validate_diagnostic_ranges(
    ranges: Any, expected_codes: list[str], item: str
) -> None:
    if (
        not isinstance(ranges, list)
        or not ranges
        or any(
            not isinstance(row, list)
            or len(row) != 5
            or not isinstance(row[0], str)
            or any(type(value) is not int or value < 1 for value in row[1:])
            or row[1:3] > row[3:5]
            for row in ranges
        )
        or list(dict.fromkeys(row[0] for row in ranges)) != expected_codes
    ):
        raise ValueError(f"{item}: invalid diagnostic_ranges for expected public error codes")


def ranges_fit_source(ranges: list[list[Any]], source: str) -> bool:
    lines = source.split("\n")
    return all(
        line <= len(lines) and column <= len(lines[line - 1]) + 1
        for _, start_line, start_col, end_line, end_col in ranges
        for line, column in ((start_line, start_col), (end_line, end_col))
    )


def verify_probe_range_catalog(probes: dict[str, Any], *, required: bool) -> None:
    actual_ranges = {
        name: entry.get("diagnostic_ranges")
        for name, entry in probes.items()
        if entry["kind"] == "compile_fail"
    }
    if not required and all(ranges is None for ranges in actual_ranges.values()):
        return
    expected_ranges = {
        name: [list(row) for row in ranges]
        for name, ranges in PRIMARY_DIAGNOSTIC_RANGES.items()
    }
    if actual_ranges != expected_ranges:
        raise ValueError("compile_fail probe ranges drifted from PRIMARY_DIAGNOSTIC_RANGES")
