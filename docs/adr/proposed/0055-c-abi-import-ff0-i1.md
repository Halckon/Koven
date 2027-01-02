# ADR-0055：Koven 调用 C ABI 导入路线（I0 / FF0 合同与 I1/I2/I3 私有原型）

> **性质**：架构决策记录 · **状态**：proposed · **读取时机**：评估 Koven 主动调用外部 C 函数（FF0–FF4）、复用 `CCallSitePlan` / `ReverseImport` 或设计 I1/I2/I3/FF1 边界时 · **唯一真源**：本 ADR 记录 I0/FF0 的 J22 合同复审、现有代码缺口对账与 I1/I2/I3 私有后端原型边界；不启用任何 V1 公开 `extern` / `RawPtr` / `unsafe` 语法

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

| 层面 | 当前已有（可复用） | 距 FF1 的真实缺口 |
| --- | --- | --- |
| ABI 分类与属性 | `CTarget`、`CScalarType`（12 标量）、`CArgExtension`（`signext`/`zeroext`）、`CFnAbiPlan::call_site_plan(CCallDirection::ReverseImport)`；`c_abi_import.rs` 提供独立于 `FunctionId` 的纯 `CImportFnPlan` / `CImportPlan` | 非标量导入所有权规则（如 C 返回指针的释放策略）尚未上升到公开语言类型系统；不包含可变参数（variadic）或按值大结构体传递。 |
| 符号与链接 | `validate_c_export_symbol_name`、`CImportLinkError`（兼容 macOS ld64 多行与 GNU ld 单行缺符号解析）、`CLinkInput` / `render_c_import_linker_args`（目标筛选、去重、防 flag 注入） | 尚无 `project.toml` 声明式外部链接输入与 CLI 链接管线集成。 |
| 权限与安全边界 | `#[cfg(test)]` 独立契约模型（J22 第 3 条无捕获回调校验、第 4 条显式 C 字符串边界、`validate_borrowed_ptr_call` aliasing/null/overflow/留存模型）；**尚未接入** I2 声明验证或发射调用 | 依赖 Evolution U0/U1/AT1：特权包 gating、`unsafe` 块、统一 `RawPtr` 计划凭据与拒绝路径、存活 loan 冲突检查。 |
| 私有后端调用点 | I1（`c_import_i1*.rs`）与 I2（`c_import_i2*.rs`）原型（均仅 `#[cfg(test)]`）已验证 LLVM `declare` + `call`、双目标 IR、C11/C++17 对象、`.a` / `.dylib`/`.so` + `rpath`、借用指针、显式 C 字符串、不透明指针、`(fn_ptr, void *user_data)` 回调与重入、POD 结构体布局与借用切片 `(NULL, 0)` | 仅为私有后端测试证据，未接通 Koven 前端语法、类型检查或 SSA verifier。 |

### 3. I1 私有后端原型边界

I1 严格限定为**私有后端证据**（不改 parser、类型检查、SSA verifier、Guide 或 `X10` 排期）：

- 仅接受 `AbiFamily::C`、`CCallDirection::ReverseImport`、合法且不重复的 C 符号名；
- 仅允许 `Unit` 与 12 种 `CScalarType` 直接值传递/返回，拒绝 `inout`、可空类型、`String`、POD、切片、句柄、回调与 `KovenNative`；
- 在双目标规则（`x86_64-unknown-linux-gnu`、`aarch64-apple-darwin`）下通过 `emit_c_import_i1_ir` 验证 `signext` / `zeroext` 属性；
- 通过真实 LLVM 对象发射与 `cc -std=c11` 独立编译的 C fixture 链接执行（含全部 12 种标量的极值往返：`INT8_MIN/MAX`、`UINT8_MAX`、`INT16_MIN/MAX`、`UINT16_MAX`、`INT32_MIN/MAX`、`UINT32_MAX`、`INT64_MIN/MAX`、`UINT64_MAX`、`FLT_MIN`、`DBL_MAX`、`0x10FFFF`），并验证结构化缺失符号诊断 `CImportLinkError`。

### 4. I2 私有后端原型边界（`c_import_i2.rs`，仅 `#[cfg(test)]`）

在保留 I1 纯标量边界不变的前提下，I2 原型进一步验证非标量借用与回调调用约定（同样**不修改** V1 parser/frontend/verifier/Guide/`X10`）：

- 借用标量指针（`const T *` / `T *`）：仅在调用期间有效，实测读取与原地写回；
- 显式 C 字符串（`const char *`）与不透明指针返回（`void *`）：不自动假定 Koven `free` 语义；
- 无捕获回调（`CallbackWithUserData`）：强制以 `(fn_ptr, void *user_data)` 成对降级，符合 J22 第 3 条。

### 5. 已验证回执（仅 macOS arm64 宿主与双目标 IR；Linux ELF 由 PR CI 实跑）

- `cargo test -p lang-codegen --lib c_import_i`：**30/30** 通过（I1 11 项 + I2 8 项 + I3 11 项；I1/I2/I3 已统一复用 `apply_ext_attr` / `apply_ext_attr_to_call_site`，并在双目标实际 `call` 指令上校验 `signext`/`zeroext` 参数与返回属性，含 `i8`/`i16`/`i1`）。
- I3（`c_import_i3.rs`、`c_import_i3_tests.rs`、`c_import_i3_status_tests.rs`、`c_import_i3_cpp_san_tests.rs`、`c_import_i3_shared_tests.rs`、`c_import_i3_ownership_tests.rs`，仅 `#[cfg(test)]`）已将发射前校验收口至 `validate_i3_plan`：拒绝标量 `nullable` / `explicit_raw_ptr`、未标注 `explicit_raw_ptr` 的跨调用留存（J22 #2，同时正向覆盖非释放函数的 `retained_after_call: true && explicit_raw_ptr: true` 计划与 IR）、`koven_i3_call_` 保留 shim 前缀、标量误标 `OwnedByCAllocator`、保留 libc 释放符号及缺少/签名不匹配/`const`/多参/自释放/`retained_after_call` 释放参数的显式 C 释放符号；对象发射前校验 `target == host`；并实测两组独立释放配对及计数器（均基于 `malloc`/`free`，不代表不同底层分配器实现或自动分配器选择）、`Borrowed` / `OwnedByCAllocator` 返回所有权、动态库 `rpath` 跨目录释放、回调状态码错误传播、`g_live == 0` 零泄漏生命周期、C++17 `new`/`delete` 析构平衡及独立预检后的宿主 ASan/UBSan 探针。
- `cargo clippy -p lang-codegen --lib --tests -- -D warnings`：0 警告。
- `python3 scripts/check_docs.py`：通过（编号为 ADR-0055，已避开 accepted ADR-0053）。
- `.github/workflows/c-abi-linux-elf.yml`：已覆盖 `c_import_i*.rs` 触发路径、`feature/c-abi-import-*` 目标分支与 `cargo test --locked -p lang-codegen --lib c_import_i` 步骤，并在动态符号白名单中仅排除版本节点 `A KOVEN_ABI_0_1`；commit `f9a910a0` 已在 Linux ELF runner 实测 **30/30 通过**（0 失败、0 ignored），后续改动待新一轮 CI 复验。

### 6. FF0–FF1 缺口与验收清单

| 验收项 | 当前状态 | 现有证据（仅 `#[cfg(test)]`） | 进入 FF1 前的剩余阻塞项 |
| --- | --- | --- | --- |
| J22 #1：外部调用一律 `unsafe` | 未实现（前端未开） | 文档合同（§1） | U0/U1/AT1：`unsafe` 块、特权包 gating 与 verifier 检查 |
| J22 #2：借用指针仅调用期有效、留存须显式 `RawPtr` | I3 发射前闸门已验证；aliasing 为独立模型 | `c_import_i3.rs`（`validate_i3_plan` 发射前拒绝未标注留存、显式 `Borrowed`/`OwnedByCAllocator`）、`c_import_i3_tests.rs`、`c_import_i3_status_tests.rs`；`c_import_i2_interop_tests.rs` 中 `validate_borrowed_ptr_call` 仍为独立契约模型 | 前端 `RawPtr` 类型、完整 aliasing/loan 冲突检查与释放责任建模 |
| J22 #3：无捕获 C 回调 + 显式 `void *user_data` | 后端原型已验证 | `c_import_i1_boundary_tests.rs`、`c_import_i2_tests.rs`、`c_import_i2_edge_tests.rs`、`c_import_i2_interop_tests.rs` | 前端闭包捕获检查与 C ABI 函数指针类型语法 |
| J22 #4：`String` / C 字符串显式转换 | 后端原型已验证 | `c_abi_import_cstr.rs`、`c_import_i1_boundary_tests.rs`（拒绝内部 `\0`、`NULL`、未终止与非法 UTF-8） | 公开标准库显式转换 API |
| J22 #5：`abort` 跨 C 帧直接终止不展开 | 宿主已验证 | `c_import_i2_edge_tests.rs`（`SIGABRT` 无展开） | 需 Linux ELF CI 实跑确认（已接入 workflow） |
| 链接输入与缺失符号诊断 | 纯后端模块已验证 | `c_abi_import.rs`、`c_abi_import_link.rs`、`c_import_i1_abi_tests.rs`、`c_import_i1_boundary_tests.rs` | `project.toml` 声明式配置与 CLI 链接器接入 |
| 公开语法与排期边界 | 保持冻结 | 无 parser/verifier/Guide/`X10` 改动 | 需单独裁决 `X10`（当前 `priority=v2 / status=deferred`） |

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
