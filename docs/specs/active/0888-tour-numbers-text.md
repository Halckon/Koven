# SPEC-0888：tour 数值与文本示例及 README 实测校正

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 tour `numbers-and-text` 或 README 能力描述 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 语言规范 | [Guide v0.63](../../guide/README.md)（不改） |
| 路线图 | V5 |

## 范围

- tour 新增第 23 个可执行示例 `numbers-and-text`：字面量随对侧定型、`koven.math.sqrt`、浮点 `toInt()`、
  Char 码点、`indexOfBytes` + `sliceBytes` + `parseInt`、`startsWith`。`examples.json` 登记 build/产物/run 三组
  输出合同；`check_tutorial.py` 计数由 22 改为 23；tour 与教程索引改依据 Guide v0.63。
- README（中英）按实测校正：`Result`/`Ok`/`Err` 为两入口内建名称、后缀 `?` 已有原生支持（删除“尚不自动加载
  prelude”）；`Pair`/`to` 可检查但原生仍有界；String 分词改为指向 `koven.text` 字节级 API。

## 实测中发现、未在本切片修复

1. 嵌套 `when` 分支直接写 `is Ok -> when (...) { is Ok -> { val p = parseInt(...); when (p) {...} } }` 的形状原生
   lowering 报 `UnsupportedNode`（属 E3），示例改为扁平写法。
2. 诊断缺陷：调用实参内的未知成员（如未导入的 `byteLength()`）使调用结果停在 deferred；同一函数体后续的
   `is Ok` 报出与根因无关的 L0091/L0106，而根因 L0080 只在 final admission 发出，且 F6 内核的阻断错误扫描在
   已有诊断时跳过 final admission，导致 L0080 被丢弃。修复需改 final admission 门（kernel 范围），本切片不做。

## 验收

- `check_tutorial.py` 全选集 39 组执行合同通过（含新增 3 组）；`test_tutorial_contracts` 13 项、check_docs 通过。
