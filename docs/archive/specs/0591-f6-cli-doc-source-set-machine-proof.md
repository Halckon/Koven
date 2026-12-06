# SPEC-0591：F6 `lang-cli-kernel/doc_and_source_set` 文档导出与 source-set 参数分类及 ADR-0021 路径守卫双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-cli-kernel/doc_and_source_set` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 第九片） |
| 前置 Spec | [SPEC-0590](0590-f6-cli-project-args-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0590](0590-f6-cli-project-args-machine-proof.md) 推进轨道 C，对 `crates/lang-cli/src/doc.rs` 的 `kovenc doc <path>` 参数分类与 `crates/lang-cli/src/source_set.rs` 的 `kovenc source-set --project <manifest>` 参数分类、ADR-0021 反斜杠逻辑路径拒收与绝对 POSIX `file://` 路径守卫抽离至 `crates/lang-cli-kernel/src/doc_and_source_set.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 `kovenc doc` 或 `kovenc source-set` 输出 JSON 或错误文案。

### 1.1 证明对象与源码对应

- `classify_doc_args`（`lang-cli-kernel::doc_and_source_set` ↔ `doc.rs`）：
  - **定理 1（`classifyDocArgs_valid_single`，`complete finite domain`）**：单参非选项路径恒接受。
  - **定理 2（`classifyDocArgs_option_rejected`，`complete finite domain`）**：单参以 `-` 开头恒报 `unknownOption`。
  - **定理 3（`classifyDocArgs_ge_two_rejected`，`unbounded`）**：参数个数 `≥ 2` 恒报 `expectedOnePath`。
- `classify_source_set_args` / `is_absolute_posix_file_uri_path`（`lang-cli-kernel::doc_and_source_set` ↔ `source_set.rs`）：
  - **定理 4（`classifySourceSetArgs_valid_pair`，`complete finite domain`）**：合法两参 `--project <path>` 恒接受。
  - **定理 5（`classifySourceSetArgs_ge_three_rejected`，`unbounded`）**：参数个数 `≥ 3` 恒报 `invalidUsage`。
  - **定理 6（`isAbsolutePosixPath_iff_starts_slash`，`unbounded`）**：非空路径满足 POSIX 绝对路径守卫当且仅当首字节为 `/`（47）。

### 1.2 Kani 有界验证（零 LLVM 子 crate 直接验证）

在 `crates/lang-cli-kernel/src/doc_and_source_set_kani.rs` 提供 3 个 harness（`cargo kani -p lang-cli-kernel --lib`）：
- `verify_cli_doc_args_classification_full_usize`
- `verify_cli_source_set_args_classification_full_usize`
- `verify_cli_source_set_path_guards_len_6`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 3 条定理为 `proved (model, unbounded)`、3 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_cli_doc_source_set/` 零 Mathlib。
- 不修改任何 JSON 序列化字段、URI 编码器或声明索引提取逻辑。

## 3. 验收清单

- [x] `formal/parser/f6_cli_doc_source_set/F6CliDocSourceSet.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliDocSourceSet.lean`（6 条定理：3 `unbounded` + 3 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`classifyDocArgs_valid_single`、`classifyDocArgs_option_rejected` 与 `classifySourceSetArgs_valid_pair` 零公理依赖，`classifyDocArgs_ge_two_rejected`、`classifySourceSetArgs_ge_three_rejected` 与 `isAbsolutePosixPath_iff_starts_slash` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #639 远端主 CI 与 F6 双轨作业验收合入 `main@ab09e64a5` 归档
