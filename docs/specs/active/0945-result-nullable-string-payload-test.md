# SPEC-0945：Result 活动 String? 载荷的直接判空

> **性质**：实现合同与验收账本 · **状态**：in-progress · **读取时机**：维护 owned 局部 Result 活动载荷的 nullable String 判空借用时 · **唯一真源**：本有界切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4（SSA Refine） |
| 语言规范 | [Guide 空安全与 Result](../../guide/09-nullability-errors.md) |
| 前置 Spec | [SPEC-0789](0789-nullable-string-result-error-identity.md)、[SPEC-0932](0932-refine-result-class-and-field-reborrow.md) |
| 语言语义变更 | 否 |

## 背景与根因

`Result<String?, E>` 的具名 owned 局部在 `is Ok` 分支内直接写 `l.success == null`，`kovenc check`
通过，`kovenc build` 却报内部模型错误 `MissingFact`。`Int?` 载荷可运行，先绑定到局部 `val` 再判空也可运行。

Refine 的 `nullable_equality_binary` 对 nullable String 字段投影走借用判空：经
`field_projection_loan` 借出字段再读 presence，不移出载荷。该函数只识别 class / value class 字段、
借用 case 字段和 owned 局部 Result 的 class 载荷；`Result` 活动 case 的 `String?` 载荷落入通用分支，
以 `(Result 实例类型, success 字段)` 查 `field_indices`，而 case 载荷字段不在该表中，于是报 `MissingFact`。
`Int?` 是 Copyable 内联值，不进入该借用路径，按值读取即可；局部 `val` 形态先移出载荷，同样不进入。

## 设计

- `owned_result_payload` 的载荷类型准入在具名类型之外接纳 nullable String；原有 class、value class
  与错误 Display 调用方仍各自要求具名类型，行为不变。
- 新增 `owned_local_result_nullable_string_payload`：具名 owned 局部 `Result` 的活动 `Ok` / `Err`
  `String?` 载荷投影。
- `field_projection_loan` 对该投影复用既有 `named_tagged_payload_loan`：`TaggedPayloadPlace`
  → `FieldPlace` → 共享借用，判空后结束借用，载荷仍归原 Result 所有。

全部判空仍走普通 Unit → Refine 路由，不新增 Compatibility 分支，也不改 frontend 事实。

## 非目标

- 不支持判空后对 `l.success` 的智能转换读取（如 `?:`、插值），这些在 `check` 阶段即被拒绝，属语言前端范围。
- 不扩展到嵌套字段链、非局部接收者或其他 nullable 载荷类型；借用参数形态已由既有借用 case 字段路径覆盖。
- 不改 Guide，不改 ABI。

## 验收账本

| 项 | 命令 | 结果 |
|---|---|---|
| 实现前红（CLI） | `cargo test -p lang-cli --test native_cli result_nullable_string_payload` | 2 失败，均为 `native object InvalidModel: frontend lowering failed with MissingFact` |
| 实现前红（Refine） | `cargo test -p lang-codegen --lib result_nullable_string_payload` | 1 失败：Refine 未成功路由 |
| 实现后绿（CLI） | 同上 | 2/2；单文件与 `package app` 项目两入口，`k=0` 输出 `eof`、`k=1` 输出 `line`，`!= null` 与 `Err` 侧同类形态输出正确 |
| 实现后绿（Refine） | 同上 | 1/1；`== null`、`!= null`、`Err` 侧均经 Refine 路由，借用活动载荷位置，无 `NullableTake` |

合入含 SPEC-0944 的 main 后，删除[已知限制页](../../tutorials/known-limitations.md)的 `nullable-string-payload-test` 条目及清单行。该条原限制源码经本分支 `kovenc run` 输出 `eof` 并退出 0；`scripts/check_known_limitations.py` 用本分支 kovenc 复现其余 3 条。

交付候选的 Linux / macOS CI 结果另记于 PR。
