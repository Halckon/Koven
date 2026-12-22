# SPEC-1186：v2 `cleanup::trace` 替换自赋值与混合调用处置契约测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1180-v2-next`，`bfd341ac4` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

覆盖 `lang_frontend_kernel::cleanup::trace::replay`/`verify` 与 `cleanup::plan`/`verify` 的正交边界：同槽 `ReplaceFrom` 自赋值不产生 `Overwrite` 且保持原 `ResourceId`、跨槽 `ReplaceFrom` 与 `ReplaceFresh` 发出 `Disposition::Overwrite` 并更新返回实例、混合 `Shared` + `Own` `CallUnit` 仅在原始实参位次发出 `Disposition::Own { argument }` 并保留共享槽存活至 `Return`，以及 `cleanup::verify` 对旧实例、逆声明序破坏、重复 owner 与多余路径的拒绝。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/cleanup_replace_and_call_trace_contract.rs`
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test cleanup_replace_and_call_trace_contract`
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`
- `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py`
