"""在同一份本地字段调用源码上核对 Rust 的静态接受与指定 kovenc 的运行输出。"""

import argparse
from itertools import product
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from . import field_matrix_host, kernel_differential as diff


def controls(observe_drop):
    declaration = "class Holder(var left: String, var right: String)"
    if observe_drop:
        declaration += ' { deinit() { println("drop"); println(this.left); println(this.right) } }'
    for slot, order, read in product(("val", "var"), ("positional", "reverse"), ("left", "right")):
        target = "right" if read == "left" else "left"
        arguments = (f"h.{read}, &h.{target}" if order == "positional"
                     else f"target = &h.{target}, seen = h.{read}")
        source = (declaration + "\n"
                  "fun visit(borrow seen: String, inout target: String): Unit {\n"
                  '    println(seen); println(target); target = "written"; println(target); println(seen)\n}\n'
                  f'fun main(): Unit {{ {slot} h = Holder("left", "right"); visit({arguments}) }}\n')
        lines = [read, target, "written", read]
        if observe_drop:
            # 析构读取声明顺序的 left、right，与调用中的实参顺序独立。
            lines.extend(("drop", "written" if target == "left" else "left",
                          "written" if target == "right" else "right"))
        yield f"{slot}-{order}-{read}", source.encode(), ("\n".join(lines) + "\n").encode()


def compare(compiler, directory):
    compiler = compiler.resolve(strict=True)
    cases = {}
    for observe_drop in (False, True):
        group = "deinit" if observe_drop else "plain"
        for name, data, expected in controls(observe_drop):
            source = directory / group / name / "main.ko"
            source.parent.mkdir(parents=True)
            source.write_bytes(data)
            cases[source] = (data, expected)

    status, rows = field_matrix_host.run(list(cases), local_owner=True)
    if status != "OK" or len(rows) != len(cases):
        raise ValueError(f"Rust host: {status}, {len(rows)}/{len(cases)} rows")
    for (source, (data, expected)), row in zip(cases.items(), rows):
        case = source.relative_to(directory)
        if row != ("ACCEPT", None, None, None):
            raise ValueError(f"{case}: Rust result {row}")
        if source.read_bytes() != data:
            raise ValueError(f"{case}: source changed during Rust replay")
        checked = diff.v1_check(compiler, source)
        if checked["verdict"] != "ACCEPT":
            raise ValueError(f"{case}: kovenc check {checked}")
        if source.read_bytes() != data:
            raise ValueError(f"{case}: source changed during check")
        ran = subprocess.run([str(compiler), "run", source.name], cwd=source.parent, capture_output=True, timeout=60)
        if source.read_bytes() != data:
            raise ValueError(f"{case}: source changed during native run")
        if (ran.returncode, ran.stdout, ran.stderr) != (0, expected, b""):
            raise ValueError(f"{case}: run exited {ran.returncode}, stdout={ran.stdout!r}, "
                             f"stderr={ran.stderr!r}, expected={expected!r}")
    return len(cases)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        compiler = args.compiler.resolve(strict=True)
        digest = diff.sha256(compiler)
        with TemporaryDirectory() as tmp:
            count = compare(compiler, Path(tmp))
        if diff.sha256(compiler) != digest:
            raise ValueError("compiler changed during native replay")
        print(f"kovenc SHA-256 {digest}  {count}/{count} native outputs matched")
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
