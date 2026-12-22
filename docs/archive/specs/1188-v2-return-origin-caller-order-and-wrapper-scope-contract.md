# SPEC-1188：v2 `return_origin::caller` 求值顺序与 wrapper 作用域退出契约测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1180-v2-next`，`438447b3e` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

覆盖 `lang_frontend_kernel::return_origin::caller::check_with_order` 与 `check_in_wrapper_at_scope_exit` 的公开契约：`ArgumentOrder::Reversed` 下保持形参声明类型绑定、`L0135` 精确报告逆序来源实参区间及顺序/重叠/越界拒绝；`UnitLengths::wrapper` 独立约束 `scope` 与调用方事件边界、作用域退出后允许移交来源实参，以及越界 `scope`、提前 `End` 和跨作用域 `Use` 等结构 `Invalid` 优先于前置语义冲突。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/return_origin_caller_order_and_wrapper_scope_contract.rs`
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test return_origin_caller_order_and_wrapper_scope_contract`
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`
- `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py`
