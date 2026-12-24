# SPEC-1326：非空 `String` 与整数区间的内建只读成员

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对内建只读成员的来源、查找与安全调用路径时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@33638da2f` |
| 所属 Phase | 2、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 05](../../guide/05-declarations-callables.md#内建只读成员)、[Guide 09](../../guide/09-nullability-errors.md)（用户 2026-12-24 裁定就地修订 `v0.99`，不升级版本） |

## 目标与边界

[SPEC-1407](1407-v1-n03-nullable-string-range-safe-members.md) 只给了 `?.` 版本：可空 `String` 能读 `length`，非空的反而报 L0080。本片让两边一致。

- 新增标准源 `koven/builtin/members.ko`，以可信扩展发布 `String.length`、`String.isEmpty()`、`IntRange.size` 与 `LongRange.size`。它们属于内建环境，两种模式都无需 import；可信扩展属性的 receiver 集合增加 `IntRange`、`LongRange`。
- 调用侧查找把 `koven.builtin` 中的同名可信扩展并入候选，仍按 receiver 匹配。独立成包，所以 `import koven.core.*` 和用户自己的 `package koven.core` 不受这些名字影响。
- `?.length`、`?.isEmpty()` 与区间 `?.size` 原来只接受局部变量与形参。临时值、字段（含省略 `this` 的）、元素和已判空的变量现在改由同名扩展承接。
- 安全扩展属性是零实参的扩展调用，改为直接复用 `safe_call`，删除重复的 `safe_extension_property` 准入与构建，因此 `h.name?.prop` 一并可用。
- 经 `?.` 调用可信扩展时可以就地借用 MoveOnly 容器元素（`xs[0]?.length`、`xs[0]?.byteLength()`）；可空元素原来以内部错误结束。

### 显式边界（未纳入本片）

- 编辑器（LSP）只装载 `Display`，不装载其余标准源。`Ok`、`Pair` 与本片成员在编辑器里仍会误报，`kovenc` 不受影响。
- `s == null || s.isEmpty()` 后的读取、`w.h.name.length` 这类多级字段、`l.xs[0].length` 仍无法编译，等价的 `byteLength()` 同样如此。其中 `if (s == null || s.isEmpty())` 以内部错误结束。
- 元素上的 `?.toString()` 与类方法（`xs[0]?.method()`）仍无法编译。
- Elvis 结果、枚举载荷、`inout` 形参、嵌套元素作 receiver 仍无法编译，临时对象的字段与临时容器的元素报 L0164。
- 值类的 String 字段与 `IntRange?` 类字段仍不能直接使用。
- 区间超限的 abort 位置指向标准源，不是用户的调用处。

## 验收

`native_cli builtin_members`：非空 receiver 的各种形态与 UTF-8 字节数、空区间与反向区间、安全访问的求值次数与析构次数、超限 abort、通配导入与用户 `package koven.core` 不受影响，以及调用形态、receiver 与 L0176 负例。`standard_sources` 与 `unit_build` 的标准源身份测试同步登记新源。

`r02_bogus_member_str` 探针原来用 `String.length` 表示不存在的成员，改为同长度的 `extent`，预期诊断与位置不变。

## 本地实测

macOS arm64，LLVM 21.1.8。

- 合流候选 `6a52ec4a8`：fmt、workspace clippy、`lang-frontend`、`lang-codegen`（4369 条）、`lang-lsp` 全量通过；conformance 探针 199/199、程序 13/13，无回归；已知限制页通过。
- 随机门禁种子 40–47 共 1920 例：1883 通过，37 明确未实现，0 缺陷。
- 其后把四个超过 1000 行的文件按职责拆开（纯搬移），`native_cli` 定向 369 条通过，含本片用例。
- `native_cli` 全量、Linux 与 ASan/LSan 未在本机跑完，由合并候选 CI 覆盖。
