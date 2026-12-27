#!/usr/bin/env python3
"""Unit tests for scripts/ownership_k02_shadow_fuzz.py."""

from pathlib import Path
import copy
import json
import stat
import sys
import tempfile
import unittest
from subprocess import CompletedProcess, TimeoutExpired
from unittest.mock import patch

SCRIPTS = Path(__file__).resolve().parents[1]
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import ownership_k02_shadow_fuzz as k02_fuzz  # noqa: E402


def seed_136_errors():
    # Two lookHandle(hy) calls in different scopes reuse the same earlier move.
    def at(byte, column, line=7, size=2):
        return {"source": "k02_s136.ko", "byte_start": byte, "byte_end": byte + size,
                "start": {"line": line, "column": column},
                "end": {"line": line, "column": column + size}}

    return [
        {"schema": "koven.diagnostic", "version": 1, "severity": "error", "code": "L0131",
         "message": "use of moved value", "primary": primary,
         "details": [
             {"kind": "label", "location": at(360, 157), "message": "value was moved here"},
             {"kind": "label", "location": at(184, 16, 6, 9), "message": "selected parameter declared here"},
         ]}
        for primary in [at(399, 196), at(432, 229)]
    ]


FAKE_CLI = """#!/usr/bin/env python3
import json, os, sys
if os.environ.get("KOVEN_OWNERSHIP_SHADOW_K02") != "1":
    raise SystemExit(2)
source = open(sys.argv[-1], encoding="utf-8").read()
if "k02_s0.ko" in sys.argv[-1]:
    sys.stderr.write(
        "ownership-shadow-k02: functions=6 agree_diag=0 agree_cleanup=5 without_unit_drops=0 divergences=0 out_of_scope=1 frontend_unsupported=0\\n"
        "ownership-shadow-k02: k02_s0.ko:8:1 main out-of-scope k02: no tracked move-only locals\\n"
    )
    raise SystemExit(0)
if "k02_s1.ko" in sys.argv[-1]:
    sys.stderr.write(
        "ownership-shadow-k02: functions=2 agree_diag=0 agree_cleanup=1 without_unit_drops=0 divergences=1 out_of_scope=0 frontend_unsupported=0\\n"
        "ownership-shadow-k02: k02_s1.ko:1:1 f diag-count-differs kernel=2 frontend=1\\n"
    )
else:
    sys.stderr.write(
        "ownership-shadow-k02: functions=6 agree_diag=1 agree_cleanup=0 without_unit_drops=4 divergences=0 out_of_scope=1 frontend_unsupported=0\\n"
        f"ownership-shadow-k02: {sys.argv[-1]}:8:1 main out-of-scope k02: no tracked move-only locals\\n"
    )
    for diagnostic in EXPECTED_ERRORS:
        print(json.dumps(diagnostic), file=sys.stderr)
raise SystemExit(1)
""".replace("EXPECTED_ERRORS", repr(seed_136_errors()))


class OwnershipK02ShadowFuzzTest(unittest.TestCase):
    def test_program_is_deterministic_per_seed(self):
        self.assertEqual(k02_fuzz.program(42), k02_fuzz.program(42))
        self.assertNotEqual(k02_fuzz.program(42), k02_fuzz.program(43))
        self.assertIn("class Handle", k02_fuzz.program(0))
        self.assertIn("fun f(own a: Handle, own b: Pure)", k02_fuzz.program(0))

    def test_transfer_matrix_covers_each_recovery_path_once(self):
        cases = list(k02_fuzz.transfer_cases())
        self.assertEqual(len(cases), 48)
        self.assertEqual(len({name for name, _, _ in cases}), 48)
        self.assertEqual(len({text for _, text, _ in cases}), 48)
        self.assertEqual(sum(not errors for _, _, errors in cases), 12)
        paths = set()
        for name, text, errors in cases:
            with self.subTest(name=name):
                self.assertRegex(name, r"^[^/\\]+\.ko$")
                body = text.splitlines()[6]
                kind, src, dest, spare = (("Handle", "a", "hx", "hy") if " = a;" in body
                                          else ("Pure", "b", "px", "py"))
                before, after = body.split(f" = {src}; ")
                moved = f"eat{kind}({src})" in before
                if before.endswith("var tmp"):
                    target, state = "tmp", "new"
                else:
                    self.assertTrue(before.endswith(dest))
                    target = dest
                    state = "empty" if f"eat{kind}({dest})" in before else "live"
                retry = f"look{kind}({src})" in after
                uses = f"look{kind}({target}); eat{kind}({target})"
                extra = f"eat{kind}({target}); look{kind}({src}); " if retry else ""
                self.assertTrue(after.startswith(f"{uses}; {extra}{target} = {spare}; {uses}"))
                paths.add((kind, "block {" in body, moved, state, retry))
                # Only a failed write into an empty target adds two initial bad uses.
                initial_errors = 0 if not moved else (3 if state == "empty" else 1)
                self.assertEqual(len(errors), initial_errors + (2 if retry else 0))
        self.assertEqual(len(paths), 48)

    def test_failed_binding_and_failed_replacement_keep_distinct_move_histories(self):
        def positions(fragment):
            [errors] = [errors for _, text, errors in k02_fuzz.transfer_cases()
                        if "block {" not in text and fragment in text]
            return [(e["primary"]["byte_start"], [d["location"]["byte_start"] for d in e["details"]])
                    for e in errors]

        # A failed initializer still binds tmp. Only its second consumption fails.
        self.assertEqual(positions("eatHandle(a); var tmp = a; lookHandle(tmp); "
                                   "eatHandle(tmp); eatHandle(tmp); lookHandle(a)"),
                         [(346, [332]), (392, [376, 114]), (409, [332, 184])])
        # A failed replacement leaves hx empty. Neither bad call may refresh its origin.
        self.assertEqual(positions("eatHandle(a); eatHandle(hx); hx = a; lookHandle(hx); "
                                   "eatHandle(hx); eatHandle(hx); lookHandle(a)"),
                         [(356, [332]), (370, [346, 184]), (385, [346, 114]),
                          (400, [346, 114]), (416, [332, 184])])

    def test_other_functions_cannot_mask_an_uncompared_seed(self):
        head = ("ownership-shadow-k02: functions=6 agree_diag=0 agree_cleanup=5 without_unit_drops=0 "
                "divergences=0 out_of_scope=1 frontend_unsupported=0\n")
        detail = "ownership-shadow-k02: k02_s0.ko:8:1 main out-of-scope k02: no tracked move-only locals\n"
        good = head + detail
        skipped = "ownership-shadow-k02: not compared (no ordinary ownership check ran)\n"
        bad = [
            (0, ""), (1, skipped), (2, good), (1, good),
            (0, good.replace("k02_s0.ko", "foreign.ko")),
            (0, good.replace("agree_cleanup=5 without_unit_drops=0",
                             "agree_cleanup=0 without_unit_drops=5")),
            (0, good.replace("main out-of-scope", "f out-of-scope")),
            (0, good.replace("functions=6", "functions=5").replace("cleanup=5", "cleanup=4")),
            (0, head.replace("out_of_scope=1 frontend_unsupported=0",
                             "out_of_scope=0 frontend_unsupported=1")),
        ]
        reports = [
            CompletedProcess([], code, "", text.replace("k02_s0.ko", f"k02_s{i}.ko"))
            for i, (code, text) in enumerate([(0, good), *bad])
        ]
        with tempfile.TemporaryDirectory() as tmp, patch.object(k02_fuzz.gate, "run_one", side_effect=reports):
            saved = Path(tmp) / "failed"
            stats, _, failures = k02_fuzz.fuzz(Path("kovenc"), range(len(reports)), 1, saved)
            self.assertEqual(len(failures), len(bad))
            self.assertEqual((stats["no_report"], stats["not_compared"]), (1, 1))
            self.assertEqual(stats["target_accepted"], 1)
            self.assertEqual(stats["target_rejected"], 0)
            self.assertFalse((saved / "k02_s0.ko").exists())
            for i in range(1, len(reports)):
                self.assertEqual((saved / f"k02_s{i}.ko").read_text(), k02_fuzz.program(i))

    def test_rejected_target_requires_diagnostics_in_this_seed_and_function(self):
        head = ("ownership-shadow-k02: functions=6 agree_diag=1 agree_cleanup=0 without_unit_drops=4 "
                "divergences=0 out_of_scope=1 frontend_unsupported=0\n"
                "ownership-shadow-k02: k02_s136.ko:8:1 main out-of-scope k02: no tracked move-only locals\n")
        pair = seed_136_errors()
        valid = "".join(json.dumps(record) + "\n" for record in pair)
        for errors in ("", valid.replace('"line": 7', '"line": 3', 1),
                       valid.replace("k02_s136.ko", "other.ko", 1),
                       valid.replace('"line": 7', '"line": 7.0', 1),
                       valid.replace("koven.diagnostic", "bad"), valid.replace("L0131", "L0001"),
                       valid.replace('"version": 1', '"version": true')):
            result = CompletedProcess([], 1, "", head + errors)
            with self.subTest(errors=errors), patch.object(k02_fuzz.gate, "run_one", return_value=result):
                verdict = k02_fuzz.judge(Path("cli"), "k02_s136.ko", Path("."), {}, pair)
                self.assertEqual(verdict[0], "failure")

    def test_seed_requires_each_error_in_order_with_its_own_history_and_formal(self):
        head = ("ownership-shadow-k02: functions=6 agree_diag=1 agree_cleanup=0 without_unit_drops=4 "
                "divergences=0 out_of_scope=1 frontend_unsupported=0\n"
                "ownership-shadow-k02: k02_s136.ko:8:1 main out-of-scope k02: no tracked move-only locals\n")

        def verdict(records):
            text = head + "".join(json.dumps(item) + "\n" for item in records)
            with patch.object(k02_fuzz.gate, "run_one", return_value=CompletedProcess([], 1, "", text)) as run:
                _, _, failures = k02_fuzz.fuzz(Path("cli"), [136], 1, None)
                run.assert_called_once()
                return failures

        pair = seed_136_errors()
        self.assertEqual(verdict(pair), [])
        cases = [pair[:1], pair[::-1], pair + pair[:1], [pair[0], pair[0]]]
        for key in ["primary", 0, 1]:
            wrong = copy.deepcopy(pair)
            target = wrong[1]["primary"] if key == "primary" else wrong[1]["details"][key]["location"]
            target["byte_start"] += 1
            cases.append(wrong)
        wrong = copy.deepcopy(pair)
        wrong[0]["details"].reverse()
        cases.append(wrong)
        for i, records in enumerate(cases):
            with self.subTest(case=i):
                self.assertEqual(len(verdict(records)), 1)

    def test_reinitialization_and_illegal_reuse_do_not_refresh_the_same_origin(self):
        _, errors = k02_fuzz.sample(824, "k02_s824.ko")
        self.assertEqual([e["primary"]["byte_start"] for e in errors], [531])
        self.assertEqual([label["location"]["byte_start"] for label in errors[0]["details"]], [517, 151])
        _, errors = k02_fuzz.sample(851, "k02_s851.ko")
        self.assertEqual([e["primary"]["byte_start"] for e in errors], [389, 402])
        self.assertEqual([[d["location"]["byte_start"] for d in e["details"]] for e in errors],
                         [[346], [346, 114]])

    def test_agreed_but_wrong_success_cannot_erase_two_errors(self):
        text = ("ownership-shadow-k02: functions=6 agree_diag=0 agree_cleanup=5 without_unit_drops=0 "
                "divergences=0 out_of_scope=1 frontend_unsupported=0\n"
                "ownership-shadow-k02: k02_s136.ko:8:1 main out-of-scope k02: no tracked move-only locals\n")
        with patch.object(k02_fuzz.gate, "run_one", return_value=CompletedProcess([], 0, "", text)):
            stats, _, failures = k02_fuzz.fuzz(Path("cli"), [136], 1, None)
            self.assertEqual((stats["target_accepted"], len(failures)), (0, 1))

    def test_clean_exit_must_not_hide_invalid_protocol(self):
        head = ("ownership-shadow-k02: functions=6 agree_diag=0 agree_cleanup=5 without_unit_drops=0 "
                "divergences=0 out_of_scope=1 frontend_unsupported=0\n"
                "ownership-shadow-k02: x.ko:8:1 main out-of-scope k02: no tracked move-only locals\n")
        for stdout, extra in (("unexpected", ""), ("", '{"severity": "bogus"}')):
            result = CompletedProcess([], 0, stdout, head + extra)
            with self.subTest(stdout=stdout), patch.object(k02_fuzz.gate, "run_one", return_value=result):
                self.assertEqual(k02_fuzz.judge(Path("cli"), "x.ko", Path("."), {}, [])[0], "failure")

    def test_transport_failure_preserves_siblings_and_the_failed_seed(self):
        normal = ("ownership-shadow-k02: functions=6 agree_diag=0 agree_cleanup=5 without_unit_drops=0 "
                  "divergences=0 out_of_scope=1 frontend_unsupported=0\n"
                  "ownership-shadow-k02: k02_s0.ko:8:1 main out-of-scope k02: no tracked move-only locals\n")
        outcomes = [
            CompletedProcess([], 0, "", normal),
            CompletedProcess([], 101, "", "panicked at"),
            TimeoutExpired(["kovenc"], 120),
            OSError("cannot launch"),
            UnicodeError("bad stderr"),
            CompletedProcess([], 1, "", ""),
        ]
        with tempfile.TemporaryDirectory() as tmp, patch.object(k02_fuzz.gate, "run_one", side_effect=outcomes):
            saved = Path(tmp) / "kept"
            stats, _, failures = k02_fuzz.fuzz(Path("kovenc"), range(6), 1, saved)
            self.assertEqual((stats["programs"], stats["target_accepted"], len(failures)), (6, 1, 5))
            self.assertEqual({p.name for p in saved.iterdir()}, {f"k02_s{i}.ko" for i in [1, 2, 3, 4, 5]})

    def test_fuzz_keeps_failing_seed_and_aggregates_counts(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            cli = root / "fake_kovenc.py"
            cli.write_text(FAKE_CLI, encoding="utf-8")
            cli.chmod(cli.stat().st_mode | stat.S_IXUSR)
            keep = root / "kept"

            stats, _, failures = k02_fuzz.fuzz(cli, [136, 1, 0], jobs=2, keep=keep)
            self.assertEqual(stats["programs"], 3)
            self.assertEqual(stats["agree_diag"], 1)
            self.assertEqual(stats["agree_cleanup"], 5)
            self.assertEqual(stats["target_accepted"], 1)
            self.assertEqual(stats["without_unit_drops"], 4)
            self.assertEqual(stats["target_rejected"], 1)
            self.assertEqual(len(failures), 1)
            self.assertTrue((keep / "k02_s1.ko").is_file())


if __name__ == "__main__":
    unittest.main()
