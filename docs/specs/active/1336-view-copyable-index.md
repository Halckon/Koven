# SPEC-1336：`View` 的 Copyable 元素下标与 `List` 一致

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实现或核对本项规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-GUIDE-1336` |
| 所属 Phase | Phase 2–5 |
| 语言规范 | 现行 [Guide v0.104](../../guide/README.md)，[Guide 12](../../guide/12-collections-destructuring.md) |
| 批准依据 | 2026-12-25 用户裁定「View<Int>的跟List<Int>的保持一致」；2026-12-28 用户同意启用为 Guide v0.104 |
| 前置 Spec | [SPEC-1333](../../archive/specs/1333-moveonly-element-reads.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | frontend 类型与所有权检查、codegen 的 Refine lowering |
| 语言语义变更 | 是，用户已批准；启用为 Guide v0.104，只接受原先被拒绝的程序 |

## 1. Goal

`view[i]` 的元素为 Copyable 时，凡 `List<T>` 的 `list[i]` 能通过检查并构建的值语境，`View<T>` 也能，且输出与越界行为相同。

## 2. 修前事实

用户源码中 `View<Int>` 的下标在所有语境都报 L0165；只有标准库源码和 MoveOnly 元素的只读运算可用。
只放开类型检查时，构建报 UnsupportedNode，作调用实参时所有权检查报 invalid argument place。

## 3. 非目标

- MoveOnly 元素的取出、按借用传参与 `getOrNull` 维持现状。
- 写入 `view[i] = x`、`&view[i]` 继续拒绝。
- `List` 本身尚不支持的语境（如 Elvis 右侧）不在本片。
- 视图的下列既有构建缺口不在本片；把 `view[i]` 换成 `view.size` 或只传递视图同样失败：视图来自字段；lambda 传给带 `View` 形参的函数类型；
  临时 `String` 实参与局部视图同时传入；`View<IntRange>` 局部只传递不读元素；调用方不读元素却有 `if`/`while`；含局部视图的函数用 `?` 传播。

## 4. 边界

索引相对范围起点；越界按 `view.size` 判断并 abort，文本与 `List` 相同。读取期间沿用既有根来源保护。

## 5. 验收标准

- [x] `borrow val` 与 Borrow 形参两种来源，在绑定、插值、比较、算术、实参、返回、`when`/`if`、循环、构造、赋值、集合字面量中与 `List` 输出一致
- [x] 派生范围（`drop` 后再下标）与越界 abort 有用例
- [x] 写入与取独占借用仍被拒绝；MoveOnly 元素既有拒绝用例不变
- [x] 除 §3 登记的既有缺口外，不能支持的语境给出诊断，不留 check 通过而构建失败的新形状

## 6. 验证记录

| 验收项 / 命令 | 结果 | 未运行原因 |
|---|---|---|
| `cargo test -p lang-frontend --tests`（含 `ownership_containers` 与视图下标类型/所有权测试） | 全部集成测试目标通过，0 失败 | 全量由 PR 的 CI 覆盖 |
| 合流后 `cargo test -p lang-codegen --lib -- view_element`（与 `unit_lower_loop_tests`、`owned_map_borrow_tests` 同批验证） | 通过，0 失败 | Linux 与全量由 PR 的 CI 覆盖 |
| `cargo clippy -p lang-frontend -p lang-codegen --all-targets -- -D warnings` | 0 警告通过 | 全量由 PR 的 CI 覆盖 |
