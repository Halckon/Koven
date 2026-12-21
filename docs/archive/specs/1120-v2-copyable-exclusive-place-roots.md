# SPEC-1120：Copyable 独占位置沿多层字段链与透明括号追踪根槽

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护影子对照投影中 `Copyable` 局部变量在多层字段写入、带括号成员目标及字段 `&` 实参下的根槽追踪时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1042](1042-ownership-shadow-copyable-index-and-copy-destructure.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

补齐 `kernel_projection/copyable.rs` 在收集需要建槽跟踪的 `Copyable` 局部根时的缺口：此前 `exclusive_names()` 对 `exclusive_places()` 返回的位置直接调用 `symbol_of(place)`，而 `exclusive_places()` 在赋值左侧仅剥离一层 `Expression::Member`，在 `&` 实参和 `Inout` 接收者位置完全未剥离 `Member` 或透明括号 `Expression::Group`。这导致：

- 多层字段写入（如 `o.inner.a = 2`）与带透明括号的字段写入（如 `(o.inner).a = 2`）未把 `Copyable` 根 `o` 纳入 `tracked_copyable`，影子投影误退回 `general: writes into an untracked place`；
- 字段级 `&` 独占实参（如 `bump(&v.a)`、`two(&v.a, &v.a)` 及持有借用后的 `borrow val p = v.a; bump(&v.a)`）未把 `Copyable` 根 `v` 纳入 `tracked_copyable`。

本次在不改变 `exclusive_places()` 返回值（保留 `lambda_body.rs` 对 `field_writes.contains(&place)` 的既有契约）的前提下，在 `copyable.rs` 中新增 `exclusive_place_root()`，沿 `Expression::Group` 与非安全成员访问 `Expression::Member { safe: false, .. }` 剥离至根标识符，使上述 `Copyable` 独占位置正确建槽并与前端判定一致。

## 2. 范围

- `crates/lang-frontend/src/ownership_checking/kernel_projection/copyable.rs`：
  - 新增 `exclusive_place_root(&self, mut expr: ExpressionId) -> Option<SymbolId>`，循环剥离 `Expression::Group` 与 `Expression::Member { receiver, safe: false, .. }`，最终委托 `self.symbol_of(expr)`；
  - `exclusive_names()` 改用 `self.exclusive_place_root(place)`；保持 `exclusive_places()` 签名与返回元素不变，不破坏 `lambda_body.rs` 的直接成员匹配。
- `scripts/loan_kernel/phase2_replay/tests/general_copyable_locals.rs`：
  - `PRE` 补充 `value class Outer(var inner: V)`；
  - 新增 `nested_fields_and_grouped_exclusive_places_track_their_copyable_root`，覆盖 11 组正反用例（多层字段写入、带括号嵌套字段写入、`val`/`Borrow`/已借用字段/闭包捕获下的非法写入、`bump(&v.a)`、`two(&v.a, &v.a)` 及 `borrow val p = v.a; bump(&v.a)`）以及 3 组保守 `OutOfScope` 边界（`bump(&(n))`、`(v).shift()`、`o.inner.shift()`）。

## 3. 非目标

- 不修改 `crates/lang-frontend-kernel` 判定内核，不触及正式 Phase 3 诊断与 codegen（遵循 ADR-0048 影子对照边界）。
- 不修改 `expr.rs` 的调用期 `Inout` 实参/接收者投影；带括号的 `&` 实参（`bump(&(n))`）与带括号/成员链的 `Inout` 方法接收者（`(v).shift()`、`o.inner.shift()`）继续保守保持 `OutOfScope`。

## 4. 验收

- [x] `copyable.rs` 对多层字段写入、带括号字段写入与字段 `&` 实参的 `Copyable` 根均正确纳入 `tracked_copyable`，不再触发 `writes into an untracked place` 或遗漏冲突。
- [x] `general_copyable_locals` 及相关 `phase2_replay` 目标、`kernel_projection` 单测、全仓影子门禁与随机差分全部通过且零分歧。
- [x] `rustfmt --edition 2024 --check`、严格 Clippy（`-D warnings`）、`gen_spec_dag.py` 与 `check_docs.py` 全部通过。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `phase2_replay` 7 个相关目标（`general_copyable_borrows` 4、`general_copyable_locals` 7、`general_field_arguments` 3、`general_field_holds` 4、`general_field_writability` 4、`general_field_writes` 10、`general_lambda_bodies` 15） | 47 passed, 0 failed | 含红测复现与转绿验收 |
| `cargo test --locked --offline -j1 -p lang-frontend --lib kernel_projection` | 11 passed, 0 failed | `main@aaefbdff1` 基线投影与影子比较单测全绿 |
| `rustfmt --edition 2024 --check`（变更 Rust 文件） | 通过 | 无格式差异 |
| `cargo clippy --locked --offline -j1 -p lang-frontend --lib -- -D warnings` 与 `phase2_replay --test general_copyable_locals -- -D warnings` | 通过 | 零告警 |
| `python3 scripts/check_ownership_shadow.py --cli /private/tmp/koven-599c-1111-target/debug/kovenc` | `files=821 functions=2372 agree=2362 out_of_scope=10 frontend_unsupported=0 not_compared=108 no_report=21 divergences_or_errors=0` | 全仓零分歧 |
| `python3 scripts/ownership_shadow_fuzz.py --cli /private/tmp/koven-599c-1111-target/debug/kovenc --count 40 --seed 20261220` | `programs=40 compared_f=39 agree=507 out_of_scope=0 frontend_unsupported=0 not_compared=1 no_report=0 failures=0` | 随机差分零失败 |
| `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py` | 通过 | 依赖图与文档门禁同步通过 |
