# SPEC-0528: DWARF `String` 调试类型与参数/局部变量信息

> **性质**：Phase 4 调试信息增量合同 · **状态**：done · **读取时机**：追溯 `lang-codegen` DWARF `String` 参数与局部变量调试发射历史时 · **唯一真源**：本 Spec

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P4-0528` |
| 所属 Phase | Phase 4 Codegen & Debug Info；不改变语言语义、ABI 或非 debug LLVM IR |
| 语言规范 | [Guide v0.47](../../guide/README.md) |
| 前置 Spec | [SPEC-0527](../../archive/specs/0527-dwarf-local-variables-and-parameters.md) |
| 前置 ADR | [ADR-0011](../../adr/accepted/0011-first-dwarf-line-mapping.md)、[ADR-0018](../../adr/accepted/0018-string-owner-runtime-abi.md) |
| 影响范围 | `crates/lang-codegen/`（LLVM `DebugEmitter`、`debug_locals` 发射与 `debug_local_tests`） |
| 语言语义变更 | 否 |

## 1. Goal

在 [SPEC-0527](../../archive/specs/0527-dwarf-local-variables-and-parameters.md) 已落地标量调试信息的基础上，按 [ADR-0018](../../adr/accepted/0018-string-owner-runtime-abi.md) 为 `String`（`SsaTypeKind::StringOwner`）参数与局部变量生成准确、确定性且可在 `dwarfdump`/`lldb` 中检查的 DWARF 复合类型与位置记录，消除未终止字节被 C-string 越界读取以及借用指针形参依赖偶发寄存器溢出的隐患。

## 2. 范围与需求

1. **DWARF `String` 结构体类型（对齐 ADR-0018 与 `TargetData`）**：
   - 当参数或局部变量的类型（或 `Loan` 目标类型）为 `SsaTypeKind::StringOwner` 时，`DebugEmitter` 在所属编译单元下创建并缓存共享的 `DICompositeType(DW_TAG_structure_type, name: "String")`：
     - 整体大小 `3 * pointer_bits`（bits）、对齐 `pointer_bits`（bits）；
     - 成员 `bytes`（偏移 `0`）：无 `baseType` 的不透明指针类型（`DW_TAG_pointer_type` with null `PointeeTy`，避免 LLDB 把无 NUL 终止符的静态/堆字节切片误作 C-string 越界打印）；
     - 成员 `length`（偏移 `pointer_bits`）：目标指针位宽对应的无符号整数类型（64 位 `ULong` / 32 位 `UInt`）；
     - 成员 `capacity`（偏移 `2 * pointer_bits`）：同位宽无符号整数类型。
2. **Owned `String` 值变量与重赋值跟踪**：
   - `val`/`var`/`own` `String` 参数与局部变量通过 `alloca %koven.string.tN` 调试槽与声明/重赋值锚点 `store`（沿用 `updates` 多点定位）发射 `DILocalVariable` 与 `#dbg_declare`。
3. **借用形参间接寻址（`DW_OP_deref`）**：
   - 本轮 `DW_OP_deref` **仅保证借用形参可见**（覆盖默认 `Borrow` 模式 `String` 形参，如 `fun f(s: String)`）；
   - 对 `self.loans` 中的借用形参指针分配 `%dbg.<name> = alloca ptr`，在函数入口锚点写入 `store ptr %loan_ptr, ptr %dbg.<name>`，并以 `!DIExpression(DW_OP_deref)` 绑定到该形参的 `DILocalVariable` 声明，确保 `-O0` 下未被寄存器溢出的借用形参在函数存活期内保有合法内存地址，且 DWARF 类型保持为目标类型本身（如 `String`）。

## 3. 非目标

- **不覆盖局部借用与闭包捕获**：本轮不为局部借用（如 `borrow val`）或闭包捕获变量提供 `DW_OP_deref` 调试可见性承诺，也不顺手补齐局部借用调试记录；后续支持局部借用时，必须同时在 `BorrowEnd` 后保留生成调试信息所需的记录，并让调试位置在借用结束时失效，不能仅保留旧指针；
- 不在本轮扩展跨分支重赋值或标量借用的端到端调试验收（另开后续）；
- 不发射 `DW_TAG_string_type`（已实证 Apple LLDB 报 `unhandled type tag DW_TAG_string_type`）；
- 不实现自定义 LLDB Python formatter（保留至编辑器侧 SPEC-0020）；
- 不扩展 `String?`（nullable）、`class`/`enum` 聚合体字段或容器内部元素的 DWARF 结构类型；
- 不改变非 debug（`None`）LLVM IR、SSA verifier 或语言前端产物。

## 4. 验收标准

- [x] 新增 `lang-codegen` 单元测试：验证 `String` 值变量（字面量/堆拼接/`var` 重赋值）与 `Borrow`/`own` `String` 形参生成确定性 LLVM debug IR（共享 `String` 复合类型、`bytes` 指向无 `baseType` 的不透明指针、`bytes`/`length`/`capacity` 按目标指针位宽对齐偏移与总大小、`DW_OP_deref` 精确绑定到借用形参声明、`var` 双 `store`），显式钉住 `Compatibility` 路径覆盖，且 foreign `SourceMap` 仍失败不写 object。
- [x] macOS `dwarfdump --debug-info` 验证：`DW_TAG_structure_type` (`"String"`)、`DW_TAG_member`（`"bytes"`、`"length"`、`"capacity"`）、`DW_TAG_formal_parameter` 与 `DW_TAG_variable` 均具备完整位置记录，且链接后原生执行结果正确。
- [x] 本机 macOS 手动 `/usr/bin/lldb --batch` 端到端断点验收（`#[ignore]`，单独记录结果，不计入 CI 已覆盖）：覆盖 `Borrow` `String` 形参、`literal` 对照、`var` `String` 初值与重赋值（含动态拼接）、`own` `String` 形参，分别通过 `frame variable <name>` 核对字段并限读 `.bytes` 字节内容（`borrowStr` 为 `ko`、`literal` 为 `hi`、`dynamic` 为 `hi!` 与 `koven`）。
- [x] `cargo fmt --all -- --check`、`cargo clippy --locked --offline --workspace --all-targets -- -D warnings`、改动 Rust 文件均 ≤ 1000 物理行、`python3 scripts/check_docs.py` 与 PR 双宿主 CI 通过。

## 5. 实施与验收记录（2026-11-29）

分支 `feature/spec-0528`（基于 `main` `b8a5ca20`，实现提交 `0e7e2085`，[PR #505](https://github.com/Halckon/Koven/pull/505)）：

- **双宿主正式 CI 全绿**：[PR #505 CI](https://github.com/Halckon/Koven/actions/runs/46240049113)（Ubuntu 26.04 + macOS 15 `Workspace Check & Clippy` / `Targeted Tests` / `Targeted Tests D10 & Receipts` / `Targeted Tests E2` / `Preview Producer & Independent Consumer` / `Docs & Spec Structural Gate` / `Rust Code Formatting` / `Rust Physical Line Guard` / `Direct Workspace Dependency Guard` / `Parser Formal F5` / `Code CI Evidence v1` / `CI Passed` 共 26 项全部通过，11 项按路径跳过）。
- **LLVM 调试与原生定位测试**：`cargo test --locked --offline -p lang-codegen --lib llvm::debug_tests::` 11 passed / 0 failed / 3 ignored（含 Refine 与显式钉住的 Compatibility 两条路径：`String` 共享复合类型、无 `baseType` 的 `bytes` 不透明指针、按目标指针位宽对齐的偏移与总大小、`DW_OP_deref` 精确绑定到借用形参声明、`var String` 双 `store`，以及 `dwarfdump --debug-info` 与运行输出 `"hi!
koven
koven
"`）。
- **本机 macOS 非沙盒真实 `lldb` 端到端验收**：`cargo test --locked --offline -p lang-codegen --lib llvm::debug_tests:: -- --ignored` 3 passed / 0 failed（含 `lldb_reads_koven_string_parameter_and_local_values`，断点与 `frame variable` 校验通过）。
- **静态与门禁**：`cargo fmt --all -- --check`、`cargo clippy --locked --offline --workspace --all-targets -- -D warnings`、`python3 scripts/check_rust_sizes.py --base origin/main`（2909 个手写 Rust 文件，全部改动文件 ≤ 1000 物理行）与 `python3 scripts/check_docs.py`（1121 篇 Markdown）均已通过。