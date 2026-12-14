"""Linux native launches must measure the workload even below Python's RSS."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import bench_run as bench


@unittest.skipUnless(sys.platform == "linux", "Linux wait4 accounting")
class LinuxLaunch(unittest.TestCase):
    def test_small_workloads_remain_distinct_under_a_large_parent(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            program = work / "touch-pages"
            subprocess.run(["cc", "-x", "c", "-", "-o", program], check=True, text=True, input="""
#include <stdlib.h>
int main(int argc, char **argv) {
    size_t n = atoi(argv[1]) * 1024 * 1024;
    volatile char *p = malloc(n);
    if (!p) return 2;
    for (size_t i = 0; i < n; i += 4096) p[i] = 1;
    return 0;
}
""")
            padding = bytearray(64 * 1024 * 1024)
            launcher = bench.linux_launcher(work)
            peaks = []
            for mb in (4, 16):
                command = [str(program), str(mb)]
                row = bench.invoke(command, work, 5, b"", launcher=launcher)
                self.assertTrue(row["ok"], row)
                self.assertGreater(row["wall_ms"], 0)
                peaks.append(row["peak_rss_kib"])
            self.assertLess(peaks[0], 12 * 1024, peaks)
            self.assertGreater(peaks[1] - peaks[0], 8 * 1024, peaks)
            self.assertEqual(len(padding), 64 * 1024 * 1024)

    def test_inner_status_streams_and_group_timeout(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            launcher = bench.linux_launcher(work)
            for command, expected in [("echo ok; echo err >&2", 0), ("exit 9", 9), ("kill -TERM $$", -15)]:
                row = bench.invoke(["/bin/sh", "-c", command], work, 5, b"ok\n", b"err\n", launcher)
                self.assertEqual(row["exit_code"], expected)
                self.assertEqual(row["ok"], expected == 0)
            row = bench.invoke(["/bin/true"], work, 5, b"wrong", launcher=launcher)
            self.assertFalse(row["ok"])
            row = bench.invoke(["/bin/sh", "-c", "sleep 10 & wait"], work, 0.2, b"", launcher=launcher)
            self.assertTrue(row["timed_out"])
            self.assertFalse(row["ok"])
            self.assertIsNone(row["peak_rss_kib"])
            self.assertLess(row["wall_ms"], 3000)
