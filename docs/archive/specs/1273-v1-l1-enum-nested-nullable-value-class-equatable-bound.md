# SPEC-1273：Copyable 枚举载荷中的嵌套与可空非泛型值类满足 Equatable 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `hashability.rs` 对枚举载荷与内联值类字段中嵌套及可空非泛型 `value class` 的 `Equatable` 上界准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`SPEC-1269` 与 `SPEC-1271` 在后端放通了 Copyable 枚举载荷中的递归嵌套非泛型 `value class` 与可空 `value class`（`P?`），但前端 `hashability.rs` 的 `supports_structural_capability` 仅允许 `PayloadContext::Enum` 中的单层内联值类且仅允许 `PayloadContext::ValueClass` 下的可空名义字段。
2. 修复：
   - `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs`：
     - 在 `UnitTypeKind::Nullable(inner)` 分支中，允许 `context == PayloadContext::Enum && value_payload(*inner)` 将 `*inner` 推入工作队列（复用既有 `seen` 循环守卫）。
     - 在 `NominalKind::ValueClass` 且 `context == PayloadContext::Enum`（非 `EmbeddedEnum`）分支中，允许字段为 `value_payload` 或 `Nullable(value_payload)` 并递归推入工作队列。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `enum_nested_and_nullable_value_class_satisfy_equatable_bound`。
4. 明确边界：`PayloadContext::EmbeddedEnum` 保持既有单层约束不变；枚举内的封闭泛型 `value class` 载荷留待 `SPEC-1274`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **13/13 通过**（4.84s），含新增 `enum_nested_and_nullable_value_class_satisfy_equatable_bound`。 |
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli value_class_equality` | **30/30 通过**（16.07s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-cli --tests -- -D warnings` | **0 警告通过**（21.30s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
