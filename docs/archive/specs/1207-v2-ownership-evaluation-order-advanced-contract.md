# SPEC-1207：v2 `ownership::check_flow_in_evaluation_order` 多替换与联合路径恢复契约测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1180-v2-next`，`10dd3f894` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

深化 `lang_frontend_kernel::ownership::check_flow_in_evaluation_order` 的复杂组合契约：多组 `ReplaceFresh` 替换登记仅抑制对应右值区间发生拒绝的目标冲突、菱形分支 `ReplaceFrom` 触发 `needs_witness` 联合路径恢复时保持替换抑制语义且 `first_round == false`，以及 `Unsupported`/`Invalid` 输入返回 `(Err(_), false)`。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/ownership_evaluation_order_advanced_contract.rs`
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test ownership_evaluation_order_advanced_contract`
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`
- `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py`
