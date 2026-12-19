"""E02 隔离副本：检验三种顺序容器 getOrNull 的受信私有实现。"""

import argparse
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

from . import kernel_differential as diff


ROOT = Path(__file__).resolve().parents[2]
SNIPPETS = Path(__file__).with_suffix("")
CHECKER = Path("crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker")
CONTRACTS = Path("crates/lang-frontend/src/ownership_checking/compilation_unit/contracts.rs")
STANDARD = Path("crates/lang-std/koven/algorithms/transforms.ko")
ELVIS = Path("crates/lang-codegen/src/ssa/refine/elvis.rs")
KINDS = {"Array": "arrayOf", "List": "listOf", "MutableList": "mutableListOf"}
UNSUPPORTED = (2, b"", b"error: native build failed: native object UnsupportedSource: "
                       b"frontend lowering failed with UnsupportedNode\n")


def build(directory):
    """只对临时工作区做串行增量构建，禁用调试符号以减少磁盘占用。"""
    subprocess.run(
        ["cargo", "build", "--locked", "--offline", "-p", "lang-cli", "--bin", "kovenc",
         "--config", "profile.dev.debug=0", "--target-dir", str(directory / "target")],
        cwd=directory, check=True,
    )
    return directory / "target/debug/kovenc"


def insert(path, marker, fragment, *, after=False):
    original = path.read_text()
    if original.count(marker) != 1:
        raise ValueError(f"cannot locate unique insertion point in {path}")
    path.write_text(original.replace(marker, marker + fragment if after else fragment + marker))


def install(directory):
    """在内建准入完成后绑定私有扩展。不可达调用、可空或未闭合的元素继续走内建描述符。"""
    insert(directory / CHECKER / "container/get_or_null.rs",
           "        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {", """
        if falls_through && element_type != result_type
            && super::super::type_graph::ConcreteTypes::default()
                .is_concrete(self.signatures.types(), element_type)?
        {
            self.e02_lookup(expression, callee, arguments, checked_receiver.ty,
                            element_type, result_type, call_span)?;
            return Ok(result);
        }
""")
    with (directory / CHECKER / "calls/trusted_extension.rs").open("a") as target:
        target.write((SNIPPETS / "bind.rs").read_text())
    # 内建 receiver 和 index 均无可展示的参数声明。保留调用事实，仅滤掉私有实现的声明区间。
    for marker in ("source_receiver_span(typed, call.target())",
                   "source_parameter_span(typed, call.target(), parameter_index, call_id)?"):
        insert(directory / CONTRACTS, marker,
               ".filter(|_| typed.signatures().e02_private_read(names, call.target()).is_none())",
               after=True)
    with (directory / STANDARD).open("a") as target:
        for kind in KINDS:
            target.write(f"""
private borrow fun <T : Copyable> {kind}<T>.e02Read(own index: Int): T? {{
    if (index < 0 || index >= this.size) {{ return null }}
    return this[index]
}}
""")


def install_elvis(directory):
    insert(directory / ELVIS,
           "    } else if let Some(lookup) = inputs.typed.container_get_or_null(at(source)) {", """
    } else if std::env::var_os("KOVEN_E02_DISABLE_ELVIS").is_none()
        && e02_lookup(inputs, at(source), payload, wrapper)
    {
        if !lookup_payload_supported() || inputs.typed.expression_falls_through(at(left)) != Some(true) {
            return None;
        }
""")
    with (directory / ELVIS).open("a") as target:
        target.write((SNIPPETS / "elvis.rs").read_text())


def reject(binary, source, code, anchor, *, root=None):
    """仅接受指定字节区间的单条错误，调用者再核对两侧完整诊断是否相同。"""
    root = root or source.parent
    name = str(source.relative_to(root))
    result = subprocess.run([binary, "--message-format=json", "check", name, "--source-root", "."],
                            cwd=root, capture_output=True, timeout=60)
    if result.returncode != 1 or result.stdout:
        raise ValueError(f"{name}: expected {code}, got {result}")
    diagnostic = diff.load_unique_json(result.stderr)
    primary = diagnostic.get("primary", {})
    start = source.read_bytes().rindex(anchor.encode())
    if (diagnostic.get("schema"), diagnostic.get("version"), diagnostic.get("severity"),
        diagnostic.get("code"), primary.get("source"), primary.get("byte_start"), primary.get("byte_end")) != (
            "koven.diagnostic", 1, "error", code, name, start, start + len(anchor.encode())):
        raise ValueError(f"{name}: expected {code} on {anchor}, got {diagnostic}")
    return diagnostic


def native(binary, source, expected, *, allow_unsupported=False, disable_elvis=False):
    data = source.read_bytes()
    checked = diff.v1_check(binary, source)
    if checked["verdict"] != "ACCEPT" or source.read_bytes() != data:
        raise ValueError(f"{source.name}: check failed or source changed: {checked}")
    # 对照只关闭临时副本的 Elvis 适配，其他路径及二进制完全相同。
    env = os.environ.copy()
    env.pop("KOVEN_E02_DISABLE_ELVIS", None)
    if disable_elvis:
        env["KOVEN_E02_DISABLE_ELVIS"] = "1"
    result = subprocess.run([binary, "run", source.name], cwd=source.parent,
                            env=env, capture_output=True, timeout=60)
    if source.read_bytes() != data:
        raise ValueError(f"{source.name}: source changed during native run")
    actual = (result.returncode, result.stdout, result.stderr)
    if allow_unsupported and actual == UNSUPPORTED:
        return "UnsupportedNode"
    if actual != (0, expected, b""):
        raise ValueError(f"{source.name}: expected {expected!r}, got {actual!r}")
    return "matched"


def program(directory, name, text):
    source = directory / f"{name}.ko"
    source.parent.mkdir(parents=True, exist_ok=True)
    source.write_text(text)
    return source


def cases(directory):
    """接收者、索引、回退和退出前的析构均为可观测事件。"""
    output = "".join(
        f"receiver\nindex {i}\n{value}\ndrop\n"
        for i, value in ((-2147483648, "miss\n-5"), (-1, "miss\n-5"), (0, 7), (1, 11),
                         (2, "miss\n-5"), (2147483647, "miss\n-5"))
    ) + "index 0\nmiss\n-5\nreceiver\ndrop\n47\nreceiver\ndrop\n42\npoint\n0 11 0\n"
    template = (SNIPPETS / "bounds.ko.in").read_text()
    for kind, factory in KINDS.items():
        text = template.replace("KIND", kind).replace("CREATE", factory)
        yield program(directory, kind, text), output.encode()
    yield program(directory, "inline", """fun main(): Unit {
    val xs = listOf(7, 11)
    println("${xs.getOrNull(1) ?: 0} ${xs.getOrNull(2) ?: 0}")
}
"""), b"11 0\n"
    yield program(directory, "mutation", """fun main(): Unit {
    var xs = mutableListOf(1)
    val missed = xs.getOrNull(index = xs.size)
    xs.add(42)
    val hit = xs.getOrNull(index = 1)
    println("${missed ?: 0} ${hit ?: 0}")
}
"""), b"0 42\n"


def rejections(directory):
    for kind, factory in KINDS.items():
        yield program(directory, f"move-{kind}", f"""fun main(): Unit {{
    val xs = {factory}("alpha")
    val value = xs.getOrNull(index = 0)
}}
"""), "L0136", "xs.getOrNull(index = 0)"
        yield program(directory, f"moved-receiver-{kind}", f"""fun main(): Unit {{
    val xs = {factory}(1)
    val moved = xs
    val value = xs.getOrNull(0)
}}
"""), "L0131", "xs"
        yield program(directory, f"moved-index-{kind}", f"""class Holder(val i: Int)
fun main(): Unit {{
    val xs = {factory}(1)
    val item = Holder(0)
    val moved = item
    val value = xs.getOrNull(index = item.i)
}}
"""), "L0131", "i"
    yield program(directory, "ordinary", """private fun e02Read(xs: List<Int>, own index: Int): Int? = null
fun main(): Unit { val xs = listOf(1); val moved = xs; val value = e02Read(xs, 0) }
"""), "L0131", "xs"
    yield program(directory, "marker", """fun main(): Unit {
    val xs = listOf(1)
    var at = 0
    val value = xs.getOrNull(index = &at)
}
"""), "L0122", "&"
    yield program(directory, "conflict", """fun main(): Unit {
    var xs = mutableListOf(1)
    val value = xs.getOrNull(xs.removeAt(0))
}
"""), "L0135", "xs"
    yield program(directory, "label", """fun main(): Unit {
    val result = listOf(11).getOrNull(wrong = 0)
}
"""), "L0120", "wrong"
    yield program(directory, "private", """import koven.algorithms.*
fun main(): Unit {
    val result = listOf(11).e02Read(0)
}
"""), "L0165", "listOf(11).e02Read"
    yield program(directory, "koven/algorithms/transforms", """package koven.algorithms
private borrow fun <T : Copyable> List<T>.e02Read(own index: Int): T? = null
"""), "L0176", "List<T>"


def compare(baseline, candidate, directory):
    for source, expected in cases(directory):
        for binary in (baseline, candidate):
            native(binary, source, expected)
        print(f"{source.name}: matched", flush=True)
    for source, code, anchor in rejections(directory):
        before = reject(baseline, source, code, anchor, root=directory)
        after = reject(candidate, source, code, anchor, root=directory)
        if before != after:
            raise ValueError(f"{source.name}: diagnostic changed: {before!r} -> {after!r}")
        print(f"{source.name}: matched {code} and locations", flush=True)


def nullable_control(binary, directory):
    """早期普通函数改成 T? 元素后的最小反例。能生成并输出正确值时直接报告改善。"""
    source = program(directory, "special", """fun <T : Copyable> read(xs: List<T?>, i: Int): T? {
    if (i < 0 || i >= xs.size) { return null }
    return xs[i]
}
fun main(): Unit {
    val xs: List<Int?> = listOf(null, 11)
    val a: Int? = read(xs, 0)
    val b: Int? = read(xs, 1)
    val c: Int? = read(xs, 2)
    println("${a ?: 0} ${b ?: 0} ${c ?: 0}")
}
""")
    return native(binary, source, b"0 11 0\n", allow_unsupported=True)


def replay(directory, baseline):
    for file in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml"):
        shutil.copyfile(ROOT / file, directory / file)
    shutil.copytree(ROOT / "crates", directory / "crates", ignore=shutil.ignore_patterns("target", "tests"))
    if baseline is None:
        baseline = shutil.copy2(build(directory), directory / "builtin")
    digest = diff.sha256(baseline)
    print(f"builtin sha256={digest}", flush=True)
    probes = directory / "probes"
    elvis = program(probes, "elvis", (SNIPPETS / "elvis.ko.in").read_text())
    native(baseline, elvis, b"11 0\n")
    install(directory)
    install_elvis(directory)
    candidate = build(directory)
    print(f"candidate sha256={diff.sha256(candidate)}", flush=True)
    result = native(candidate, elvis, b"11 0\n", allow_unsupported=True, disable_elvis=True)
    print(f"private call without Elvis adaptation: {result}", flush=True)
    native(candidate, elvis, b"11 0\n")
    print("private call with Elvis adaptation: matched", flush=True)
    compare(baseline, candidate, probes)
    control = nullable_control(baseline, probes)
    treatment = nullable_control(candidate, probes)
    print(f"nullable helper control: builtin={control} candidate={treatment}", flush=True)
    if control == "matched" and treatment != control:
        raise ValueError("nullable helper lost native support")

    # 三个私有函数故意错判第一项。若仍走原内建，前三个命中不会消失；可空和泛型必须保留。
    dispatch = program(probes, "dispatch", (SNIPPETS / "dispatch.ko.in").read_text())
    for binary in (baseline, candidate):
        native(binary, dispatch, b"7 11 13 17 19\n")
    if diff.sha256(baseline) != digest:
        raise ValueError("baseline changed during replay")
    standard = directory / STANDARD
    text = standard.read_text()
    condition = "if (index < 0 || index >= this.size)"
    if text.count(condition) != len(KINDS):
        raise ValueError("unexpected mutation target count")
    standard.write_text(text.replace(condition, condition.replace("<", "<=")))
    native(build(directory), dispatch, b"0 0 0 17 19\n")
    print("dispatch mutation: three private calls changed, nullable and generic unchanged")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, help="复用已核对的同源基线，默认离线构建")
    compiler = parser.parse_args().compiler
    artifacts = ROOT / ".local-artifacts"
    artifacts.mkdir(exist_ok=True)
    with TemporaryDirectory(dir=artifacts, prefix="e02-") as temporary:
        replay(Path(temporary), compiler.resolve(strict=True) if compiler else None)
