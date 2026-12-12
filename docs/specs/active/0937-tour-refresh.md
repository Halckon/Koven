# SPEC-0937：tour 补齐安全调用、文件读写与线程 channel

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 tour 示例、输出合同或其计数门禁时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 无语言语义变化（教程与发布材料） |
| 语言规范 | 不变；示例依据现行 Guide 09（`?.`）、13（`koven.io.File`、`koven.concurrent`） |
| 路线图 | V5；T1 收口 |

## 目标

V5 要求 README 和教程按实测能力撰写。SPEC-0918/0919（线程与 channel lowering）、0926（File IO）和
0931（`?.`）合入后，tour 仍把线程登记为 `planned-thread`（“线程 native 不在本教程已验收范围”），页头还写着
Guide v0.66。本切片用真实 CLI 输出合同取代这些过时说法。

## 范围

- tour 新增三个可执行示例，每例都执行 build、直接运行产物和 run 三条命令：
  - `safe-call`：可空 receiver 读取 `Copyable` 字段并与 Elvis 组合；
  - `file-io`：`File.writeText`、`readText` 往返，以及 `NotFound` 分类；
  - `thread-channel`：`thread(move { })` 移入发送端，`join()` 取回结果；全部发送端释放后 `receive()` 得 null。
- 删除 `planned-thread`。`check_tutorial.py` 的计数门禁改为 27 个正例、5 个负例、0 个 planned。
- `test_api_examples` 的负例原用 planned 示例证明“非可执行示例不能绑定”，改用 diagnostic 示例 `reject-typed`，覆盖意图不变。
- tour 与教程索引的页头不再写死 Guide 版本，改为链接现行 Guide。
- README 中英版的 tour 索引表新增一行。
- 路线图 T1 置 done、`guide` 置 enabled（Guide v0.71 已启用）。标题各项都有原生证据（`thread_native`、`channel_native`、worker_pipeline），本切片的 `thread-channel` 补上公开 CLI 输出合同；ORACLE_AUDIT 随之同步。

## 非目标

- 不改语言语义，不改编译器代码。
- 实测中发现的两个后端缺口不在本片修复，只登记：
  - `println(a ?: "lit")`：owned 可空 String 的 Elvis 直接作调用实参时报 UnsupportedNode（N03 已记录 Elvis 只准入 `val`/`return` 位置）；
  - `is Err -> if (...) "a" else "b"`：`File` 结果的 `when` 分支内以 `if` 表达式作值时报 UnsupportedNode。
- 示例因此避开这两种写法，分别用 `if (x != null)` 和辅助函数代替。

## 验收

| 项 | 证据 | 结果 |
|---|---|---|
| 三个新示例在本分支 kovenc 下 build、运行产物、run 的输出完全符合合同 | `python3 scripts/check_tutorial.py` | 43 组执行合同全部通过，0 个 planned |
| 计数门禁与契约测试 | `unittest test_tutorial_contracts test_api_examples` | 17 项通过 |
| API 示例绑定 | `python3 scripts/check_api_examples.py` | 退出码 0 |
| 文档结构 | `python3 scripts/check_docs.py` | 通过 |
