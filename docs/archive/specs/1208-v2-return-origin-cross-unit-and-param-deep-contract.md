# SPEC-1208：v2 `return_origin` 与 `return_origin::caller` 跨单元深化契约测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1180-v2-next`，`18742a28f` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

深化 `return_origin::{source_parameter, signature, field_declaration, check_parameter}` 与 `return_origin::caller::{check_with_order, check_in_wrapper, check_in_caller_file, check_in_wrapper_at_scope_exit, check_at_scope_exit}` 的复杂组合契约：双出口置换 wrapper 的 `Proof` 访问器与 `check_parameter` 一致性、同语句多只读 `Use` 后双消费的 `L0131` 首次移出归因，以及逆序别名实参在多单元与作用域退出入口下的 `L0135` 来源区间精确性。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/return_origin_cross_unit_and_param_deep_contract.rs`
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test return_origin_cross_unit_and_param_deep_contract`
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`
- `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py`
