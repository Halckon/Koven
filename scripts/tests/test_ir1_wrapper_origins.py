from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from scripts.loan_kernel import ir1_wrapper_origins as wrappers


class WrapperOriginTests(unittest.TestCase):
    def test_forwarded_source_remains_live_until_last_use(self):
        for name, verdict, code in (
            ("last-use", "accept", None),
            ("live-source", "reject", "LOAN_CONFLICT"),
            ("wrong-branch", "reject", "RETURN_ORIGIN_MISMATCH"),
            ("wrong-leaf", "reject", "RETURN_ORIGIN_MISMATCH"),
        ):
            with self.subTest(name=name):
                source = wrappers.CORPUS / f"wrapper-origin-{name}.ko"
                result = wrappers.analyze_fixture(source, wrappers.FIXTURES[source.stem])
                self.assertEqual(result.verdict, verdict, result)
                self.assertEqual([item.code for item in result.diagnostics], [code] if code else [])
                self.assertTrue(wrappers.matches_graph(source, result))

    def changed(self, name, old, new, **neutral):
        source = wrappers.CORPUS / f"wrapper-origin-{name}.ko"
        text = source.read_text()
        self.assertIn(old, text)
        with TemporaryDirectory() as directory:
            changed = Path(directory, source.name)
            changed.write_text(text.replace(old, new))
            return wrappers.analyze_fixture(changed, replace(wrappers.FIXTURES[source.stem], **neutral))

    def test_swapping_leaf_formal_order_changes_wrapper_origin(self):
        result = self.changed("last-use", "borrow spare: Holder, borrow selected: Holder",
                              "borrow selected: Holder, borrow spare: Holder", leaf_parameters=("selected", "spare"))
        self.assertEqual(result.verdict, "reject", result)
        self.assertEqual(result.diagnostics[0].local, "second")

    def test_each_normal_return_is_checked(self):
        result = self.changed("wrong-branch", "return leaf(source, second)", "return leaf(second, source)",
                              calls=(("second", "source"), ("second", "source")))
        self.assertEqual(result.verdict, "accept", result)
        result = self.changed("wrong-branch", "return leaf(second, source)", "return leaf(source, second)",
                              calls=(("source", "second"), ("source", "second")))
        self.assertEqual([d.local for d in result.diagnostics], ["second", "second"])

    def test_other_return_shapes_are_outside_this_slice(self):
        source = wrappers.CORPUS / "wrapper-origin-last-use.ko"
        for calls in ((), (("second", "temporary"),), (("second",),), (("second", "source"),) * 3):
            with self.subTest(calls=calls):
                fixture = replace(wrappers.FIXTURES[source.stem], calls=calls)
                self.assertEqual(wrappers.analyze_fixture(source, fixture).verdict, "unsupported")

    def test_compiler_failure_is_never_a_semantic_match(self):
        source = wrappers.CORPUS / "wrapper-origin-wrong-branch.ko"
        for verdict in ("ERROR", "TIMEOUT", "OUT_OF_SCOPE"):
            self.assertFalse(wrappers.matches_compiler(source, {"verdict": verdict}))
