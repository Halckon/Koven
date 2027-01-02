# ADR-0055：Koven 调用 C ABI 导入路线（I0 / FF0 合同与 I1 私有原型）

> **性质**：架构决策记录 · **状态**：proposed · **读取时机**：评估 Koven 主动调用外部 C 函数（FF0–FF4）、复用 `CCallSitePlan` / `ReverseImport` 或设计 I1/FF1 边界时 · **唯一真源**：本 ADR 记录 I0/FF0 的 J22 合同复审、现有代码缺口对账与 I1 私有标量后端原型边界；不启用任何 V1 公开 `extern` / `RawPtr` / `unsafe` 语法

## 状态

proposed

## 接受依据

不适用（`proposed`）。本文遵循 `docs/proposals/evolution-07-concurrency-async-io-ffi.md` §4.2–4.3 与 `docs/roadmap/v1.json` 中 `X10`（`priority=v2 / status=deferred`）的既有约束；导出线（ADR-0052）已在 `v1.0` 冻结收尾。

## 背景

Koven 的 **C ABI 库导出线**（ADR-0052）已覆盖 `.a` / `.dylib` / `.so` 导出、头文件、符号白名单与 ASan/UBSan 宿主探针。接下来要推进的是方向相反的能力：**Koven 主动调用外部 C 函数（导入）**。

需要明确区分两件事：

- `crates/lang-codegen/src/c_abi.rs` 现有的 `CCallSitePlan` 与 `CCallDirection::ReverseImport` 仅是后端无关的对称分类模型，用于测试导出/导入在标量与槽位上的对称性。
- 它**不是**一般 Koven 用户源码调用 C 的已交付能力。当前 `unsafe` / `extern` / `RawPtr` 仍未对普通源码启用，Guide 与 `X10` 路线图均未前移。

## 决策

### 1. FF0 / J22 五条边界合同与违反反例

按 Evolution 07 J22，Koven 调用 C 只承诺 C ABI，并固定以下五条合同：

| # | 合同 | 违反时的说明性反例 |
| --- | --- | --- |
| 1 | 外部调用一律是 `unsafe` 操作 | 若允许安全函数直接调用未验证的 C 函数 `void corrupt(int *p)`，C 侧可越界写或破坏 Koven 类型不变量，使安全代码的内存安全保证失效。 |
| 2 | 借用实参以指针传入，仅在调用期间有效；被调方若要留存，Koven 侧须显式使用 `RawPtr` | 若 C 函数 `register_cb_ptr(const int32_t *p)` 保存了 Koven 局部变量的借用指针并在返回后再次读取，局部变量析构/复用后即形成悬垂指针。 |
| 3 | 回调只接受无捕获的、以 C ABI 导出的函数，上下文经显式 `void *user_data` 传递 | 若允许捕获局部借用的闭包直接作为函数指针传给 C，C 侧可在闭包环境销毁后回调或以错误调用约定传参，造成未定义行为。 |
| 4 | `String` 与 C 字符串（NUL 结尾）之间只允许显式转换 | 若隐式把含内部 `\0` 或非 NUL 结尾的 Koven UTF-8 视图当 `const char *` 传给 `strlen`/`printf`，会导致截断或越界读取。 |
| 5 | `abort` 不展开，跨越 C 帧时直接终止进程 | 若允许异常/展开穿越 C 栈帧，C 侧未生成展开表或未按 RAII 清理的资源（锁、临时缓冲）将破坏进程状态；因此到达边界必须终止进程。 |

### 2. `CCallSitePlan` / `ReverseImport` 复用与缺口对账

| 层面 | 当前已有（可复用） | 距 I2 / FF1 的真实缺口 |
| --- | --- | --- |
| ABI 分类与属性 | `CTarget`、`CScalarType`（12 标量）、`CArgExtension`（`signext`/`zeroext`）、`CFnAbiPlan::call_site_plan(CCallDirection::ReverseImport)` | 尚无独立于 `CFnAbiPlan`（内部 `FunctionId` 绑定）的纯导入声明模型；非标量导入所有权规则不可直接照搬导出 wrapper（例如 C 返回的指针不自动具备 `Counter_free` 语义）。 |
| 符号与链接 | `validate_c_export_symbol_name`（非法标识符/关键字/保留前缀校验） | 尚无 `project.toml` 声明式外部链接输入（静态/动态库、系统库、目标平台 source-set 筛选）及链接阶段结构化缺失符号诊断。 |
| 权限与安全边界 | 无 | 依赖 Evolution U0/U1/AT1：特权包 gating、`unsafe` 块、`RawPtr` 地址来源与存活 loan 冲突检查。 |
| 私有后端调用点 | I1 原型（`c_import_i1.rs`，仅 `#[cfg(test)]`）验证真实 LLVM `declare` + `call` + C11 对象实链；`c_abi_import.rs` 提供独立于 `FunctionId` 的纯 `CImportFnPlan` / `CImportPlan` 与 `CImportLinkError`（兼容 macOS ld64 多行与 GNU ld 单行缺符号解析）；双目标 `emit_c_import_i1_ir` 已校验 `x86_64-unknown-linux-gnu` / `aarch64-apple-darwin` 上的 `signext`/`zeroext` 属性 | 仅覆盖无参/`Unit` 与 12 标量直接值参/返回；不包含聚合、字符串、`RawPtr`、回调、可变参数或闭包。 |

### 3. I1 私有后端原型边界

I1 严格限定为**私有后端证据**（不改 parser、类型检查、SSA verifier、Guide 或 `X10` 排期）：

- 仅接受 `AbiFamily::C`、`CCallDirection::ReverseImport`、合法且不重复的 C 符号名；
- 仅允许 `Unit` 与 12 种 `CScalarType` 直接值传递/返回，拒绝 `inout`、可空类型、`String`、POD、切片、句柄、回调与 `KovenNative`；
- 在双目标规则（`x86_64-unknown-linux-gnu`、`aarch64-apple-darwin`）下通过 `emit_c_import_i1_ir` 验证 `signext` / `zeroext` 属性；
- 通过真实 LLVM 对象发射与 `cc -std=c11` 独立编译的 C fixture 链接执行（含全部 12 种标量的极值往返：`INT8_MIN/MAX`、`UINT8_MAX`、`INT16_MIN/MAX`、`UINT16_MAX`、`INT32_MIN/MAX`、`UINT32_MAX`、`INT64_MIN/MAX`、`UINT64_MAX`、`FLT_MIN`、`DBL_MAX`、`0x10FFFF`），并验证结构化缺失符号诊断 `CImportLinkError`。

### 4. 已验证回执（仅 macOS arm64 宿主与双目标 IR；Linux ELF 步骤已接入 CI）

- `cargo test -p lang-codegen --lib c_import_i1`：11/11 通过（含 `c_import_plan_validates_target_duplicates_reserved_symbols_and_linker_stderr`、`i1_cross_target_ir_emits_exact_signext_and_zeroext_attributes`、`i1_all_twelve_scalars_extreme_value_round_trip`、`i1_end_to_end_links_and_calls_c11_scalar_fixture_and_reports_missing_symbol`、`c_import_link_inputs_filter_target_dedup_and_reject_flag_injection`、`i1_register_stack_spill_and_cpp17_extern_c_fixture_round_trip`、`explicit_c_string_boundary_rejects_interior_nul_null_unterminated_and_invalid_utf8`、`i1_links_against_prebuilt_static_archive_via_render_c_import_linker_args`、`i1_links_against_shared_library_with_rpath_from_different_cwd`、`j22_rule3_captureless_callback_contract_rejects_captures_and_missing_user_data`）。
- `cargo clippy -p lang-codegen --lib --tests -- -D warnings`：0 警告。
- `python3 scripts/check_docs.py`：通过（编号为 ADR-0055，已避开 accepted ADR-0053）。
- `.github/workflows/c-abi-linux-elf.yml`：已新增 `c_import_i1*.rs` 触发路径与 `cargo test --locked -p lang-codegen --lib c_import_i1` Linux ELF 步骤，并在动态符号白名单中仅排除版本节点 `A KOVEN_ABI_0_1`。

## 替代方案

### 方案 A：直接开放普通用户源码的 `extern "C"` 与裸指针

放弃。Evolution 既定前提 U0/U1/AT1 尚未核销，`X10` 仍为 `deferred/v2`；跳过 I0/I1 直接改公开语法会扩大 V1 的 `unsafe`/所有权边界。

### 方案 B：把导出 wrapper 逻辑镜像复制为导入实现

放弃。导出与导入是方向不同的边界：所有权、生命周期、`free` 策略与错误传播方向均不对称；仅复用类型分类、平台 calling convention 与 `signext`/`zeroext` 规则。

## 后果

收益：

- 在不触碰 V1 公开语言合同的前提下，先核销 FF0/J22 边界缺口，并用真实 LLVM 对象 + C11 链接运行证据确认 `ReverseImport` 计划可直接驱动外部 C 标量调用。

代价与风险：

- I1 仅是私有后端标量原型，**不代表 FF1 完成，也不代表 Koven 用户源码已可调用 C**；后续 FF1 仍需单独裁决 `X10` 排期并依赖 U0/U1/AT1。

## 关联

- 相关 Spec：无
- 相关提案：[evolution-07-concurrency-async-io-ffi.md](../../proposals/evolution-07-concurrency-async-io-ffi.md)、[evolution-04-route-capability-unsafe-suspend.md](../../proposals/evolution-04-route-capability-unsafe-suspend.md)
- 相关 ADR：[0052-c-abi-library-export.md](0052-c-abi-library-export.md)
- 取代的 ADR：无
- 被以下 ADR 取代：无
