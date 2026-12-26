"""Frozen observations. A changed phase, exit or diagnostic must fail replay."""
from collections import Counter
import re


# Phase, exit, diagnostic, interpretation, affected programs and observed workaround.
REJECTIONS = {}


def group(phase, code, diagnostic, classification, members):
    for name, context in members.items():
        if name in REJECTIONS:
            raise ValueError("repeated reproducer: " + name)
        REJECTIONS[name] = (phase, code, diagnostic, classification, context)


for name, diagnostic, context in [
    ("exponent", "L0008", "jq，Guide 01 明确保留指数写法，常量改为 10.0.pow 或字符串解析"),
    ("borrow_thread", "L0138", "mapreduce，线程需要接收所有权"),
    ("comparator_alias", "L0135", "排序回调不能重新访问占用中的容器，事先读取长度"),
    ("moved_record", "L0131", "显式复制记录字段后保留两份"),
    ("unhandled_event", "L0111", "事件协议增加成员后补齐穷尽分支"),
]:
    group("check", 1, diagnostic, "expected", {name: context})
group("check", 1, "L0165", "library", {
    "char_space": "wc 和 countwords，显式 Unicode 空白表",
    "float_bits": "FFT，自行拆装有限浮点数的符号、指数与尾数",
})
group("check", 1, "L0080", "library", {"sine": "FFT、GoAWK 和 jq，用级数近似"})
group("check", 1, "L0164", "boundary", {"field_receiver": "队列，借用单个任务交给函数"})
group("check", 1, "L0113", "review", {"err_guard": "Ledger，Err 分支退出后不能读取 success，改用正向 is Ok"})
group("check", 1, "L0136", "review", {"map_index": "tsort，用借用函数传键，核对 Guide 12 的借用查询"})
group("check", 2, "invalid compilation-unit argument place", "internal", {
    "field_clone": "队列，借用任务后再复制字段",
})
group("check", 2, "ownership analysis contains deferred codegen facts", "internal", {
    "compare_fields": "Ledger，把两个元素分别传给比较器",
    "indexed_text": "xsv，先取单元素再复制文本",
})
group("build", 2, "InvalidModel", "lowering", {
    "error_exit": "sort 和 tsort，分支读取 error.kind，调用方再退出进程",
    "loop_list": "jq，显式 own 转移循环结果",
    "loop_return": "Lox，循环用局部游标，退出后回写",
    "parent_projection": "GoAWK，计算字段实参后再调用",
    "borrowed_return": "ripgrep，将字段单独传入遍历函数后提前返回",
})
group("build", 2, "UnsupportedNode", "lowering", {
    "assign_mutable": "Ledger，把映射从接收者拆成独立 inout 参数",
    "borrow_try": "xsv，在函数内结束迭代借用，再用问号传播错误",
    "borrowed_index": "队列，把列表和计数器分开传参",
    "borrowed_member": "账本和解释器，映射单独持有和写入",
    "builder_capture": "countwords，计数器改为构建闭包的局部变量",
    "contains_field": "Ledger，先复制键再做 contains 和插入",
    "elapsed_property": "ripgrep，暂存时间差后读纳秒属性",
    "enum_operands": "Lox，用显式标签与字段表示，失去枚举穷尽性检查",
    "event_list": "事件分派，改为索引循环",
    "field_argument": "队列，单独传列表给遍历函数，再将元素传给校验函数",
    "field_contains": "ripgrep，把映射单独传入辅助函数",
    "field_subscript_clone": "xsv，把列表单独传入辅助函数",
    "for_field": "xsv，用 borrow val 命名字段再迭代",
    "inline_array": "pigz，嵌套返回后的 for 先命名后缀数组再遍历",
    "map_field_read": "Ledger，单独传映射再下标查询",
    "nested_builder": "ripgrep，用局部可变列表替代嵌套数组初始化回调",
    "nested_key": "xsv，把记录和字段列表分两步传参",
    "receiver_map": "Ledger，inout 方法内转发 this.flags 失败，移到局部变量 o 的调用点传 &o.flags",
    "replace_job": "队列，追加、交换并删除尾部旧值",
    "replace_op": "正则指令和队列，以追加和交换更新槽",
    "result_test": "Ledger，先绑定 parseInt 返回值，再用 is Ok 判断",
    "string_update": "Ledger，用带可变字段的状态类记录上次输出",
})
RUNTIME = {"interleaved", "line_end"}
NUMERIC = {"float_bits", "sine"}
OUTPUTS = {
    "assign_mutable": "7", "borrow_thread": "3", "borrow_try": "hi", "borrowed_index": "x\n1",
    "borrowed_member": "1", "borrowed_return": "found", "builder_capture": "012",
    "char_space": "true\nfalse\ntrue", "comparator_alias": "1\n2", "compare_fields": "true",
    "contains_field": "3", "elapsed_property": "true", "enum_operands": "3\nko\n0",
    "event_list": "1\n2\n0", "field_clone": "ok", "field_contains": "false", "field_receiver": "2",
    "field_argument": "5 0", "field_subscript_clone": "x", "for_field": "hi", "indexed_text": "item\n",
    "exponent": "true", "error_exit": "true", "inline_array": "matched\nmany", "err_guard": "11",
    "loop_list": "4", "loop_return": "2", "map_field_read": "7", "map_index": "1",
    "moved_record": "first\nfirst", "nested_builder": "2", "nested_key": "A",
    "receiver_map": "1", "parent_projection": "1", "replace_job": "1\nnew", "replace_op": "2",
    "result_test": "true false", "string_update": "new\n1", "unhandled_event": "1\n2\n0",
}
DESIGN = {
    "buffer": "804\n65\n0\n177", "generic_order": "1\n2\n3\n4\nb\nc\na", "evolution": "1\n2",
    "cleanup": "drop reader\ndrop output\ndrop input\nfailed\ndrop reader\ncopy 3\ndrop output\ndrop input\nok 3",
}


def inventory(files, expected):
    counts = Counter(p.stem for p in files)
    if counts != Counter({name: 1 for name in expected}):
        raise ValueError(f"incomplete or duplicate reproducers: {counts}")


def diagnostic(row, code, needle, command):
    status, out, err = row
    if status != code or out or not err or b"panicked" in err:
        return False
    if code == 1:
        heads = re.findall(rb"^error(?:\[(L\d+)\]|:)", err, re.M)
        return heads == [needle.encode()] and err.startswith(b"error[")
    prefix = b"error: check failed: " if command == "check" else b"error: native build failed: "
    if needle == "invalid compilation-unit argument place":
        return re.fullmatch(prefix+rb"ownership checking failed: invalid compilation-unit argument place \d+:\d+\n",err) is not None
    if needle in ("UnsupportedNode","InvalidModel"):
        kind = "UnsupportedSource" if needle == "UnsupportedNode" else needle
        prefix += f"native object {kind}: frontend lowering failed with ".encode()
    return err == prefix+needle.encode()+b"\n"


def rejection(name, check, build):
    phase, code, needle, _, _ = REJECTIONS[name]
    checked = check == (0,b"",b"") if phase == "build" else diagnostic(check,code,needle,"check")
    return checked and diagnostic(build,code,needle,"build") and (code != 1 or check == build)
