# SPEC-1576：只在部分路径移走的资源条件析构

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对分支、Elvis、循环内移走后 `break` 或 `var` 重赋值后的资源条件析构槽实现与验证结果时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1570](1570-v1-bound-mutating-closures.md)、[SPEC-1575](1575-v1-nullable-value-places.md) |
| 所属 Phase | 3–4 |
| 路线图 | [N04](../../roadmap/by-stage.md) |
| 规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md)；不改语言语义 |
| 架构决定 | [ADR-0053](../../adr/accepted/0053-conditional-owner-drop-slots.md) |

按 [ADR-0053](../../adr/accepted/0053-conditional-owner-drop-slots.md) 接通只在部分路径移走的资源绑定的隐藏可空槽析构。

## 范围

| 写法 | 现在 |
|---|---|
| `if (c) { eat(p) }`、`if (c) { eat(p) } else { ... }`、`when` 分支移走 | 可用；未移走路径在作用域出口按声明逆序析构一次，已移走路径不析构 |
| `val r = if (c) b else P(5)`、`val r = a ?: b` | 可用；合流后无重复或遗漏析构 |
| 循环内移走后 `break` | 可用 |
| `var p = P(9); if (c) { eat(p) }; p = P(10)` | 可用；重赋值前先条件析构旧值 |
| 合流后再次读取/借用/移走该绑定 | 仍由前端报 `L0131` |

## 实现要点

- **前端**（`lang-frontend`）：在普通规划因部分路径移走推迟后，由宿主改用条件槽重跑，发布 `UnitConditionalOwners`（每条入边的 `Held`/`Moved`/`Conditional` 状态与条件析构点）。不放宽现有合流或错误诊断规则。
- **后端**（`lang-codegen`）：在 [conditional_owner.rs](../../../crates/lang-codegen/src/ssa/refine/build/conditional_owner.rs) 按前端事实将仍持有入边 `NullableWrap`（或可空原样 `Alias`）、已移走入边 `NullableNull` 写入隐藏槽，出口按事实释放该槽。移除残留调试 `eprintln!`。
- **CLI 边界**（`lang-cli`）：常量单元专用 gate 抽离至 [constant_unit.rs](../../../crates/lang-cli/src/unit_build/constant_unit.rs)，接入 `check_compilation_unit_constant_conditional_ownership`。

## 验收

- [conditional_owner_drop.rs](../../../crates/lang-cli/tests/native_cli/conditional_owner_drop.rs)：覆盖 `if`、`if/else`、`when`、值分支、Elvis、循环 `break`、`var` 重赋值（单文件与项目双入口），以及合流后 `L0131` 拒绝。

## 本地实测

macOS arm64：

- `cargo check -p lang-frontend -p lang-codegen -p lang-cli` → 通过（11.77s）。
- `cargo test -p lang-frontend --test ownership_elvis_fallback_move --test basic_unit_ownership --test multifile_constant_ownership` → 55 passed; 0 failed。
- `cargo test -p lang-cli --test native_cli -- conditional_owner_drop bound_mutating_closures value_class_places value_place_primitives` → 27 passed; 0 failed（182.90s）。
- `python3 scripts/check_docs.py` → 通过；全部改动/新增 Rust 文件均在 1000 物理行上限内（最大 998 行）。
- **未运行项**：完整 workspace 测试、clippy、Linux 双宿主 CI、`F6` 证明与泄漏检查待 PR CI 验证。
