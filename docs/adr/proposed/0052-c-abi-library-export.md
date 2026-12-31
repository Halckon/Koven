# ADR-0052：Koven 静态库、动态库导出与双向 C ABI（v0.1 / v0.2）

> **性质**：架构决策记录 · **状态**：proposed · **读取时机**：设计、实现或扩展 Koven 静态库（`.a`）、动态库（`.dylib`/`.so`）导出、公开 C 头文件生成、`[c-library]` 清单配置与双向 C ABI 边界时 · **唯一真源**：本 ADR 的 v0.1/v0.2 C ABI 合同、符号白名单规则与原子产物提交契约

## 状态

proposed

## 接受依据

不适用（`proposed`）。v0.1 已通过 PR #1010 合入 `main`；v0.2 在隔离分支 `feature/c-abi-v02` 完成标量扩展、`inout` 指针桥接、`String` 视图输入、`String` 固定缓冲区输出、`project.toml` `[c-library]` 声明式配置与 `--emit-pkg-config` 落地及 macOS arm64 端到端验证，待 Linux CI 补跑 ELF `.so` 端到端回归并经用户明确确认后转为 `accepted`。

## 背景

Koven 现有原生构建链以可执行文件（隐式/显式进程入口 `main`）为默认目标：对象发射与 DWARF 调试计划依赖单一入口函数，链接器封装只输出可执行产物，且尚无稳定的跨语言 C ABI 边界。

与此同时，Koven 的 V1 Refine/SSA 主路径收敛与 V2 所有权内核接管（[ADR-0050](0050-lang-frontend-kernel-production-takeover.md)）正在独立推进。为了在不干扰主路径的前提下支持将 Koven 算法与核心逻辑以 `.a`/`.dylib`/`.so` 形式提供给 C/C++ 及外部宿主调用，需要一套最小、明确、可验证且与内部 `KovenNative` 调用约定严格解耦的 C ABI 合同。

## 决策

### 1. 冻结的 v0.1 / v0.2 C ABI 合同

- **目标平台**：`x86_64-unknown-linux-gnu`（ELF / SysV AMD64）与 `aarch64-apple-darwin`（Mach-O / AAPCS64 Darwin）。
- **允许的标量类型**：
  - v0.1 定宽有符号/无符号整数：`Byte`（`int8_t`）、`UByte`（`uint8_t`）、`Short`（`int16_t`）、`UShort`（`uint16_t`）、`Int`（`int32_t`）、`UInt`（`uint32_t`）、`Long`（`int64_t`）、`ULong`（`uint64_t`）；
  - v0.2 标量扩展：`Boolean`（C11 `bool`，按需引入 `<stdbool.h>`，窄整数/布尔值按平台 ABI 标注 `zeroext` 并规范化非零值）、`Float`（`float`）、`Double`（`double`）。
- **允许的参数形态**：
  - 默认共享借用标量参数（`ParameterMode::Borrow` / `LoanKind::Shared`）：按 C 值接收并在 wrapper 入口分配局部栈槽（`alloca` + `store`）传给内部 `KovenNative` 函数；
  - v0.2 标量 `inout` 参数（`LoanKind::Exclusive`）：映射为 C 指针 `T *`，入口对 `NULL` 执行运行时 `abort()` 保护，调用前逐一从 C 指针读入独立入口局部栈槽（`Boolean *` 按字节 `!= 0` 规范化）以隔离同址别名、保持内部独占借用约束，调用返回后严格按参数从左到右顺序将局部栈槽回写至对应 C 指针（`Boolean *` 零扩展写回 `0/1`）；
  - v0.2 只读 `String` 视图参数（`s: String` 共享借用）：映射为 `(const uint8_t *argN_ptr, size_t argN_len)`（按需引入 `<stddef.h>`），入口执行零拷贝边界校验（`len > 0 && ptr == NULL`、`len > i32::MAX` 或非法 RFC 3629 UTF-8 均触发运行时 `abort()`；`NULL + 0` 映射至 `koven.zst.sentinel`），直接构造非拥有视图槽 `{safe_ptr, len, 0}` 传入内部函数。
- **允许的返回类型**：
  - 上述 11 种标量类型及 `Unit`（映射为 C `void`）；
  - v0.2 `String` 固定缓冲区输出（`CResultPlan::StringBuffer`，零前端改动）：C 侧函数返回 `int32_t` 并追加 `(uint8_t *out_ptr, size_t out_cap, size_t *out_len)`；入口对 `out_len == NULL` 或 `out_cap > 0 && out_ptr == NULL` 触发运行时 `abort()`；返回 `0` 表示成功写入（`len == 0` 跳过 `memcpy`），返回 `1` 表示 `out_cap < len` 且 `*out_len = len`；无论 `0` 还是 `1` 均由 wrapper 自动调用 `koven.drop.t*` + `free` 释放内部 `String` 所有权。
- **允许的函数形态**：显式白名单中的顶层单态函数，固定参数个数，无可变参数。
- **明确排除（Non-Goals for v0.2）**：`Char`、`inout String`、资源对象、闭包、聚合按值传参/返回、借用/carrier 返回、多返回值、裸指针/句柄生命周期协议、用户级 `extern` 导入语法、回调函数与跨 C 栈帧异常展开。

### 2. 分层 C ABI 模型与对称验证

- 在 `crates/lang-codegen/src/c_abi.rs`（及头文件/符号脚本渲染 `c_abi_render.rs`）建立与 LLVM 对象解耦的纯分类模型（`AbiFamily`、`CTarget`、`CScalarType`、`CArgExtension`、`CFnAbiPlan`、`CCallSitePlan`、`CLibraryExportPlan`），导出包装与反向 C 导入夹具共用同一套分类规则，窄整数与 `Boolean` 显式标注 `signext` / `zeroext`。
- 内部 `KovenNative` 实现保持内部链接（`Linkage::Internal`），仅导出包装函数使用 `Linkage::External` 和逐字 C 符号名，杜绝自动改名兜底，并保证两个独立 Koven `.a` 静态库共链时不会因同名内部辅助函数发生符号冲突。

### 3. 符号白名单与硬拒绝规则

编译期硬拒绝以下情形：
1. 空导出白名单；
2. 重复的公开 C 导出符号名；
3. 与进程入口 `main` 冲突；
4. 与 Koven 运行时（`koven_*` / `__koven_*`）、生成头文件宏（`KOVEN_API` 与防碰撞头文件保护宏 `KOVEN_<LIB>_<FNV1A64>_H`）、`<stdint.h>`/`<stddef.h>` 类型别名及标准宏（含 `intmax_t`/`uintmax_t`/`int_least*_t`/`int_fast*_t` 与 `INT*_MIN`/`INT*_MAX`/`UINT*_MAX`/`INT*_C`/`UINT*_C`/`SIZE_MAX`/`PTRDIFF_*`/`NULL` 等）或保留 libc/外部符号冲突；
5. 非法 C11 标识符或 C11/C++17 关键字（含 C++ 替代运算符）；
6. 超出 v0.2 合同的参数或返回类型。

### 4. 独立库调试单元与原子产物提交

- 库模式通过 `DebugPlan::build_for_library` 以首个导出函数为 CU 根生成 DWARF 调试信息，不依赖也不伪造 `main`，不关闭调试输出。
- `crates/lang-cli/src/linker/c_library.rs` 的 `package_c_library` 将 `.h`、`.a`/`.dylib`/`.so` 与可选 `<lib_name>.pc` 生成在临时 staging 目录，并将链接器导出控制文件（Linux ELF `exports.map` / macOS Mach-O `exports.lst`，均通过 `-Xlinker` 传递以兼容含逗号路径）隔离在独立子目录 `control/` 下，彻底避免自定义 `--header-name exports.lst`/`exports.map` 被覆盖；提交阶段通过 Unix 目录 `flock` 对同一 `output_dir` 串行提交（零额外锁文件），先校验所有目标路径均非目录并按槽位无损备份已有文件，若任意后续 `rename`（含 `.pc` 第三次替换）失败则按逆序完整回滚恢复所有先提交文件，保证同名库并发构建不交错且任意失败下目标目录配套产物保持一致。

### 5. CLI 参数合同与 `project.toml` `[c-library]` 声明式配置

单文件与多文件项目库构建均复用 `kovenc build`，在出现任意库构建专用选项（`--c-library`、`--emit-pkg-config`、`--lib-kind`、`--lib-name`、`--export`、`--header-name`、`--out-dir`，含 `=` 形式）时分派到独立库编排路径（漏传 `--lib-kind` 时直接报 `missing --lib-kind` 而非可执行用法错误，原有可执行 `build`/`run` 零改动）：

```text
kovenc build <source.ko> [--source-root <dir>] --lib-kind <static|shared> \
  --lib-name <name> --export <fn[:c_name]>... [--header-name <name.h>] [--emit-pkg-config] --out-dir <dir>

kovenc build --project <project.toml> [--c-library] [--lib-kind <static|shared>] \
  [--lib-name <name>] [--export <qualified-name[:c_name]>...] [--header-name <name.h>] [--emit-pkg-config] [--out-dir <dir>]

kovenc build --workspace <project.toml> --member <name> [--c-library] [--lib-kind <static|shared>] \
  [--lib-name <name>] [--export <qualified-name[:c_name]>...] [--header-name <name.h>] [--emit-pkg-config] [--out-dir <dir>]
```

补充约束：
- **`project.toml` `[c-library]` 声明式配置（v0.2）**：项目清单支持可选顶层 `[c-library]` 表（纯 workspace 根清单禁止声明），包含 `kind`（`"static"`/`"shared"`）、`name`、`header-name`、`out-dir`（相对 manifest 目录且受可移植相对路径规则约束）、`exports`（保序字符串数组）与 `pkg-config`（布尔开关，默认 `false`）。`--project` / `--workspace --member` 模式下可通过 `--c-library` 直接按清单构建，任意显式 CLI 选项均覆盖清单默认值；`--emit-pkg-config` 或 `pkg-config = true` 时同步输出 `<lib_name>.pc`（对空格/`$`/`#`/`\` 转义并兼容含逗号目录的 `-Xlinker -rpath`）且禁止 `--header-name` 与 `<lib_name>.pc` 碰撞。
- 所有长选项均支持 `--flag <value>` 与 `--flag=<value>` 两种传参形式（含 `--project=`、`--workspace=`、`--member=`、`--source-root=`、`--lib-kind=`、`--lib-name=`、`--header-name=`、`--out-dir=`、`--export=`），布尔开关 `--c-library` 与 `--emit-pkg-config` 禁止携带 `=` 值或重复指定；空位置源码路径与空值及混用重复参数均在 CLI 解析阶段立即拒绝。
- `--lib-name` 须以 ASCII 字母、数字或 `_` 开头，其余字符仅允许 ASCII 字母、数字、`_`、`-`（禁止以 `-` 开头以免注入链接器参数；生成头文件保护宏 `KOVEN_<NAME>_<FNV1A64_HEX>_H` 时携带原始库名的 64 位 FNV-1a 十六进制指纹，保证 `foo-bar` 与 `foo_bar` 在同一翻译单元中共含不互相屏蔽）；`--header-name` 须为不含路径分隔符、空白及 `..` 且不以 `-`/`.` 开头、不以 `.` 或 `.ko`（大小写不敏感）结尾的普通文件名，默认回退为 `<lib_name>.h`，且禁止与生成的库产物文件名、`.pc` 文件名或所需 C 标准头文件（`stdint.h`、`stdbool.h`、`stddef.h`，均大小写不敏感）同名冲突；`-o` 可作为 `--out-dir` 别名；单值参数禁止重复指定；单文件、项目与工作区模式均禁止头文件、库产物或 `.pc` 路径覆盖已有源码或 manifest 文件。
- 公开 C 导出符号合法性及重复公开 C 符号检测同时在 CLI 解析阶段前置校验，非法调用在触碰磁盘与前端编译前即以退出码 `2` 快速失败。
- `stdout` 输出的 `link:` 建议命令对含空格、单引号或特殊字符的输出路径自动施加 POSIX 单引号转义，对以 `-` 开头的相对输出目录自动规范为 `./-…`，且当 `--out-dir` 含逗号（`,`）时自动改用 `-Xlinker -rpath -Xlinker <path>`，可直接原样交由 `/bin/sh -c` 执行。
- 生成的公开 `.h` 头文件以 `#ifndef KOVEN_API` 保护可见性宏定义，按需包含 `<stdbool.h>` / `<stddef.h>`，支持在同一 C11/C++17 编译单元内重复包含与多库头文件并存，并允许宿主通过 `-DKOVEN_API=...` 覆写。
- 支持将同一 Koven 顶层函数通过多条 `--export <fn>:<c_alias>` 导出为多个独立 C 符号；`--project` 与 `--workspace --member` 模式下，`--export` 仅允许导出当前根项目（不含传递依赖包）中非 `private` 且带函数体的顶层函数，带包限定符（含 `.`）的导出必须显式提供 `:<c_name>`，不自动改名；生成的 `.h` 头文件严格按声明顺序输出函数原型。
- 同时支持基础单元（对齐 `final_types` 最终类型准入见证）与单文件/多文件项目含 `const val` 的常量单元，并保持单文件、项目与工作区模式下 `--message-format=json` 前端诊断退出码 `1`、JSON Lines 输出及失败保留已有产物一致。

### 6. 验证矩阵与实测状态

- **macOS arm64（LLVM 21，已实测全通过）**：
  - 核心单元与 IR 验证：`lang-codegen-kernel` 边界绑定、`lang-codegen` 分类器/目标三元组/全 11 标量与 `inout`/`StringView`/`StringBuffer` 跨平台对称性/条件 `<stdbool.h>` 与 `<stddef.h>` 头文件及符号脚本确定性、LLVM IR 窄整数与 `Boolean` `signext`/`zeroext` 扩展、共享借用与 `inout` 指针桥接、`StringView` 零拷贝 UTF-8 校验、`StringBuffer` 自动 `koven.drop.t*` 释放、多别名包装与无 `main` 库 DWARF。
  - CLI 与宿主端到端验证：覆盖 v0.1 全量套件与 v0.2 新增端到端套件（`Boolean`/`Float`/`Double` 标量与条件 `<stdbool.h>`；标量 `inout` 指针读写与 `NULL` 触发 `SIGABRT`；只读 `String` 视图输入、空串 `NULL+0`、Unicode 多字节及非法 UTF-8/`NULL+nonzero` 触发 `SIGABRT`；`String` 固定缓冲区输出 `0`/`1` 双阶段查询扩容、空串与多字节 UTF-8、`out_len == NULL`/`out_cap > 0 && out_ptr == NULL` 触发 `SIGABRT` 与 1000 次循环释放回归；`project.toml` `[c-library]` 声明式构建、CLI 覆盖、workspace 成员构建、纯 workspace 拒绝、`--emit-pkg-config` `.pc` 路径转义与三文件回滚），以及原有可执行 `build`/`run` 零退化。
- **Linux x86_64（待 Linux CI / 宿主补跑）**：
  - 已完成 `x86_64-unknown-linux-gnu` 分类器对称性、ELF `--version-script` 生成与独立 C 半边夹具验证；真实 Linux 宿主机上的 `kovenc` ELF `.so` 端到端链接与 `dlopen` 回归待在 Linux CI 环境补跑。

## 替代方案

### 方案 A：直接承诺内部 `KovenNative` 调用约定为跨版本稳定 ABI

放弃。内部 `KovenNative` 仍随借用返回、carrier、closure 与优化演进，冻结内部 ABI 会锁死编译器演进并泄露内部内存布局。

### 方案 B：在库构建中自动合成空 `main` 或关闭 DWARF 调试信息

放弃。伪造 `main` 会污染宿主链接符号表，关闭 DWARF 会破坏库侧原生调试能力；采用独立库 CU 根可以零侵入地同时满足两者。

## 后果

收益：

- 在完全不触碰 V1 Refine/SSA 主路径与 V2 内核接管的前提下，提供从 `.ko` 源码与 `[c-library]` 项目清单直出 `.a`/`.dylib`/`.so`、C11/C++17 兼容 `.h` 与 `.pc` 的端到端能力。
- 严格的符号白名单、内部链接隔离、运行时边界保护与原子 staging/回滚降低了 C 宿主集成和增量重建的破坏风险。

代价与风险：

- v0.2 将表面扩展至 11 种标量、标量 `inout` 与只读/固定缓冲区 `String`；聚合、资源句柄与回调生命周期仍需在后续独立版本中设计。
- 当前端到端实测已在 macOS arm64（LLVM 21）完成；Linux x86_64 侧已完成独立 C 半边夹具验证，仍需在 Linux CI/宿主上补跑真实 `kovenc` ELF `.so` 端到端测试。

## 关联

- 相关 Spec：无
- 相关提案：[evolution-07-concurrency-async-io-ffi.md](../../proposals/evolution-07-concurrency-async-io-ffi.md)
- 取代的 ADR：无
- 被以下 ADR 取代：无

---

## C ABI v0.3 增量契约（零前端变更）

在保持 v0.1 / v0.2 二进制与头文件兼容的前提下，v0.3 在 `lang-codegen` 分类、头文件渲染与 LLVM 导出包装器层扩展了以下跨语言类型契约：

1. **Unicode 标量值 `Char`**：
   - 映射为 C11/C++17 `uint32_t`（支持值参、`inout Char` 指针与返回值）。
   - 所有跨边界入参（值参、`inout` 读入、非空 `const uint32_t *`）均在包装器入口校验 Unicode 标量值范围（拒绝 `> 0x10FFFF` 及代理区 `0xD800..=0xDFFF`），非法值触发运行时中止。
2. **可空标量 `T?`（`InlineNullable { inner, niche: false }`）**：
   - 参数 `x: T?` 映射为 `const T *argN`（`NULL` 表示 `null`，非空指针解引用并按需执行 `bool` 规范化或 `Char` 校验；`inout T?` 拒绝导出）。
   - 返回 `T?` 映射为 `bool fn(..., T *out_val)`（`zeroext i1` 返回值：`true` 表示有值并写入 `*out_val`，`false` 表示 `null` 且不写 `*out_val`；`out_val == NULL` 在调用前中止）。
3. **只读数值标量序列视图 `List<T>` / `Array<T>`**：
   - 仅限共享借用的只读 `List<T>` / `Array<T>`，元素类型为固定宽度数值标量（`Int8..Uint64`、`Float32`、`Float64`；显式拒绝 `MutableList`、`inout`、所有权值传参、`Boolean` 与 `Char`）。
   - 映射为 `(const T *argN_ptr, size_t argN_len)` 零拷贝视图；包装器校验 `len > 0 && ptr == NULL`、`len > max_buffer_bytes / sizeof(T)` 以及元素自然对齐 `(uintptr_t)ptr % alignof(T) != 0`；空视图（`len == 0`）替换为满足最大元素对齐要求的内部非空哨兵地址。
4. **纯数值 `Copyable` POD `value class` 结构体**：
   - 仅限非空、非泛型、`Ownership::Copyable` 且字段递归为固定宽度数值标量（不含 `Boolean`/`Char`）或嵌套 POD `value class` 的 `Aggregate`；拒绝堆 `class`、含所有权字段类型、空结构体与泛型值类。
   - 头文件按拓扑依赖顺序在 `extern "C"` 内发射 `typedef struct { ... } Name;`，校验类型名、字段名及与导出函数名的冲突。
   - 全部跨架构统一按指针传递（避免 SysV AMD64 与 AAPCS64 寄存器拆分差异）：只读参数 `const S *argN`、`inout` 参数 `S *argN`（经入口栈槽隔离借用并按从左到右顺序回写，防同址别名破坏独占借用）、返回值 `void fn(..., S *out_val)`；任一指针为 `NULL` 时中止。

---

## C ABI v0.4 增量契约（只读 POD 结构体序列视图）

在 v0.3 纯数值 `Copyable` POD `value class` 结构体与只读标量序列视图基础上，v0.4 允许跨边界零拷贝传入只读 POD 结构体序列视图（零前端变更）：

- **允许形态**：仅限共享借用（`LoanKind::Shared`）的只读 `List<S>` / `Array<S>`，其中元素 `S` 必须满足 v0.3 纯数值 `Copyable` POD `value class` 约束（含嵌套 POD 结构体）；拒绝 `MutableList<S>`、`inout`、所有权值传参以及含 `Boolean`/`Char`/非 `Copyable` 字段的结构体。
- **C ABI 签名与头文件**：映射为 `(const S *argN_ptr, size_t argN_len)`，按需包含 `<stddef.h>`；参数名生成复用避开 `typedef` 阴影的命名逻辑（例如 `value class arg0_ptr` 时自动生成 `arg0_ptr_p`）。
- **运行时边界校验与布局**：`CPodStructDef::layout` 按 C11 / SysV AMD64 / AAPCS64 自然对齐规则递归计算 `(size_bytes, alignment)`（含字段填充与尾填充）；包装器与标量切片视图共用 `lower_slice_view_param`，校验 `len > 0 && ptr == NULL`、`len > max_buffer_bytes / sizeof(S)` 与 `(uintptr_t)ptr % alignof(S) != 0`；空视图（`len == 0`）替换为满足最大元素对齐要求的内部非空哨兵地址。
- **可空 POD 结构体 `S?`（`InlineNullable { inner: S, niche: false }`）**：参数 `p: S?` 映射为 `const S *argN`（`NULL` 表示 `null`，非空时解引用构造 `{ true, S }`；拒绝 `inout S?` 与含非数值字段的 POD 结构体）；返回值 `S?` 映射为 `bool fn(..., S *out_val)`（`true` 表示有值并写入 `*out_val`，`false` 表示 `null` 且不写 `*out_val`；`out_val == NULL` 触发运行时中止），按需引入 `<stdbool.h>`。
- **只读 `Char` 序列视图（`List<Char>` / `Array<Char>`）**：映射为 `(const uint32_t *argN_ptr, size_t argN_len)`，在复用空指针、长度溢出与 4 字节对齐校验后，通过无栈分配的纯 SSA 循环逐元素执行 Unicode 标量值校验（拒绝 `> 0x10FFFF` 及代理区 `0xD800..=0xDFFF`）；`Boolean` 序列视图与 `MutableList<Char>` 仍拒绝导出。
- **POD `value class` 结构体中的 `Char` 字段**：允许 `Copyable` POD 结构体递归包含 `Char` 字段（C 侧映射为 `uint32_t`），并在 `PodStructConstPtr`、`PodStructInOutPtr`、`NullablePodStructPtr` 与 `PodStructSliceView` 入口递归执行 Unicode 标量值校验；`Boolean` 字段仍拒绝导出。
- **POD 结构体 ABI 布局静态断言**：生成头文件在每个 `typedef struct { ... } Name;` 后按 `CPodStructDef::layout` 输出 C++17 `static_assert(sizeof(Name) == ... && alignof(Name) == ..., ...)` 与 C11 `_Static_assert(sizeof(Name) == ... && _Alignof(Name) == ..., ...)`，在宿主编译期直接锁定结构体大小与对齐一致。
- **导出原型边界契约注释**：对于含非空/可空指针、对齐切片、`String` UTF-8、`Char` Unicode 校验或 `out_val`/缓冲区状态码返回契约的导出函数，`render_c_header` 在函数原型上方自动生成单行 `/* Contract: ... */` 文档注释。
- **POD `value class` 结构体中的 `Boolean` 字段**：允许 `Copyable` POD 结构体递归包含 `Boolean` 字段（C 侧映射为 `bool` 并按需引入 `<stdbool.h>`），在 `PodStructConstPtr`、`PodStructInOutPtr`、`NullablePodStructPtr` 入口将非零 `i8` 字节规范化为内部 `i1`，在 `inout` 回写、`PodStructOut` 与 `NullablePodStructOut` 返回时零扩展为 `0`/`1`。
- **只读 `Boolean` 序列视图（`List<Boolean>` / `Array<Boolean>`）**：映射为 `(const bool *argN_ptr, size_t argN_len)`，按需引入 `<stdbool.h>` 与 `<stddef.h>`；在零拷贝纯 SSA 循环中逐字节校验取值仅为 `0` 或 `1`（`byte > 1` 触发运行时 `abort()`），避免脏字节造成 LLVM `i1` UB，同时无需堆分配或拷贝。
- **含 `Boolean`（及混合 `Char`）字段的只读 POD 结构体序列视图（`List<S>` / `Array<S>`）**：复用 `pod_struct_c_llvm_type` 按 C 布局加载 `i8` 布尔字节，并在零拷贝纯 SSA 循环中递归校验每个 `Boolean` 字段仅为 `0`/`1`、每个 `Char` 字段为合法 Unicode 标量值。

---

## C ABI v0.5 演进草案（待评审，不改变 v0.4 行为）

以下能力涉及跨边界所有权转移、可变缓冲或重入生命周期协议，需在实现前独立评审确认：

1. **调用方缓冲的 `inout String`**：
   - C 侧签名：`int32_t fn(..., uint8_t *argN_ptr, size_t argN_cap, size_t *argN_len)`（`0=ok`、`1=buffer_too_small`）。
   - 入口校验 `argN_len != NULL`、`*argN_len <= argN_cap`、`(argN_ptr != NULL || *argN_len == 0)` 及初始 UTF-8 合法性；将输入拷贝至入口临时 `StringOwner` 槽位调用内部函数，返回时写回 `*argN_len`，若长度不超过 `argN_cap` 则 `memcpy` 回 `argN_ptr` 并 `drop` 临时所有权。
2. **不透明资源句柄（Opaque Handle）**：
   - 仅限显式导出的非 `Copyable` 堆类型 `T`，头文件发射 `typedef struct Koven_T Koven_T;`；构造/销毁配对输出 `Koven_T *<type>_new(...)` 与 `void <type>_free(Koven_T *handle)`（`NULL` 安全空操作）。
   - 句柄销毁与借用参数（`const Koven_T *` / `Koven_T *`）不得在内部缓存逃逸指针；跨动态库边界统一走分配器配对的 `free` 符号。
3. **只读回调（`fn` + `user_data`）**：
   - 首期仅限同步借用回调（不得在导出函数返回后保留函数指针或 `user_data`），禁止跨越 C 栈帧展开异常。
   - 回调签名按 v0.4 标量/POD/只读视图规则映射，附带 `void *user_data`；参数命名复用 `fresh_c_param_name` 避免遮蔽 `typedef`。
4. **验证门禁**：
   - Linux x86_64 真实 ELF `.so` 端到端链接与 `--version-script` 符号可见性校验（补充 CI 矩阵覆盖）。
