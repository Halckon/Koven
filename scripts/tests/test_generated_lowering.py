"""SPEC-1350、1327：随机 lowering 程序的参考解释器、生成器与裁决合同。

golden 输出由 Guide 09/10/12 的规则手算；不得用解释器或编译器输出回填。
"""
import contextlib
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
import unittest.mock

from scripts import check_generated_lowering as check
from scripts import generated_lowering as ir
from scripts import generated_lowering_cases as generator


def resource(tag, n=0):
    return ["new", "Res", [["str", tag], ["int", n]]]


def execute(body, *, params=(), ret="Unit", functions=None, calls=None):
    functions = {**(functions or {}), "f": {"params": list(params), "ret": ret, "body": body}}
    return ir.Interpreter(functions).run(calls or [["do", ["call", "f", []]]]).splitlines()


class OracleTests(unittest.TestCase):
    def test_return_value_is_formed_before_reverse_scope_cleanup(self):
        tell = {"params": [["", "r", "Res"]], "ret": "Int",
                "body": [["print", ["field", "r", "tag"]], ["return", ["field", "r", "n"]]]}
        output = execute(
            [["val", "a", None, resource("a", 1)],
             ["if", ["bool", True], [["val", "b", None, resource("b")],
                                     ["return", ["call", "tell", [["var", "a"]]]]], []]],
            ret="Int", functions={"tell": tell}, calls=[["print", ["interp", [["call", "f", []]]]]])
        self.assertEqual(output, ["a", "drop b", "drop a", "1"])

    def test_error_propagation_cleans_locals_and_transfers_the_original_error(self):
        load = {"params": [], "ret": "Result<Int, Res>", "body": [["return", ["err", resource("error", 7)]]]}
        output = execute(
            [["for", "i", ["int", 0], ["int", 3], [
                ["val", "g", None, resource("guard")],
                ["val", "v", None, ["try", ["call", "load", []]]], ["print", ["str", "unreachable"]]]]],
            ret="Result<Int, Res>", functions={"load": load}, calls=[
                ["val", "r", None, ["call", "f", []]],
                ["whenres", "r", [], [["print", ["interp", [["field", "r.error", "n"]]]]]], ["print", ["str", "end"]]])
        self.assertEqual(output, ["drop guard", "7", "end", "drop error"])

    def test_elvis_evaluates_left_once_and_fallback_only_when_absent(self):
        trace = lambda name, value: {"params": [], "ret": "Int?", "body": [["print", ["str", name]], ["return", value]]}
        functions = {"zero": trace("zero", ["int", 0]), "none": trace("none", ["null"]), "alt": trace("alt", ["int", 9])}
        output = execute([["print", ["interp", [["elvis", ["call", left, []], ["call", "alt", []]]]]]
                          for left in ("zero", "none")], functions=functions)
        self.assertEqual(output, ["zero", "0", "none", "alt", "9"])

    def test_break_and_continue_clean_only_the_abandoned_scope(self):
        output = execute([
            ["val", "outer", None, resource("outer")],
            ["for", "i", ["int", 0], ["int", 5], [
                ["val", "g", None, ["new", "Res", [["interp", ["g", ["var", "i"]]], ["var", "i"]]]],
                ["if", ["bin", "==", ["var", "i"], ["int", 0]], [["continue"]], []],
                ["if", ["bin", "==", ["var", "i"], ["int", 1]], [["break"]], []]]],
            ["print", ["str", "after"]]])
        self.assertEqual(output, ["drop g0", "drop g1", "after", "drop outer"])

    def test_loop_reassignment_drops_each_old_value_once_and_keeps_the_last(self):
        output = execute([
            ["var", "g", None, resource("first", 9)],
            ["for", "i", ["int", 0], ["int", 3], [
                ["if", ["bin", ">", ["var", "i"], ["int", 0]],
                 [["assign", "g", ["new", "Res", [["interp", ["g", ["var", "i"]]], ["var", "i"]]]]], []],
                ["print", ["interp", ["round ", ["field", "g", "n"]]]]]],
            ["print", ["interp", ["after ", ["field", "g", "n"]]]]])
        self.assertEqual(output, ["round 9", "drop first", "round 1", "drop g1", "round 2", "after 2", "drop g2"])

    def test_loop_whose_only_exit_is_return_drops_outer_values_on_that_exit(self):
        output = execute([
            ["val", "outer", None, resource("outer")], ["var", "i", None, ["int", 0]],
            ["loop", [
                ["assign", "i", ["bin", "+", ["var", "i"], ["int", 1]]],
                ["val", "g", None, ["new", "Res", [["interp", ["g", ["var", "i"]]], ["var", "i"]]]],
                ["if", ["bin", ">", ["var", "i"], ["int", 1]], [["return", ["var", "i"]]], []]]]],
            ret="Int", calls=[["print", ["interp", [["call", "f", []]]]]])
        self.assertEqual(output, ["drop g1", "drop g2", "drop outer", "2"])

    def test_list_writes_drop_old_element_and_owner_drops_from_high_index(self):
        output = execute([
            ["val", "kept", None, resource("kept")],
            ["var", "xs", None, ["listof", "mutableListOf", [resource("a"), resource("b"), resource("c")]]],
            ["set", "xs", ["int", 0], resource("n")],
            ["val", "taken", None, ["method", "xs", "removeAt", [["int", 1]]]],
            ["do", ["method", "xs", "add", [["move", "kept"]]]],
            ["print", ["str", "end"]]])
        self.assertEqual(output, ["drop a", "end", "drop b", "drop kept", "drop c", "drop n"])

    def test_inout_mutation_reaches_the_caller_and_own_parameter_drops_in_callee(self):
        edit = {"params": [["inout", "ys", "MutableList<Res>"], ["own", "r", "Res"]], "ret": "Unit",
                "body": [["do", ["method", "ys", "clear", []]], ["print", ["str", "edited"]]]}
        output = execute([
            ["var", "xs", None, ["listof", "mutableListOf", [resource("a"), resource("b")]]],
            ["do", ["call", "edit", [["inout", "xs"], resource("arg")]]],
            ["print", ["interp", [["size", "xs"]]]]], functions={"edit": edit})
        self.assertEqual(output, ["drop b", "drop a", "edited", "drop arg", "0"])

    def test_programs_outside_the_domain_are_rejected(self):
        moved = [["val", "a", None, resource("a")], ["val", "b", None, ["move", "a"]],
                 ["print", ["field", "a", "tag"]]]
        for body in (moved, [["print", ["interp", [["var", "missing"]]]]], [["loop", []]],
                     [["val", "xs", None, ["listof", "listOf", []]], ["print", ["interp", [["index", "xs", ["int", 0]]]]]],
                     [["print", ["interp", [["bin", "+", ["int", 2**31 - 1], ["int", 1]]]]]]):
            with self.subTest(body=body), self.assertRaises(ir.InvalidProgram):
                execute(body)

    def test_renderer_parenthesizes_nested_operators_and_marks_inout(self):
        nested = ["bin", "==", ["elvis", ["var", "a"], ["int", 1]], ["bin", "+", ["int", 2], ["int", 3]]]
        self.assertEqual(ir.expression(nested), "(a ?: 1) == (2 + 3)")
        self.assertEqual(ir.expression(["call", "edit", [["inout", "xs"], ["move", "r"]]]), "edit(&xs, r)")
        with self.assertRaises(ir.InvalidProgram):
            ir.expression(["str", 'quote"'])


class GeneratorTests(unittest.TestCase):
    def test_same_seed_is_reproducible_and_version_locked(self):
        cases = [generator.generate(1, index) for index in range(12)]
        self.assertEqual(cases, [generator.generate(1, index) for index in range(12)])
        self.assertNotEqual(cases[0]["functions"], generator.generate(2, 0)["functions"])
        encoded = json.dumps(cases, sort_keys=True).encode()
        # 改变生成结果必须同时提升 GENERATOR_VERSION，否则旧报告中的种子无法对应源码。
        self.assertEqual((generator.GENERATOR_VERSION, hashlib.sha256(encoded).hexdigest()),
                         ("generated-lowering-v4", "7ee23c61202f1d00848659d4e583aa3d9a7165c959d673bcc7414261e3dbb346"))

    def test_non_null_fact_inside_a_block_does_not_reach_the_outer_scope(self):
        # `if (b) { val v = p ?: return 0 }` 之后 p 仍可空；当成 Int 使用会把正确的拒绝误报为缺陷。
        builder = generator.Builder(generator.Draw(1, 0, 0), "s1c0")
        outer = builder.declare("p", "Int?")

        def narrow(_count):
            outer.ty = "Int"
            self.assertEqual([item.name for item in builder.visible("Int")], ["p"])
            return []

        with unittest.mock.patch.object(builder, "sequence", narrow):
            builder.nested()
        self.assertEqual(builder.visible("Int"), [])
        self.assertEqual([item.name for item in builder.visible("Int?")], ["p"])

    def test_default_scale_reaches_every_required_family(self):
        features = {feature for index in range(240) for feature in generator.generate(1, index)["features"]}
        for family in generator.FAMILIES:
            self.assertTrue(any(name == family or name.split(":")[0] == family for name in features), family)
        for ty in generator.ELVIS:
            self.assertIn(f"elvis:{ty}", features)

    def test_helper_bodies_only_name_their_own_parameters_and_locals(self):
        # 解释器只有执行到分支才会发现越界名称；helper 不得引用生成时调用方的局部。
        def walk(node, declared, used):
            if isinstance(node, list) and node and isinstance(node[0], str):
                if node[0] in ("val", "var") and len(node) == 4:
                    declared.add(node[1])
                elif node[0] in ("for", "foreach"):
                    declared.add(node[1])
                elif node[0] in ("var", "move"):
                    used.add(node[1].split(".")[0])
            for child in node if isinstance(node, list) else ():
                walk(child, declared, used)

        helpers = 0
        for index in range(400):
            case = generator.generate(5, index)
            for name, function in case["functions"].items():
                declared, used = {param for _, param, _ in function["params"]}, set()
                walk(function["body"], declared, used)
                helpers += "relay" in name
                self.assertLessEqual(used, declared, f"case {index} {name}")
        self.assertGreater(helpers, 0)

    def test_shrinking_stays_in_domain_and_removes_unreachable_helpers(self):
        # 剥掉判空、作用域或 return 的候选必须以 InvalidProgram 丢弃，不能让缩减器崩溃。
        for index in range(40):
            case = generator.generate(1, index)
            size = len(ir.program([case])["source"])
            candidates = list(ir.shrink_candidates(case))
            with self.subTest(index=index):
                self.assertTrue(any(len(ir.program([item])["source"]) < size for item in candidates))
                for item in candidates:
                    self.assertEqual(item["functions"], ir.closure(item["functions"], item["calls"]))


class VerdictTests(unittest.TestCase):
    PREFIX = "error: native build failed: "

    def test_only_exact_unimplemented_text_is_not_a_defect(self):
        lowering = self.PREFIX + "native object {}: frontend lowering failed with {}"
        for text, reason in ((lowering.format("UnsupportedSource", "UnsupportedNode"), "UnsupportedNode"),
                             (self.PREFIX + "ownership analysis contains deferred codegen facts", "deferred")):
            result = check.build_failure(2, text.encode())
            self.assertIsInstance(result, check.Unimplemented)
            self.assertEqual(str(result), reason)
        for code, text, kind, witness in (
                (2, lowering.format("InvalidModel", "InvalidModel"), "lowering_error", "InvalidModel"),
                (2, lowering.format("InvalidModel", "InvalidSsa"), "lowering_error", "InvalidSsa"),
                (2, lowering.format("InvalidModel", "MissingFact"), "lowering_error", "MissingFact"),
                (2, lowering.format("UnsupportedSource", "InstanceLimitExceeded"), "lowering_error", "InstanceLimitExceeded"),
                (2, self.PREFIX + "native object Backend: Unsupported", "compiler_error", "Backend"),
                (1, "error[L0131] main.ko:1:1-1:2: use of moved value", "unexpected_frontend_rejection", "L0131"),
                (101, "thread 'main' panicked", "compiler_crash", "exit 101"),
                (-11, lowering.format("UnsupportedSource", "UnsupportedNode"), "compiler_crash", "exit -11")):
            with self.subTest(text=text):
                result = check.build_failure(code, text.encode())
                self.assertIsInstance(result, check.Failure)
                self.assertEqual((result.kind, result.witness), (kind, witness))

    def test_output_witness_separates_drop_order_and_text(self):
        for actual, witness in ((b"a\ndrop y\n", "missing-drop"), (b"a\ndrop x\ndrop y\ndrop y\n", "extra-drop"),
                                (b"a\ndrop y\ndrop x\n", "order"), (b"b\ndrop x\ndrop y\n", "text")):
            with self.subTest(actual=actual):
                self.assertEqual(check.output_failure(b"a\ndrop x\ndrop y\n", actual).witness, witness)

    def test_bisection_isolates_each_case_and_reports_composition(self):
        cases = [dict(id=f"c{index}", features=[]) for index in range(4)]

        class Fake:
            def check(self, group, name):
                names = {case["id"] for case in group}
                if self.mode == "single" and "c2" in names:
                    raise check.Failure("native", "native_output_mismatch", "order")
                if self.mode == "single" and "c1" in names:
                    raise check.Unimplemented("UnsupportedNode")
                if self.mode == "composition" and len(names) == 4:
                    raise check.Failure("native", "process_crash", "exit -11")

        fake = Fake()
        fake.mode = "single"
        self.assertEqual([row["status"] for row in check.verify(fake, cases, "p")],
                         ["pass", "unimplemented", "defect", "pass"])
        fake.mode = "composition"
        rows = check.verify(fake, cases, "p")
        self.assertEqual([row["status"] for row in rows], ["defect", "pass", "pass", "pass"])
        self.assertEqual(rows[0]["failure"].kind, "process_crash")

    def test_summary_fails_on_defects_lost_cases_and_uncovered_families(self):
        case = lambda index, features: dict(id=f"c{index}", features=features)
        passed = [dict(case=case(0, list(generator.FAMILIES)), status="pass")]
        self.assertEqual(check.summarize(passed, 1)["problems"], [])
        self.assertTrue(check.summarize(passed, 2)["problems"])
        self.assertTrue(check.summarize([*passed, dict(case=case(1, []), status="defect")], 2)["problems"])
        silent = [dict(case=case(0, list(generator.FAMILIES)), status="unimplemented", reason="UnsupportedNode")]
        self.assertIn("no passing case", check.summarize(silent, 1)["problems"][0])

    def test_known_defect_must_reproduce_with_the_same_fingerprint(self):
        # 清单为空时仍须守住复核规则，因此用固定样例而不是真实条目。
        known = dict(fingerprint=("build", "lowering_error", "MissingFact"), stdout="", source="")
        patch = unittest.mock.patch.dict(generator.KNOWN_DEFECTS, {"sample": known}, clear=True)
        patch.start()
        self.addCleanup(patch.stop)

        class Fake:
            def check_source(self, source, stdout, name):
                if self.error is not None:
                    raise self.error

        fake = Fake()
        fake.error = check.Failure(*known["fingerprint"])
        self.assertEqual(check.recheck_known(fake), [])
        for error in (None, check.Unimplemented("UnsupportedNode"), check.Failure("native", "process_crash", "exit -11")):
            fake.error = error
            with self.subTest(error=error):
                self.assertEqual(len(check.recheck_known(fake)), len(generator.KNOWN_DEFECTS))

    def test_negative_seed_is_rejected_before_any_artifact_is_written(self):
        with tempfile.TemporaryDirectory() as parent:
            artifacts = Path(parent) / "evidence"
            with contextlib.redirect_stderr(io.StringIO()) as stderr, self.assertRaises(SystemExit) as raised:
                check.main(["--artifacts", str(artifacts), "--seed", "-1"])
            self.assertEqual(raised.exception.code, 2)
            self.assertIn("non-negative", stderr.getvalue())
            self.assertFalse(artifacts.exists())

    def test_command_reports_a_compiler_that_prints_the_wrong_output(self):
        with tempfile.TemporaryDirectory() as directory:
            compiler = Path(directory) / "kovenc"
            compiler.write_text('#!/bin/sh\nprintf "#!/bin/sh\\necho wrong\\n" > "$4"\nchmod +x "$4"\n')
            compiler.chmod(0o755)
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as stderr:
                code = check.main(["--artifacts", f"{directory}/run", "--kovenc", str(compiler), "--cases", "1",
                                   "--minimize-seconds", "0"])
            report = json.loads((Path(directory) / "run/report.json").read_text())
        self.assertEqual((code, report["defects"], report["passed"]), (1, 1, 0))
        self.assertEqual(report["defect_records"][0]["kind"], "native_output_mismatch")
        self.assertIn("1 defect(s)", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
