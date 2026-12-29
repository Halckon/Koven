# SPEC-1565：泛型体内的 `T` 不从借用中取出

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：追溯 Elvis 对类型参数与接收者字段的所有权检查 · **唯一真源**：本次范围与验收，语言语义以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1561](1561-v1-nullable-owner-delivery.md) |
| 所属 Phase | 3 |
| 路线图 | [S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 08](../../guide/08-class-family-members.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 11](../../guide/11-copyability-layout-construction.md)；不改语言语义 |

## 依据

Guide 08、11：未声明 `Copyable` 上界的 `T` 在泛型体内是 MoveOnly，不得假设可复制。Guide 09：Elvis 的非空分支对 MoveOnly 执行整体移出，
不得对借用绑定或普通字段部分移动。2026-12-29 用户确认按此执行：借用的 `T` 作结果须声明 `T : Copyable`，否则 `check` 报错。

规则早已写明，不改 Guide。`fun <T> id(x: T): T = x`、`if`、`this.v!!` 与具名左侧的 Elvis 原本就报错，只有下面两处漏检。

## 修复

| 写法 | 修复前 | 修复后 |
|---|---|---|
| `this.v ?: fb`、`v ?: fb`，`v` 为 MoveOnly 字段（含未约束的 `T`） | `check` 通过；`T` 为 `Int` 时可运行，MoveOnly 时原生报 `UnsupportedNode` | `L0132` |
| `keep(a) ?: b`，`b: T` 为借用形参 | 同上 | `L0133` |

- 左侧：`this.v` 的位置以字段自身为根，此前被当成具名局部而跳过部分移动检查。
- 右侧：撤销 SPEC-1561 为含类型参数的结果保留的读取路径；离线影子投影同步。

**兼容性**：依赖此漏洞的泛型代码须补 `T : Copyable`。仓库内受影响的只有 `nullable_scalar_field` 一例测试源码。

## 仍不支持

带 `deinit` 的回退值不在函数结果位置：`val r = keep(a) ?: b` 前端接受、原生报 `UnsupportedNode`。函数结果 `= keep(a) ?: b` 以 MoveOnly 实例化已由
[SPEC-1569](1569-v1-adjacent-gaps.md) 接通。

## 验收

`lang-frontend --test ownership_elvis_fallback_move`：未约束的 `T` 与非泛型 MoveOnly 字段均拒绝，声明 `Copyable` 或移交自有值的写法仍接受。
`native_cli nullable_scalar_field`：`T : Copyable` 的 `getOr` 两个入口照常运行。
