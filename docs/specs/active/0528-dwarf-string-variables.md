# SPEC-0528: DWARF `String` 调试类型与参数/局部变量信息

> **性质**：Phase 4 调试信息增量合同 · **状态**：in-progress · **读取时机**：扩展或验收 `lang-codegen` 的 DWARF `String` 参数与局部变量发射时 · **唯一真源**：本 Spec

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P4-0528` |
| 所属 Phase | Phase 4 Codegen & Debug Info；不改变语言语义、ABI 或非 debug LLVM IR |
| 语言规范 | [Guide v0.47](../../guide/README.md) |
| 前置 Spec | [SPEC-0527](../../archive/specs/0527-dwarf-local-variables-and-parameters.md) |
| 前置 ADR | [ADR-0011](../../adr/accepted/0011-first-dwarf-line-mapping.md)、[ADR-0018](../../adr/accepted/0018-string-owner-runtime-abi.md) |
| 影响范围 | `crates/lang-codegen/`（LLVM `DebugEmitter`、`debug_locals` 发射与 `debug_local_tests`） |
| 语言语义变更 | 否 |

## 1. Goal

在 [SPEC-0527](../../archive/specs/0527-dwarf-local-variables-and-parameters.md) 已落地标量调试信息的基础上，按 [ADR-0018](../../adr/accepted/0018-string-owner-runtime-abi.md) 为 `String`（`SsaTypeKind::StringOwner`）参数与局部变量生成准确、确定性且可在 `dwarfdump`/`lldb` 中检查的 DWARF 复合类型与位置记录，消除未终止字节被 C-string 越界读取以及借用指针参数/局部借用依赖偶发寄存器溢出的隐患。

## 2. 范围与需求

1. **DWARF `String` 结构体类型（对齐 ADR-0018 与 `TargetData`）**：
   - 当参数或局部变量的类型（或 `Loan` 目标类型）为 `SsaTypeKind::StringOwner` 时，`DebugEmitter` 在所属编译单元下创建并缓存共享的 `DICompositeType(DW_TAG_structure_type, name: "String")`：
     - 整体大小 `3 * pointer_bits`（bits）、对齐 `pointer_bits`（bits）；
     - 成员 `bytes`（偏移 `0`）：不透明指针类型（`DW_TAG_pointer_type` with null `PointeeTy`，避免 LLDB 把无 NUL 终止符的静态/堆字节切片误作 C-string 越界打印）；
     - 成员 `length`（偏移 `pointer_bits`）：目标指针位宽对应的无符号整数类型（64 位 `ULong` / 32 位 `UInt`）；
     - 成员 `capacity`（偏移 `2 * pointer_bits`）：同位宽无符号整数类型。
2. **Owned `String` 值变量与重赋值跟踪**：
   - `val`/`var`/`own` `String` 参数与局部变量通过 `alloca %koven.string.tN` 调试槽与声明/重赋值锚点 `store`（沿用 `updates` 多点定位）发射 `DILocalVariable` 与 `#dbg_declare`。
3. **Borrow `Loan` 变量统一间接寻址（`DW_OP_deref`）**：
   - 将 `EntityId::Loan` 的调试类型准入放宽为所有受支持的调试类型（含标量与 `SsaTypeKind::StringOwner`），覆盖默认 `Borrow` 模式 `String` 参数（`fun f(s: String)`）及后续标量借用；
   - 对 `self.loans` 中的指针值分配 `%dbg.<name> = alloca ptr`，在原始指令图锚点（入参在入口 `first_inst`，指令结果在 `first_non_phi_after(def_inst)`）写入 `store ptr %loan_ptr, ptr %dbg.<name>`，并以 `!DIExpression(DW_OP_deref)` 声明 `DILocalVariable`，确保 `-O0` 未被寄存器溢出的借用参数或中间借用指针在 DWARF 中始终保有合法内存地址，且类型保持为目标类型本身（如 `String`）。

## 3. 非目标

- 不发射 `DW_TAG_string_type`（已实证 Apple LLDB 报 `unhandled type tag DW_TAG_string_type`）；
- 不实现自定义 LLDB Python formatter（保留至编辑器侧 SPEC-0020）；
- 不扩展 `String?`（nullable）、`class`/`enum` 聚合体字段或容器内部元素的 DWARF 结构类型；
- 不改变非 debug（`None`）LLVM IR、SSA verifier 或语言前端产物。

## 4. 验收标准

- [x] 新增 `lang-codegen` 单元测试：验证 `String` 值变量（字面量/堆拼接/`var` 重赋值）与 `Borrow`/`own` `String` 参数生成确定性 LLVM debug IR（共享 `String` 复合类型、`bytes`/`length`/`capacity` 成员、`DW_OP_deref`、`var` 双 `store`），且 foreign `SourceMap` 仍失败不写 object。
- [x] macOS `dwarfdump --debug-info` 验证：`DW_TAG_structure_type` (`"String"`)、`DW_TAG_member`（`"bytes"`、`"length"`、`"capacity"`）、`DW_TAG_formal_parameter` 与 `DW_TAG_variable` 均具备完整位置记录，且链接后原生执行结果正确。
- [x] 本机 `/usr/bin/lldb --batch` 端到端断点验收：覆盖 `Borrow` `String` 参数、`var` `String` 初值与重赋值（含动态拼接）、`own` `String` 参数，验证 `frame variable` 返回准确 `length`、`capacity` 与 `bytes` 内存内容。
- [ ] `cargo fmt --all -- --check`、`cargo clippy -p lang-codegen --all-targets -- -D warnings`、改动 Rust 文件均 ≤ 1000 物理行、`python3 scripts/check_docs.py` 与 PR 双宿主 CI 通过。

## 5. 实施与验收记录（2026-11-29）

分支 `feature/spec-0528`（基于 `main` `a0b3af88`）：

- **LLVM 调试与原生定位测试**：`cargo test -p lang-codegen --lib llvm::debug_tests` 11 passed / 0 failed / 3 ignored（含 Refine 与 Compatibility 两条路径的 `String` 调试 IR、确定性验证及 `dwarfdump --debug-info` 与运行输出 `"hi!\nkoven\nkoven\n"`）。
- **Native 借用回归**：`cargo test -p lang-codegen --lib native::unit_tests::borrow_result_tests` 25 passed / 0 failed。
- **本机 macOS 真实 `lldb` 端到端测试**：`llvm::debug_tests::local_variables::lldb_reads_koven`（`--ignored`）2 passed / 0 failed（覆盖标量与 `String`：`str_vars.ko:4` 读出 `borrowStr` len=2/cap=0、`ownStr` len=3/cap=0、`literal` len=2/cap=0、`dynamic` len=3/cap=3 与 `hi!`；`str_vars.ko:6` 读出重赋值后 `dynamic` len=5/cap=5 与 `koven`）。
- **静态与门禁**：`cargo fmt --all -- --check`、`cargo clippy -p lang-codegen --all-targets -- -D warnings`（0 警告）、`python3 scripts/check_rust_sizes.py --base origin/main`（全部改动文件 ≤ 1000 物理行）与 `python3 scripts/check_docs.py`（1100 篇 Markdown）通过。
- **待办**：推送 PR 触发双宿主（macOS + Linux）正式 CI 验收后归档。
