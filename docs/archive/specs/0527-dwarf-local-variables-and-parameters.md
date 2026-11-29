# SPEC-0527: DWARF 函数参数与局部变量调试信息

> **性质**：Phase 4 调试信息增量合同 · **状态**：done · **读取时机**：追溯 `lang-codegen` DWARF 局部变量/参数调试发射与调试器验收历史时 · **唯一真源**：本 Spec

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P4-0527` |
| 所属 Phase | Phase 4 Codegen & Debug Info；不改变语言语义、ABI 或非 debug LLVM IR |
| 语言规范 | [Guide v0.47](../../guide/README.md) |
| 前置合同 | [ADR-0011](../../adr/accepted/0011-first-dwarf-line-mapping.md)、[ADR-0035](../../adr/accepted/0035-final-debug-artifact-publication.md) |
| 影响范围 | `crates/lang-codegen/`（SSA 调试绑定旁路与 LLVM DWARF 发射） |
| 语言语义变更 | 否 |

## 1. 目标与边界

按 [ADR-0011](../../adr/accepted/0011-first-dwarf-line-mapping.md) 预留的扩展路径，在保持既有源码行表、文件身份、符号链接名与 `DW_LANG_C` 互操作回退不变的前提下，为 Koven 函数参数与局部 `val`/`var` 变量生成可被 `lldb` / `lldb-dap` 读取的 DWARF 调试信息：

1. **SSA 调试绑定旁路**：在 `ssa::model::Function` 附加轻量 `debug_locals` 列表（记录源码名、`EntityId`、1-based 参数序号或局部变量标记与声明 `Origin`），不改变 SSA 指令语义、verifier 规则或非 debug LLVM IR。
2. **来源收集**：在 `ssa::refine` 与 `ssa::unit_lower` 降低函数参数和具名局部 `val`/`var`（跳过 `_`）时写入 `debug_locals`。
3. **LLVM DWARF 发射**：
   - `DebugPlan::build` 同步校验全部 `debug_locals` 的 `Origin`（保持 foreign `SourceMap` fail-loud 合同）。
   - 当模块包含至少一条 `debug_locals` 记录时，`DebugEmitter` 使用 `DWARFEmissionKind::Full`（否则保持 `LineTablesOnly`），为函数参数发射 `DILocalVariable`（`create_parameter_variable`），为局部变量发射 `DILocalVariable`（`create_auto_variable`），并通过 `alloca` + `store` + `LLVMDIBuilderInsertDeclareRecordBefore`（或标量 `Loan` 指针直接声明）在未优化代码下稳定保留变量值。
   - 首版类型映射覆盖基础标量（`Boolean`、`Char`、`Byte`/`Short`/`Int`/`Long`、`UByte`/`UShort`/`UInt`/`ULong`、`Float`/`Double`）；指针/引用与复合句柄映射为不透明指针类型，不提前冻结类/容器内部内存布局 ABI。

## 2. 非目标

- 不变更 `DW_LANG_C` language code（变更需独立 ADR）；
- 不承诺复杂类字段、泛型实例、闭包环境或容器内部元素的 DWARF 结构体类型图；
- 不改变非 debug LLVM IR 或优化管线；
- 不新增 Cargo 依赖。

## 3. 验收标准

1. `lang-codegen` 单元测试覆盖：
   - 既有行表与确定性测试全部通过；
   - 含参数与局部变量的 Koven 源码生成 `FullDebug`、`!DILocalVariable` 与确定性 IR，且 foreign `SourceMap` 仍在写 object 前失败；
   - 本机 `/usr/bin/lldb --batch` 端到端测试：在真实 Koven 源码行设断点命中后执行 `frame variable`，观测到预期参数名/局部变量名与源码值。
2. `cargo fmt --all`、`cargo clippy -p lang-codegen --all-targets -- -D warnings`、相关定向测试与 `python3 scripts/check_docs.py` 通过。

## 4. 验收记录（2026-11-29）

分支 `feature/spec-0527`（基于 `main` `fa358202`，实现提交 `a3919844`，[PR #504](https://github.com/Halckon/Koven/pull/504)）：

- **双宿主正式 CI 全绿**：[PR #504 CI](https://github.com/Halckon/Koven/actions/runs/46209208747)（macOS 14 + Ubuntu 24.04 Targeted Tests / D10 / E2 / Preview Producer & Independent Consumer / Clippy / Formatting / Docs & Line Guard 全部通过）；
- **本地定向单测**：`cargo test -p lang-codegen --lib llvm::debug_tests`：8 passed / 0 failed / 2 ignored（含 `dwarf_full_debug_emits_parameter_and_local_variables_deterministically` 与 `macho_full_debug_dwarfdump_contains_parameters_and_locals`）；
- **本机 macOS 真实 `lldb` 端到端验收**：`lldb_reads_koven_parameter_and_local_variable_values`（`--ignored`）passed（双断点实测：`vars.ko:5` 读出 `a = 32`、`flag = true`、`sum = 42`、`ratio = 2.5`、`current = 33`；`continue` 至 `vars.ko:7` 读出 `current = 34`，验证可变 `var` 重赋值调试位置跟踪）；
- **文档与尺寸门禁**：`python3 scripts/check_docs.py` 与 1000 物理行上限均通过；归档 head 与合并后 main CI 另行跟踪。
