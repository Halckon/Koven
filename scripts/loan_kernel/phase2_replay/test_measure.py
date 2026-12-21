"""测量报告保证跳过项不会降低分位数，开关两侧确实经过同一检查。"""

import unittest

from measure import read_replay, verify_check


class MeasurementTest(unittest.TestCase):
    def test_empty_cells_do_not_lower_the_cost_or_size_distributions(self):
        data = """file start status init_ns projection_ns analysis_ns tracked blocks edges owners opens peak
0 - ready 20 - - - - - - - -
0 0 trivial - 5 - 0 2 1 0 0 0
0 7 accept - 6 90 2 - - - - -
0 9 reject - 8 40 4 5 6 2 2 1
0 12 out_of_scope - 3 - - - - - - -
1 - types 8 - - - - - - - -
""".replace(" ", "\t").replace("-", "")
        rows = read_replay(data, 2)
        self.assertEqual(rows["analysis_ns"], [90, 40])
        self.assertEqual(rows["projection_ns"], [5, 6, 8, 3])
        self.assertEqual(rows["init_ns"], [20])
        self.assertEqual(rows["tracked"], [0, 2, 4])
        self.assertEqual(rows["blocks"], [2, 5])
        self.assertEqual(rows["peak"], [0, 1])
        with self.assertRaises(ValueError):
            read_replay(data, 3)
        for broken in (
            data.replace("ready", "path"),
            data.replace("0\t7\t", "0\t9\t"),
            data.replace("0\t7\t", "2\t7\t"),
            data.replace("reject", "unknown"),
            data.replace("\t90\t", "\t-1\t"),
            data.replace("\t90\t", "\t\t"),
            data.replace("\t6\t2\t2\t", "\t\t2\t2\t"),
        ):
            with self.subTest(broken=broken), self.assertRaises(ValueError):
                read_replay(broken, 2)
        # 函数数不变、少分析一个函数的复测不能算作提速。
        for changed in (data.replace("accept\t\t6\t90\t2", "trivial\t\t6\t\t0"),
                        data.replace("0\t7\t", "0\t8\t"),
                        data.replace("\t6\t2\t2\t", "\t7\t2\t2\t")):
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                read_replay(changed, 2, rows["functions"])
        read_replay(data.replace("\t90\t", "\t37\t"), 2, rows["functions"])

    def test_nonempty_shadow_report_required_only_with_switch_on(self):
        report = "ownership-shadow: functions=1 agree=1 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
        verify_check("", "", "off")
        verify_check("", report, "on")
        for side, stderr in (("off", report), ("on", ""), ("on", report + "unrelated diagnostic")):
            with self.subTest(side=side, stderr=stderr), self.assertRaises(ValueError):
                verify_check("", stderr, side)
