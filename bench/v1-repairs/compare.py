"""Compare frozen workaround, rebuilt workaround and direct V1 implementation."""
import argparse
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from bench_run import invoke, linux_launcher, schedule, sha256_file
from bench_compare import MIN_ROUNDS, noise_rules, statistics

# Each iteration contributes to stdout, including the post-replacement id.
CASES = {
    "replace_op": (b"20000100000\n", """class Op(val id: Long)
fun put(inout ops: MutableList<Op>, own item: Op): Unit {
    @operation@
}
fun main(): Unit {
    var ops = mutableListOf(Op(0L))
    var sum = 0L
    var i = 1L
    while (i <= 200000L) {
        put(&ops,Op(i))
        sum = sum + ops[0].id
        i = i + 1L
    }
    println("${sum}")
}
""", """val end = ops.size
    ops.add(item)
    ops.swap(0,end)
    val old = ops.removeLast()""", "ops[0] = item"),
    "map_index": (b"600000\n", """fun lookup(ids: Map<String,Int>, key: String): Int = ids[key] ?: 0
fun main(): Unit {
    val ids = mapOf("alpha" to 1, "beta" to 3)
    val words = listOf("alpha","beta")
    var sum = 0
    var i = 0
    while (i < 300000) {
        val n = @operation@
        sum = sum + n
        i = i + 1
    }
    println("${sum}")
}
""", "lookup(ids,words[i%2])", "ids[words[i%2]] ?: 0"),
    "compare_fields": (b"150000\n", """class Row(val key: String)
fun compare(x: Row,y: Row): Boolean = x.key < y.key
fun main(): Unit {
    val xs = listOf(Row("a"),Row("b"))
    var i = 0
    var sum = 0
    while (i < 300000) {
        if (@operation@) sum = sum + 1
        i = i + 1
    }
    println("${sum}")
}
""", "compare(xs[i%2],xs[1])", "xs[i%2].key < xs[1].key"),
}


def measure(frozen, candidate, out):
    compilers = {"frozen": frozen, "workaround": candidate, "direct": candidate}
    identities = {side: sha256_file(cli) for side, cli in compilers.items()}
    report = dict(host=platform.platform(), compilers=identities, builds={}, samples=[], summary={})
    launcher = linux_launcher(out) if sys.platform == "linux" else None
    for case, (_, template, workaround, direct) in CASES.items():
        for side, cli in compilers.items():
            name = case + "-" + side
            source = out / (name + ".ko")
            source.write_text(template.replace("@operation@", direct if side == "direct" else workaround))
            subprocess.run([cli, "build", source, "-o", out / name], check=True, timeout=120)
            report["builds"][name] = dict(source=sha256_file(source), binary=sha256_file(out / name))
    for iteration, case, side in schedule(list(CASES), list(compilers), MIN_ROUNDS):
        name = case + "-" + side
        row = invoke([str(out / name)], out, 60, CASES[case][0], launcher=launcher)
        if not row["ok"]:
            raise ValueError((name, row))
        if iteration:
            report["samples"].append(dict(iteration=iteration, name=name, **row))
    for name in report["builds"]:
        rows = [row for row in report["samples"] if row["name"] == name]
        if sorted(row["iteration"] for row in rows) != list(range(1, MIN_ROUNDS + 1)):
            raise ValueError(name)
        summary = report["summary"][name] = {}
        for key in ("wall_ms", "cpu_ms", "peak_rss_kib"):
            stats = statistics([row[key] for row in rows])
            summary[key] = dict(**stats, noise=noise_rules("run_" + key, stats))
        print(name, summary["wall_ms"])
    if identities != {side: sha256_file(cli) for side, cli in compilers.items()}:
        raise ValueError("compiler changed during measurements")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("frozen", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        report = measure(args.frozen.resolve(), args.candidate.resolve(), Path(tmp))
    with args.output.open("x") as handle:
        json.dump(report, handle, indent=2)
