# SPEC-0891：Copyable 可空标量参数的 Elvis 原生交付

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护表达式函数体的可空标量 Elvis · **唯一真源**：本切片实现与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 基点 | `5018fbf8ec3956622b7ca3275ded1a098915b28f` 的 v1 合流候选 |
| 路线图 | N03 |
| 语言规范 | [Guide 04](../../guide/04-expressions-operators.md#运算符层级与结合性) |
| 表示合同 | [ADR-0033](../../adr/accepted/0033-inline-nullable-representation.md) |

## 交付

表达式函数体直接返回 `x ?: fallback`。左操作数是按值或共享借入的 Copyable 可空标量参数。
回退是同型标量字面量、名称或已解析的零实参普通调用，允许透明分组。

后端一次读取左操作数，复用 nullable 分支建立真实的非空证明。非空边取得载荷，空边才求值回退。
两条正常边按已有清理点交付同一个标量结果。此切片保留既有可空布局和前端所有权事实。

## 验收

- 原始 `p15_elvis` 改动前单文件和项目检查通过，原生分别退出 2 和 1，均报告 `UnsupportedNode`。
  原始源码 SHA-256 为 `75f1d8ac0260d541281d432ded22837644618f0c8e8c9ac2cb3fb2995ccc4d5e`。
- macOS arm64 的 `native_cli copyable_elvis` 两项通过。各自从单文件和项目构建并运行。
  原始探针 stdout 为 `elvis\n`。扩展回归覆盖存在值零和缺失值、按需输出一次的回退调用、
  透明分组及 Long 参数的回退选择，stderr 为空。
- 合流候选通过 `conformance_gate.py --probe p15_elvis --no-programs`，按正式包装分别运行原始单文件
  和前置 `package app` 的项目，二者均为 `OK`。同一证据包通过 `--verify-evidence`。本机编译器
  SHA-256 为 `6f837701f4332fb9ea8a85afd216860ca47b091df16c8092083356de31611d50`。
- 当前本地候选的 macOS arm64 与固定 Linux x86_64 均通过原始探针的两入口完整输出校验，
  两宿主证据通过离线对比。两宿主也分别通过按需回退的原生回归，macOS 另有两项 SSA
  和已知边界回归通过。正式双宿主 CI、普通 class 的可空借用和 `p25b_linked_recursive` 待验。
