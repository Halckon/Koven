# SPEC-1294：可空 MoveOnly `enum class?` 构造、判空、`!!` 解包与值类字段存储

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `type_lower.rs` 与 `subset/heap.rs` 对可空 MoveOnly `enum class?` 内联空值表示准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@1d7141dba` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`SSA` 模型（`types.rs` `inline_nullable_niche`）已支持 `TaggedUnion` 的非 niche `InlineNullable`，但 `crates/lang-codegen/src/ssa/refine/subset/heap.rs` 的 `view_inner_seen` 未包含 `box_enum_type_seen`，且 `crates/lang-codegen/src/ssa/unit_lower/type_lower.rs` 的 `is_inline_nullable_inner` 在 `NominalKind::EnumClass` 分支仅放行 `Copyability::Copyable`，导致 `val m: Msg? = Msg.Text("hi")`、`val m: Msg? = Msg.Empty`、`val m: Msg? = null`、`value class Envelope(val msg: Msg?)` 均在原生构建中报 `MissingFact` 或 `UnsupportedNode`。
2. 实现：
   - `crates/lang-codegen/src/ssa/refine/subset/heap.rs`：在 `view_inner_seen` 中新增 `self.box_enum_type_seen(ty, active)`。
   - `crates/lang-codegen/src/ssa/unit_lower/type_lower.rs`：在 `is_inline_nullable_inner` 中将 `NominalKind::EnumClass` 放宽为 `matches!(typed.copyability(ty), Copyability::Copyable | Copyability::MoveOnly)`。
   - 注：编号从 `1294` 起，避开未合并并行分支的 `1281..1285` 与 `1286..1293`。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_move_only_enum.rs`）：新增 `nullable_move_only_enum_local_null_check_unwrap_and_field_work`，双入口覆盖 `Msg.Text("hi")`、`Msg.Empty`、`null` 初始化、`!= null`/`== null`、`!!` 解包与 `is Msg.Text`、`Envelope(Msg?)` 构造。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_move_only_enum` | **1/1 通过**（1.84s，双入口）。 |
| 相邻枚举回归 | `enum_payload_consume`、`enum_case_borrow` | **17/17 通过**（14.88s）、**1/1 通过**（1.76s）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | `heap.rs` 924、`type_lower.rs` 938、`nullable_move_only_enum.rs` 31（均 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。`Msg?` 的直接 `==`/`!=` 降低不在本片范围（仍报 `UnsupportedNode`）。
