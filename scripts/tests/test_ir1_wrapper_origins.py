import argparse
from dataclasses import replace
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from scripts.loan_kernel import ir1_wrapper_origins as wrappers


def native_controls():
    """从同一已冻结的正例生成两个运行对照，原样例及其既有工具错误保留。"""
    source = wrappers.CORPUS / "wrapper-origin-last-use.ko"
    original = source.read_text(encoding="utf-8")
    baseline = wrappers.FIXTURES[source.stem]
    for first, second, expected in (("source", "other", b"taken\nborrowed\ntaken\n"),
                                    ("other", "source", b"taken\nother\ntaken\n")):
        text = original
        for old, new in (
            ("println(h.name)", 'println("taken")'),
            ("= nameOf(source, other)", f"= nameOf({first}, {second})"),
            ("consume(other)\n    println(view)\n    consume(source)",
             f"consume({second})\n    println(view)\n    consume({first})"),
        ):
            if text.count(old) != 1:
                raise ValueError(f"{source.name}: 原生对照缺少唯一锚点 {old!r}")
            text = text.replace(old, new)
        fixture = replace(baseline, actuals=(first, second), move_while_live=second, move_after_use=first)
        yield text, fixture, expected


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

    def test_caller_relocates_the_same_wrapper_source_to_either_actual(self):
        with TemporaryDirectory() as directory:
            source = Path(directory, "main.ko")
            for text, fixture, _ in native_controls():
                with self.subTest(actuals=fixture.actuals):
                    source.write_text(text, encoding="utf-8")
                    self.assertEqual(wrappers.analyze_fixture(source, fixture).verdict, "accept")
                    # 保留实参次序，改为先移动实际来源，应在 move 处拒绝并标出第一个实参。
                    first, second = fixture.actuals
                    valid = f"consume({second})\n    println(view)\n    consume({first})"
                    invalid = f"consume({first})\n    println(view)\n    consume({second})"
                    source.write_text(text.replace(valid, invalid), encoding="utf-8")
                    bad = replace(fixture, move_while_live=first, move_after_use=second)
                    result = wrappers.analyze_fixture(source, bad)
                    diagnostic, = result.diagnostics
                    self.assertEqual((result.verdict, diagnostic.code, diagnostic.local),
                                     ("reject", "LOAN_CONFLICT", first))
                    self.assertEqual(diagnostic.conflict_span, wrappers._span(source, 9, first.encode(), b"nameOf("))

    def test_two_shared_arguments_with_one_owner_keep_the_selected_second_loan(self):
        source = wrappers.CORPUS / "wrapper-origin-live-source.ko"
        text = (source.read_text(encoding="utf-8")
                .replace("from source = leaf(second, source)", "from second = leaf(source, second)")
                .replace("nameOf(source, other)", "nameOf(source, source)"))
        fixture = replace(wrappers.FIXTURES[source.stem], wrapper_from="second",
                          calls=(("source", "second"),), actuals=("source", "source"))
        with TemporaryDirectory() as directory:
            probe = Path(directory, source.name)
            probe.write_text(text, encoding="utf-8")
            result = wrappers.analyze_fixture(probe, fixture)
        self.assertEqual(result.verdict, "reject")
        diagnostic, = result.diagnostics
        self.assertEqual((diagnostic.code, diagnostic.local), ("LOAN_CONFLICT", "source"))
        self.assertEqual((diagnostic.span.start, diagnostic.span.end), (437, 443))
        self.assertEqual((diagnostic.conflict_span.start, diagnostic.conflict_span.end), (417, 423))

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


def compare_native(compiler):
    """重放两种实参次序；要求中立图接受、原生退出 0、标准错误为空且输出逐字节一致。"""
    compiler = compiler.resolve(strict=True)
    print(f"kovenc SHA-256 {wrappers.tdv.sha256(compiler)}", flush=True)
    for text, fixture, expected in native_controls():
        with TemporaryDirectory() as directory:
            source = Path(directory, "main.ko")
            source.write_text(text, encoding="utf-8")
            result = wrappers.analyze_fixture(source, fixture)
            if result.verdict != "accept":
                raise SystemExit(f"{fixture.actuals}: 离线判定 {result}")
            native = subprocess.run([str(compiler), "run", source.name], cwd=directory,
                                    capture_output=True, timeout=60)
            if native.returncode or native.stderr or native.stdout != expected:
                raise SystemExit(f"{fixture.actuals}: 退出 {native.returncode}, stdout={native.stdout!r}, "
                                 f"stderr={native.stderr!r}, 预期 {expected!r}")
        print(f"{fixture.actuals}: {expected!r}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=compare_native.__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    compare_native(parser.parse_args().compiler)
