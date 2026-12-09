# SPEC-0899：教程补充 Equatable 上界与语言版本字段

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护教程 `equatable-bound` 示例 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 文档 / 教程 |
| 路线图 | V5 |

## 范围

- `koven-tour.md` 的依据版本更新为 Guide v0.66。
- 新增可执行示例 `equatable-bound`：`<T : Equatable>` 上界函数分别接收整数、`String`、value class 实参，并在 `List<T>` 上计数；正文说明普通 `class` 报 L0161、无上界的 `T` 不能写 `==`（SPEC-0896、SPEC-0897）。
- cross-file 一节说明 `language-version`（SPEC-0898）。
- `check_tutorial.py` 的可执行合同数由 23 增至 24。

## 非目标

新增语言能力；diagnostic 示例。

## 验收

- `python3 scripts/check_tutorial.py --example equatable-bound` 与全量 `check_tutorial.py` 通过。
- `scripts/tests/test_tutorial_contracts.py` 通过。
