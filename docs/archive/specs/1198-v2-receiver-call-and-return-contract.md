# SPEC-1198：v2 `receiver::check` 与 `check_then_return` 契约测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1180-v2-next`，`e136763fd`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

覆盖 `lang_frontend_kernel::receiver` 的全部公开分支：无效输入（元素、越界根、非单调/越界 span 含 `InnerReturn`）、不可变接收者不支持、同/异根三类 `Effect` 判定，以及 `check_then_return` 返回已移动实参根的 `MOVE_UNAVAILABLE` 与返回 span 校验。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/receiver_call_and_return_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test receiver_call_and_return_contract`：`3 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
