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

## C ABI v0.4 最终契约与能力矩阵（零前端变更）

在 v0.3 标量、`String`、`Char`、可空标量、纯数值 POD `value class` 结构体与只读标量序列视图基础上，v0.4 的最终支持矩阵如下（以下各项均已实现并验证）：

| 形态 | C ABI 签名 / 映射 | 边界校验与 `Boolean` / `Char` 语义 |
|---|---|---|
| 只读 POD 结构体 `S` | `const S *argN` | 非空校验；含 `Char` 递归校验 Unicode 标量值；含 `Boolean` 在入口规范化 `i8 != 0 -> i1` |
| 可变 POD 结构体 `inout S` | `S *argN` | 非空校验 + 入口栈槽隔离借用 + 从左到右回写；含 `Char` 校验 Unicode；含 `Boolean` 入口规范化、回写零扩展为 `0/1` |
| 返回 POD 结构体 `S` | `void fn(..., S *out_val)` | `out_val` 非空校验；含 `Boolean` 出口零扩展为 `0/1` |
| 可空 POD 结构体参数 `S?` | `const S *argN` | `NULL` 表示 `null`；非空时同只读 `S`（`Char` Unicode 校验、`Boolean` 规范化 `i8 != 0 -> i1`） |
| 可空 POD 结构体返回 `S?` | `bool fn(..., S *out_val)` | `out_val` 非空校验；`true` 写入 `*out_val`（含 `Boolean` 零扩展为 `0/1`），`false` 不写入 |
| 只读 `Char` 序列 `List<Char>` / `Array<Char>` | `const uint32_t *argN_ptr, size_t argN_len` | 零拷贝；空指针/长度溢出/4 字节对齐校验 + 纯 SSA 循环校验 Unicode 标量值（拒绝 `> 0x10FFFF` 与 `0xD800..=0xDFFF`） |
| 只读 `Boolean` 序列 `List<Boolean>` / `Array<Boolean>` | `const bool *argN_ptr, size_t argN_len` | 零拷贝；空指针/长度溢出校验 + 纯 SSA 循环严格校验每字节仅为 `0` 或 `1`（`byte > 1` 中止） |
| 只读 POD 序列 `List<S>` / `Array<S>` | `const S *argN_ptr, size_t argN_len` | 零拷贝；空指针/长度溢出/`alignof(S)` 对齐校验；若 `S` 递归含 `Char` 或 `Boolean`，在纯 SSA 循环内按 `pod_struct_c_llvm_type` 严格校验 Unicode 标量值与 `Boolean` 字节 `0/1` |

- **明确排除（v0.4 拒绝导出）**：`MutableList<T>` / `MutableList<S>`、`inout` 或按值传递的 `List`/`Array`、`inout S?`、非 `Copyable` 或含所有权字段（如 `String`）的值类、空结构体、泛型值类与递归值类。
- **单一结构体与序列视图的 `Boolean` 语义差异**：单结构体（`const S*` / `inout S*` / `S?` / `S` 返回）因经由寄存器/栈槽拷贝，入口执行宽容规范化（`i8 != 0 -> i1`）、出口写回 `0/1`；只读序列视图（`List<Boolean>` / `Array<Boolean>` 与含 `Boolean` 字段的 `List<S>` / `Array<S>`）因零拷贝不能原地改写调用方内存，故执行严格 `0/1` 字节校验并在非法字节处调用 `abort()`，避免 LLVM `i1` UB。
- **布局与头文件契约**：
  - `CPodStructDef::layout` 按 C11 / SysV AMD64 / AAPCS64 自然对齐规则递归计算 `(size_bytes, alignment)`（含内部与尾填充）；空视图（`len == 0`）替换为满足 `min_sentinel_alignment()` 的非空哨兵地址。
  - 每个 `typedef struct { ... } Name;` 后输出 C++17 `static_assert` 与 C11 `_Static_assert`（锁定 `sizeof` 与 `alignof`）。
  - 每个含边界契约的导出原型上方输出单行 `/* Contract: ... */` 注释（标注非空/可空、对齐、`UTF-8`、`Unicode`、`bool-normalized` 与 `bool bytes must be 0/1`）。
  - 按需包含 `<stddef.h>` 与 `<stdbool.h>`；参数名生成避开本库全部 `typedef` 名称。

---

## C ABI v0.5 演进（核心已合入 `main`：PR #1034 / `6a1ad38c7`）

1. **调用方缓冲的 `inout String`（已实现，零前端变更）**：
   - C 侧签名：`int32_t fn(..., uint8_t *argN_ptr, size_t argN_cap, size_t *argN_len)`（`0=ok`、`1=buffer_too_small`）。
   - 支持 `Unit` 返回、标量直接返回及 POD 结构体返回（组合标量或 POD 结构体返回时在末尾追加 `T *out_val` / `S *out_val` 并对 `out_val == NULL` 执行运行时中止，返回值保持 `int32_t` 状态码）；组合其他返回形态（如 `String`、可空值）时编译期硬拒绝；支持同一函数中多个 `inout String` 以及与标量 `inout` 混用。
   - 入口校验 `argN_len != NULL`、`*argN_len <= argN_cap`、`(argN_ptr != NULL || *argN_len == 0)`、`*argN_len <= MAX_STRING_BYTE_LENGTH` 及初始 UTF-8 合法性；将输入拷贝至入口临时 `StringOwner` 槽位（空串使用 sentinel，无堆分配）调用内部函数。
   - 返回时按参数从左到右顺序回写所有 `*argN_len`；若新长度 `<= argN_cap` 且非空则 `memcpy` 回 `argN_ptr`，不足时置位 `status = 1`；无论是否溢出均 `drop` 临时 `StringOwner` 所有权。
2. **不透明资源句柄（Opaque Handle，已实现，零前端变更）**：
   - 仅限显式导出函数涉及的非泛型、非 `Copyable`、非 `boxed` 堆 `class` 类型 `T`（SSA 形态 `HeapOwner { boxed: false }`，`class#d<decl>.u<ty>`）；显式拒绝按值消费句柄参数、`Box<T>` / `Rc<T>`（`boxed: true` 或 `SharedOwner`）、泛型 `class` 及与既有导出符号碰撞的 `Koven_T` / `T_free` 名称。
   - 头文件发射 `typedef struct Koven_T Koven_T;` 与 `KOVEN_API void T_free(Koven_T *handle);`（`NULL` 安全空操作，调用 `koven.drop.t<idx>` 释放底层堆对象，并同步写入 ELF `--version-script` 与 Mach-O 导出符号表）。
   - 共享借用参数 `h: T` 映射为 `const Koven_T *argN`（入口非空校验）；独占借用参数 `inout h: T` 映射为 `Koven_T **argN`（入口双重非空校验 `argN != NULL` 与 `*argN != NULL`，通过入口栈槽传入并在返回后回写 `*argN`）；返回拥有所有权的 `T` 映射为 `Koven_T *fn(...)`。
3. **只读回调（`fn` + `user_data`，已实现，零前端变更）**：
   - 首期支持同步借用的 `CallableView` 回调参数（不得在导出函数返回后保留函数指针或 `user_data`，禁止跨越 C 栈帧展开异常），拒绝 `inout` / 独占借用回调、永不返回回调与多返回回调。
   - C 侧映射为 `(R (*argN_fn)(T..., void *user_data), void *argN_data)`（参数名经 `fresh_c_param_name` 避开 `typedef`）；导出包装器入口校验 `argN_fn != NULL`（空指针触发运行时 `abort()`），在栈上构造 `{ c_fn, user_data }` 上下文，通过内部 LLVM trampoline（`koven.c_abi.cb_trampoline.<idx>`）桥接 `CallableView` 描述符 `{ trampoline, ctx_slot }`，并按平台 ABI 标注 `signext`/`zeroext`、对 `Char` 返回值执行 Unicode 标量校验。
   - 回调参数与返回类型当前覆盖 `Unit`、8 种定宽整数、`Boolean`、`Char`、`Float`、`Double`（含按需包含 `<stdbool.h>` 与契约注释 `non-null synchronous borrowed callback`）。
4. **Linux x86_64 ELF CI 门禁（已新增 workflow）**：
   - 新增 `.github/workflows/c-abi-linux-elf.yml`，在 `ubuntu-26.04` 固定工具链容器中运行 `lang-codegen --lib c_abi`、`lang-cli --tests c_library_` 及 `nm -D --defined-only` 动态符号可见性检查。
5. **后续回归矩阵（已补齐）**：
   - 多文件声明式综合项目 `crates/lang-cli/tests/c_library_v05_combined_cli.rs`：联合验证 mixed POD `value class`、不透明句柄、`inout String` + 句柄借用 + 标量 `out_val`、`List<Double>` 视图 + 只读回调（含非规范 `bool` 返回字节 `2` 规范化），由 C11 静态/动态、C++17 动态、Python `ctypes` 调用并校验动态库导出符号白名单无内部泄漏。
   - 组合与边界专项：`crates/lang-cli/tests/c_library_v05_callback_edge_cli.rs`（`Char` 回调返回 Unicode 校验与多回调 `user_data` 隔离）、`crates/lang-cli/tests/c_library_v05_callback_scalars_cli.rs`（窄整数/64 位整数/`Float`/`Double` 回调 `signext`/`zeroext` 端到端验证）、`crates/lang-cli/tests/c_library_v05_multi_handle_cli.rs`（双独立不透明句柄并发借用/独立释放与 `nm` 符号白名单）、`crates/lang-cli/tests/c_library_v05_inout_callback_cli.rs`（`inout String` + 只读回调 + 标量 `out_val`、`(Char) -> Int` 与 `(Boolean) -> Boolean` 回调）、`crates/lang-cli/tests/c_library_v05_inout_handle_pod_cli.rs`（`inout String` + 句柄借用 + 混合 `PodStructOut` 返回与空指针中止探针）、`crates/lang-cli/tests/c_library_v05_colink_cli.rs`（双独立 v0.5 静态库共链无内部符号冲突）、`crates/lang-cli/tests/c_library_v05_concurrency_cli.rs`（4 线程 × 500 次 `pthread` 并发压力测试，覆盖句柄分配/修改/释放、回调 `user_data` 与 `inout String` 无共享可变全局状态）、`crates/lang-cli/tests/c_library_v05_workspace_cli.rs`（workspace 成员声明式 `[c-library]` 导出句柄/回调/`inout String`/`.pc`）、`crates/lang-cli/tests/c_library_v05_alias_utf8_cli.rs`（多别名导出、空 `inout String` 与多字节 UTF-8 往返）、`crates/lang-cli/tests/c_library_v05_cpp_raii_cli.rs`（C++17 `std::unique_ptr` RAII、`std::string` 扩容重试与无捕获 lambda 回调）。
   - 独立负例矩阵 `crates/lang-cli/tests/c_library_v05_negative_cli.rs`（10 项）：每项使用独立最小源码并精确断言 C ABI 拒绝原因（`inout String` 非法返回、泛型 `class` 句柄、`Koven_T`/`T_free` 碰撞、回调 `String`/POD 参数与 `String` 返回值）及前端阶段拒绝（`inout` 回调 `UnsupportedNode`）。
   - 纯 SSA 层直测（`crates/lang-codegen/src/c_abi_v05_tests.rs`）：覆盖 `inout_callback_param_is_rejected_at_ssa_layer`、`exclusive_loan_callback_param_is_rejected` 与 `never_returning_and_multi_return_callbacks_are_rejected_at_ssa_layer`。

---

## C ABI v0.6 演进（进行中，零前端变更）

在保持 v0.1–v0.5 兼容的前提下，v0.6 在 `lang-codegen` 分类、头文件渲染与 LLVM 导出包装器层继续扩展：

1. **`inout String` 组合不透明句柄返回（`Koven_T **out_val`）**：
   - C 侧签名：`int32_t fn(..., uint8_t *argN_ptr, size_t argN_cap, size_t *argN_len, Koven_T **out_val)`（`0=ok`、`1=buffer_too_small`）。
   - 入口校验 `out_val != NULL`；无论返回 `0` 还是 `1`，内部函数返回的拥有所有权句柄均写入 `*out_val` 并交由调用方负责调用 `<T>_free` 释放。
2. **只读回调参数扩展至 `String` 视图、只读标量/POD 切片、可空标量、POD 结构体、可空 POD 结构体与借用不透明句柄**：
   - 回调参数模型 `CCallbackParamKind` 扩展支持 `StringView`（`(const uint8_t *, size_t)`）、`ScalarSliceView(CScalarType)`（`List<T>` / `Array<T>` -> `(const T *, size_t)`）、`PodStructSliceView(usize)`（`List<S>` / `Array<S>` -> `(const S *, size_t)`，按需包含 `<stddef.h>`/`<stdbool.h>`）、`NullableScalar(CScalarType)`（`const T *`，`NULL` 表示 `null`，`Boolean` 按 `0/1` 规范化）、`PodStruct(usize)`（`const S *`）、`NullablePodStruct(usize)`（`const S *`，`NULL` 表示 `null`）与 `OpaqueHandle(usize)`（`const Koven_T *`），显式拒绝回调签名中的按值消费 `String` / 句柄参数。
   - Trampoline（已独立拆分为 `c_library_lowering_cb.rs`）对 `StringView`、`ScalarSliceView` 与 `PodStructSliceView` 解包 `{ ptr, len }` 双槽并按物理 C 参数下标绑定 `signext`/`zeroext` 属性；对可空标量 / 可空 POD 在 `present == true` 分支写入栈槽并执行 `Boolean` `i1 -> i8` 转换，否则传 `NULL`；对含 `Boolean` 字段的 POD 结构体自动在入口栈槽完成 `i1 -> i8`（`0/1`）转换后再传递给 C 回调；对借用不透明句柄解引用 loan 槽位后直接透传 `const Koven_T *`。
   - 头文件 `/* Contract: ... */` 注释对回调参数补齐 `writes non-null out_val`、`bool-normalized` 与 `Unicode` 契约说明。
3. **只读回调支持返回 `String` 缓冲、POD 值类结构体与可空标量/POD**：
   - `String` 返回 C 侧签名：`int32_t (*argN_fn)(..., uint8_t *out_ptr, size_t out_cap, size_t *out_len, void *user_data)`（两阶段协议：先以 `(NULL, 0, &out_len)` 探测长度，返回 `0` 且 `*out_len == 0` 时零分配返回空串；返回 `1` 且 `*out_len > 0` 时按精确长度调用 `malloc` 并二次调用拷贝，校验状态码 `0`、长度一致及 RFC 3629 UTF-8，非法返回触发运行时 `abort()`）。
   - POD 返回 C 侧签名：`void (*argN_fn)(..., S *out_val, void *user_data)`（避免 SysV AMD64 / AAPCS64 按值返回结构体 ABI 差异）。
   - 可空返回 C 侧签名：`bool (*argN_fn)(..., T/S *out_val, void *user_data)`（`true` 表示写入 `*out_val` 并按 `i8 != 0 -> i1` / Unicode 规则规范化或校验）。
   - Trampoline 在入口块预分配栈槽并在 `void *user_data` 前传入 `out_val` / `(out_ptr, out_cap, out_len)`。
4. **v0.6 端到端验证矩阵（20 项）**：
   - 覆盖 `c_library_v06_inout_string_handle_cli`、`c_library_v06_callback_pod_handle_cli`、`c_library_v06_callback_string_cli`、`c_library_v06_callback_string_ret_cli`、`c_library_v06_callback_multi_cli`、`c_library_v06_callback_bool_char_null_ret_cli`、`c_library_v06_callback_pod_bool_char_cli`、`c_library_v06_callback_nullable_cli`、`c_library_v06_callback_pod_ret_cli`、`c_library_v06_callback_nullable_ret_cli`、`c_library_v06_callback_slice_cli`、`c_library_v06_callback_pod_slice_cli`、`c_library_v06_callback_char_cli`、`c_library_v06_mixed_stress_cli`（单导出混合 `inout String` + 句柄 + POD 切片 + 两阶段 `String` 回调 300 轮及 `status == 1` 缓冲不足句柄返回校验）、`c_library_v06_dylib_symbols_cli`（动态库导出符号白名单卫生性）、`c_library_v06_cpp_raii_cli`（C++17 `unique_ptr` RAII + `std::string` 扩容重试 + 无捕获 lambda 多字节 UTF-8 回调）、`c_library_v06_header_c11_cpp17_cli`、`c_library_v06_negative_cli`、`c_library_v06_concurrency_cli`（4 线程 × 500 轮）与 `c_library_v06_combined_cli`（多文件 `[c-library]` + `.pc` + C11/C++17 RAII）。

---

## C ABI v0.7 演进（进行中，零前端变更）

基于已合入 `main` 的 v0.6（PR #1039 / `389a4f91b`），v0.7 在零前端改动的前提下聚焦于符号保护增强、头文件契约消歧、模块拆分收敛与边界/宿主端到端回归：

1. **扩展标准 C 库保留符号黑名单**：
   - 在 `crates/lang-codegen/src/c_abi_symbols.rs` 新增 20 项常见 libc 保留符号校验（含 `popen` 等），并在单元测试中补齐 `main`、`koven_*` 与 POD 字段名非法值校验。
2. **回调参数 `typedef` 防遮蔽修复**：
   - `c_abi_render.rs` 将 `fresh_c_param_name` 调整为 `pub(super)`，`c_abi_callback.rs` 对回调指针中的 `out_ptr`、`out_cap`、`out_len`、`out_val` 与 `user_data` 统一执行防遮蔽重命名，确保存在同名 POD 结构体（如 `out_val`）时生成的头文件在 C11/C++17 `-Wall -Wextra -Werror -Wpedantic` 下零警告通过。
3. **`inout String` + `OpaqueHandleOut` 所有权契约注释显式化**：
   - 当导出函数同时包含 `inout String` 参数并返回拥有所有权的不透明句柄（`Koven_T **out_val`）时，即使状态码返回 `1`（`buffer_too_small`），包装器也已将新分配的句柄写入 `*out_val`；`c_abi_render.rs` 的 `/* Contract: ... */` 注释明确输出 `writes non-null out_val (even on 1=buffer_too_small; caller must release)`，防止调用方在重试分支遗漏 `<T>_free` 导致泄漏。
4. **模块拆分（单文件 `<= 1000` 物理行）**：
   - `crates/lang-codegen/src/c_abi.rs` 拆分出 `c_abi_error.rs`（`CAbiError`）与 `c_abi_plan.rs`（`CLibraryExportPlan`），`c_abi.rs` 收敛至 636 行。
   - `crates/lang-codegen/src/llvm/adapter/c_library_lowering.rs` 拆分出 `c_library_lowering_sig.rs`（导出包装器签名声明），主文件收敛至 782 行。
5. **v0.7 端到端与 CLI 回归矩阵（40 项）**：
   - 覆盖头文件保护宏与 `.pc` 路径转义（空格、逗号、`#`、`$`）、shared `-Xlinker -rpath`、CLI 参数与 `=` 形式校验、漏传 `--lib-kind` 与保留符号前置拒绝、嵌套相对 `--out-dir` 创建、目标路径为目录（头文件与库产物）拒绝及已有产物保留、原子覆盖与并发 `flock`、全局 `--message-format=json`、workspace 成员 `[c-library]` 默认值与 CLI 覆盖、`--source-root` 逻辑包路径校验、C++17 关键字与 `<stdint.h>` 宏拒绝、回调 `out_val` 同名 POD 防遮蔽、混合句柄与回调动态库 `nm -gU` 导出白名单、C++17 `inout String` + `std::unique_ptr` RAII 重试、C11 多字节 UTF-8 `String` 回调两阶段重试、`c_library_v07_inout_string_contract_and_empty_cli`（空串 `NULL+0` 与 `buffer_too_small` 所有权契约断言）、`c_library_v07_callback_nullable_string_ret_cli`、`c_library_v07_callback_nullable_string_cpp17_cli`、`c_library_v07_nullable_string_ret_cli`、`c_library_v07_nullable_string_concurrency_cli`（4 线程 × 500 轮并发压力测试）、`c_library_v07_nullable_string_shared_cli`（`.dylib` `nm -gU` 白名单、`inout String -> String?` `0/1/2/3` 状态码端到端验证及 `inout String -> String` 导出放行）、`c_library_v07_inout_nullable_string_cpp17_cli`（C++17 `std::string` 重试与空串 `NULL+0`）、`c_library_v07_inout_string_nullable_scalar_pod_cli`（`inout String -> Int?`/`Boolean?`/`POD?` `0/1/2/3` 位掩码端到端验证）、`c_library_v07_inout_string_string_ret_cli`（`inout String -> String` 4 种缓冲容量组合）、`c_library_v07_inout_nullable_abort_cli`（`NULL out_val`/`out_len`/`arg0_len` 与 `*arg0_len > arg0_cap` 运行时中止探针）、`c_library_v07_inout_string_multi_and_pod_cli`（多 `inout String` 部分溢出与左到右回写）、`c_library_v07_inout_string_without_mutation_cli`（函数体不分配时 `malloc` 声明回归）、`c_library_v07_inout_string_all_returns_cpp17_cli`（C++17 全单返回值形态矩阵 + `nm -gU` 导出白名单）、`c_library_v07_inout_string_callback_nullable_cli`（`inout String` + 可空 `String` 回调 + 可空 `String` 返回闭环）、`c_library_v07_inout_string_all_concurrency_cli`（4 线程 × 500 轮 `inout String` 并发压力测试）、`c_library_v07_nullable_handle_cli`（`T?` C11 静态/动态/`nm -gU`/`inout String -> T?` `0/1/2/3` 与 `NULL out_val` 中止探针）、`c_library_v07_nullable_handle_cpp17_cli`（C++17 `std::unique_ptr` RAII 与 `std::vector` 缓冲重试）、`c_library_v07_callback_nullable_handle_cli`（回调接收 `const Koven_T *` 可空句柄）与 `c_library_v07_nullable_handle_concurrency_cli`（4 线程 × 500 轮 `T?` 并发压力测试）。
6. **可空字符串 `String?` 与 `inout String` 全单返回值组合（`0/1/2/3` 位掩码）**：
   - 复用 Koven SSA 既有 `InlineNullable { inner: StringOwner, niche: true }` 数据指针 niche 布局（与 `StringOwner` 同构，零额外字段）。
   - **导出函数返回 `String?`**（`CResultPlan::NullableStringBuffer`）：C 侧保持 `(uint8_t *out_ptr, size_t out_cap, size_t *out_len)` 并返回 `int32_t`（`0=ok`、`1=buffer_too_small`、`2=null`；返回 `2` 时不修改 `*out_len` 且无需 `drop`）。
   - **`inout String` 支持全部单返回值形态**：`Unit`、标量、POD 结构体、不透明句柄、`String`、`String?`、`T?`、`S?`。非空 `String` 组合返回 `0=ok/1=buffer_too_small`（`inout` 与返回值任一不足即返回 `1`，两者长度均准确写回）；可空返回（`String?`/`T?`/`S?`）统一使用 `int32_t` 位掩码状态码（bit 0 表示任意 `inout String` 或返回值缓冲不足，bit 1 表示返回值为 `null`：`0=ok`、`1=buffer_too_small`、`2=null`、`3=buffer_too_small+null`）；无论返回 `0/1/2/3` 均先回写（容量足够时）并释放全部 `inout String`；`String?` 返回 `2/3` 时不修改 `*out_len`；`T?`/`S?` 在 `0/1` 时写入非空 `*out_val`，在 `2/3` 时保持 `*out_val` 不变。
   - **只读回调返回 `String?`**：沿用两阶段 UTF-8 输出缓冲协议（`0=ok`、`1=buffer_too_small`、`2=null`）；stage-1 返回 `2` 时立即返回空指针 niche `null`（跳过长度校验与堆分配），非法状态码（如 `3`）触发运行时中止。
7. **可空不透明句柄 `T?`（参数、返回值与只读回调）**：
   - 同时匹配 Koven SSA 真实发射的 `SsaTypeKind::NullableHandle { inner }` 与 `InlineNullable { inner, niche: true }`（要求 `inner` 为 `HeapOwner { boxed: false }`，继续拒绝 `Box<T>?`/`Rc<T>?` 与按值消费）。
   - **共享借用参数 `h: T?`**（`CParamPassing::NullableOpaqueHandlePtr`）：映射为 `const Koven_T *argN`（允许 `NULL` 表示 `null`）。
   - **返回值 `T?`**（`CResultPlan::NullableOpaqueHandleOut`）：单独导出时映射为 `Koven_T *fn(...)`（`NULL` 表示 `null`，非空由调用方调用 `<T>_free` 释放）；与 `inout String` 组合时追加 `Koven_T **out_val` 并沿用统一 `0/1/2/3` 位掩码（`0/1` 写入非空拥有所有权句柄且即使 `1=buffer_too_small` 也必须释放；`2/3` 保持 `*out_val` 不变）。
   - **只读回调参数 `T?`**（`CCallbackParamKind::NullableOpaqueHandle`）：映射为 `const Koven_T *`（`NULL` 表示 `null`），拒绝按值消费。

---

## C ABI v0.8 演进（进行中，零前端变更）

基于已合入 `main` 的 v0.7（PR #1042 / `08b7565c0`），v0.8 补齐 `String?` 在 C ABI 边界上最后的缺失形态——**可空字符串视图参数**（导出函数与只读回调）：

1. **导出函数 `String?` 只读视图参数（`CParamPassing::NullableStringView`）**：
   - C 侧签名：`const uint8_t *argN_ptr, size_t argN_len, bool argN_present`（因非空 `String` 已允许 `NULL+0` 表示空串 `""`，故通过显式 `bool argN_present` 区分 `null` 与 `""`；`argN_present` 标注平台 `zeroext`）。
   - `argN_present == false`：表示 `null`，忽略 `argN_ptr` 与 `argN_len`，不做 UTF-8 或空指针校验，直接向内部槽位写入零初始化的 `StringOwner` niche `null`。
   - `argN_present == true`：完全复用 `lower_string_view_param` 校验契约（允许 `NULL+0` 表示 `""`、长度上限校验、UTF-8 合法性校验、空串使用非空 sentinel）。
   - 明确拒绝 `inout String?` 导出参数。
   - `CLibraryExportPlan::uses_stddef`、`uses_bool`、`needs_runtime_abort`、`needs_empty_string_sentinel` 均已纳入 `has_nullable_string_view()`。
2. **只读回调 `String?` 参数（`CCallbackParamKind::NullableStringView`）**：
   - C 侧签名：`const uint8_t *, size_t, bool`（`argN nullable UTF-8 view (present=false => null)`）。
   - Trampoline 从 `InlineNullable { inner: StringOwner, niche: true }` 借用槽位加载 `{ data_ptr, len, cap }`，以 `data_ptr != NULL` 生成 `present`（附 `zeroext`）传给 C 回调。
   - 明确拒绝按值消费的 `String?` 回调参数。
3. **v0.8 单测与 CLI 端到端测试（3 项）**：
   - `crates/lang-codegen/src/c_abi_v08_tests.rs`（导出/回调分类、头文件契约、`inout String?` 与按值 `String?` 回调拒绝）。
   - `c_library_v08_nullable_string_param_cli`（C11 静态/动态/`nm -gU`/`present=false` 忽略非法指针、`NULL+0+true`、多字节 UTF-8、`inout String` + `String?` 参数 + `String?` 返回 `0/1/2/3` 及 `NULL+非零长度`/非法 UTF-8 运行时中止探针）。
   - `c_library_v08_callback_nullable_string_param_cli`（C11 与 C++17 `std::optional<std::string_view>` 回调接收 `String?`）。
   - `c_library_v08_nullable_string_concurrency_cli`（4 线程 × 500 轮 `pthread` 并发压测，覆盖 `String?` 参数、`inout String`、`String?` 返回与 `String?` 回调）。
4. **可空只读切片视图参数 `List<T>?` / `Array<T>?` 与 `List<S>?` / `Array<S>?`（`NullableScalarSliceView` / `NullablePodStructSliceView`）**：
   - 复用 Koven SSA 既有 `InlineNullable { inner: SequentialContainer, niche: true }`（与 `SequentialContainer` 同构 `{ ptr, size_t }`，以 `ptr == NULL` 作为空 niche）。
   - **导出函数参数**：C 侧映射为 `const T *argN_ptr, size_t argN_len, bool argN_present` 或 `const S *argN_ptr, size_t argN_len, bool argN_present`（`argN_present` 标注平台 `zeroext`）。`present == false` 时忽略 `ptr`/`len` 并写入零初始化 `null`；`present == true` 时复用 `lower_slice_view_param`（允许 `NULL+0` 表示空序列，保留对齐、`bool` 字节 `0/1` 与 `Char` Unicode 代理项校验）。明确拒绝 `inout` 可空切片参数。
   - **只读回调参数**：映射为 `const T *, size_t, bool` 或 `const S *, size_t, bool`；trampoline 从借用槽位提取 `(ptr, len)` 并以 `ptr != NULL` 生成 `present`（附 `zeroext`）。明确拒绝按值消费的可空切片回调参数。
   - `CLibraryExportPlan::has_nullable_scalar_slice_view()`、`has_nullable_pod_slice_view()` 已纳入 `uses_stddef`、`uses_bool`、`needs_runtime_abort`、`needs_empty_string_sentinel`、`min_sentinel_alignment` 与 `has_char_input`。
5. **v0.8 补充单测与交叉矩阵 CLI 测试（4 项）**：
   - `crates/lang-codegen/src/c_abi_v08_tests.rs` 扩展至 4 项单测，覆盖可空标量/POD 切片导出与回调、`inout`/按值拒绝及头文件契约。
   - `c_library_v08_nullable_slice_cli`（C11 静态/动态/`nm -gU` 覆盖 `List<Int>?`、`Array<Double>?`、`List<Boolean>?`、`List<Char>?`、`List<Point>?`、`present=false` 忽略非法 ptr/len、`NULL+0+true` 与非法 bool/对齐/Unicode 代理项/非零 NULL 中止探针）。
   - `c_library_v08_callback_nullable_slice_cli`（C11 与 C++17 回调接收 `List<Int>?` 与 `List<Point>?`）。
   - `c_library_v08_callback_opt_str_to_opt_str_cli`（`(String?) -> String?` 回调往返、`0/1/2` 状态码、UTF-8 与非法 UTF-8 中止）。
   - `c_library_v08_opt_str_multi_and_pod_cli`（多 `String?` 参数混用 `inout String`、`PodStructOut` 与 `OpaqueHandleOut`）。
6. **可空切片契约注释补齐与压力/边界矩阵（新增 4 项 CLI 测试 + 1 项单测）**：
   - `c_abi_render.rs` 补齐 `NullableScalarSliceView`（`Char` Unicode / `Bool` `0/1` 字节约束）与 `NullablePodStructSliceView`（嵌套 `Char`/`Bool` 字段组合）的头文件契约注释。
   - `crates/lang-codegen/src/c_abi_v08_tests.rs` 扩展至 5 项单测，断言上述契约注释与 `has_char_input()`。
   - `c_library_v08_nullable_slice_concurrency_cli`（4 线程 × 500 轮 `pthread` 压测，混用 `List<Int>?`、`List<Point>?`、`String?`、`inout String` 与 `List<Int>?` 回调）。
   - `c_library_v08_nullable_slice_inout_matrix_cli`（多可空切片 + `String?` 混用 `inout String`、`PodStructOut`、`NullableStringBuffer` `0/1/2/3` 状态位掩码与 `nm -gU` 导出白名单）。
   - `c_library_v08_nullable_slice_abort_edges_cli`（CLI 拒绝 `inout String?` / `inout List<Int>?` / `inout List<P>?`，以及 `0x110000` / `0xDC00` / `bool 0xff` / `Pair` 未对齐中止探针）。
   - `c_library_v08_nullable_pod_bool_char_slice_cli`（C11 与 C++17 下 `List<FlagChar>?` 嵌套 `Boolean`+`Char` 字段校验及非法字段中止探针）。
7. **跨目标头文件/符号脚本、回调诊断同步与 Python `ctypes` / 综合 C++17 集成（新增 2 项 CLI 测试 + 1 项单测）**：
   - 更新 `c_abi_callback.rs` 回调参数不支持时的错误提示，完整列出可空 `String` 视图、可空标量/POD 切片与可空借用不透明句柄。
   - `crates/lang-codegen/src/c_abi_v08_tests.rs` 扩展至 6 项单测，覆盖 `X86_64LinuxGnu`（ELF version script）与 `Aarch64AppleDarwin`（Mach-O exported symbols list）下综合 v0.8 计划的头文件与符号白名单渲染。
   - `c_library_v08_python_ctypes_cli`：通过 Python 3 `ctypes` 调用 `.dylib`，覆盖 `NullableStringView`、`NullableScalarSliceView`、`NullablePodStructSliceView`、`CFUNCTYPE` 回调及 `inout String` + `String?` 返回（`0/2` 状态码）。
   - `c_library_v08_combined_header_cpp17_cli`：单个共享库同时导出全部 v0.8 可空视图、`--emit-pkg-config` `.pc`、`nm -gU` 白名单，以及 C11 / C++17 `-Wall -Wextra -Werror -Wpedantic`（含 `std::unique_ptr` RAII、`std::optional<std::string_view>` 与 `std::vector`）。

---

## C ABI v0.9 演进（进行中，零前端变更）

基于 `feature/c-abi-v08`（`eb667c1c3`）堆叠推进，v0.9 优先完成结构拆分、去重收敛与回调可空切片契约注释增强，并明确记录当前前端/SSA 限制边界：

1. **模块拆分（单文件 `<= 1000` 物理行）**：
   - 将 `c_abi_classify.rs` 的返回值分类与非 niche 可空辅助函数拆分为 `crates/lang-codegen/src/c_abi_classify_ret.rs`（163 行），主文件收敛至 **837 行**（由 986 行下降）。
   - 将 `c_library_lowering.rs` 的导出返回值分发拆分为 `crates/lang-codegen/src/llvm/adapter/c_library_lowering_ret.rs`（344 行，含后续迁入的 `lower_string_buffer_return` 与 `lower_nullable_return`），主文件收敛至 **798 行**（由 925 行下降）。
   - 将 `c_library_lowering_helpers.rs` 的 `inout String` 参数准备与回写逻辑拆分为 `crates/lang-codegen/src/llvm/adapter/c_library_lowering_inout_str.rs`（220 行），并将字符串缓冲/可空返回辅助函数迁入 `c_library_lowering_ret.rs`，`c_library_lowering_helpers.rs` 收敛至 **533 行**（由 900 行下降）。
   - 将 `c_library_lowering_cb.rs` 的回调两阶段字符串返回 `lower_cb_string_return` 拆分为 `crates/lang-codegen/src/llvm/adapter/c_library_lowering_cb_str.rs`（229 行），`c_library_lowering_cb.rs` 收敛至 **642 行**（由 854 行下降）。
2. **去重收敛与回调可空切片契约注释补齐**：
   - 在 `c_abi_classify.rs` 中抽离 `finalize_export_plan`，消除 `plan_c_library_exports_by_id_with_meta` 与 `plan_c_library_exports` 之间重复的 POD / 句柄符号碰撞校验逻辑。
   - 在 `c_abi_render.rs` 中抽离 `pod_slice_constraint_suffix`，复用 POD 切片约束后缀，并在回调参数 `CCallbackParamKind::NullableScalarSliceView` / `NullablePodStructSliceView` 的 `/* Contract: ... */` 注释中补齐 `Unicode`、`bool bytes must be 0/1` 与 POD 类型名。
   - 新增 `crates/lang-codegen/src/c_abi_v09_tests.rs`（2 项单测），覆盖上述回调契约注释及 `finalize_export_plan` POD/导出名碰撞检测；`lang-codegen --lib c_abi` 增至 **67 项全通过**。
   - 拆分 `crates/lang-codegen/src/c_abi_tests.rs`（954 行 → 510 行），将目标三元组、12 标量对称性、条件 `<stdbool.h>` 与 `StringView` 单测拆至 `crates/lang-codegen/src/c_abi_tests_extra.rs`（449 行）。
   - 拆分 `crates/lang-codegen/src/c_abi_v04_tests.rs`（854 行 → 487 行），将 `Char`/`Bool` POD 字段、跨目标头文件与混合切片单测拆至 `crates/lang-codegen/src/c_abi_v04_tests_extra.rs`（372 行）。
   - 新增 `crates/lang-cli/tests/c_library_v09_contract_cli.rs`（1 项端到端测试），在 C11 `-Wall -Wextra -Werror -Wpedantic` 下验证生成头文件中的可空切片回调契约注释（`Unicode`、`bool bytes must be 0/1` 与 `FlagChar`）及共享库往返；同时回归通过 `c_library_v08_callback_nullable_slice_cli` 与 `c_library_v08_combined_header_cpp17_cli`。
3. **SSA 边界确认**：
   - `CallableView` 在 SSA verifier 中被显式禁止作为 `InlineNullable` 内部类型（`CallableViewSlotKind::NullableInner`），因此可空回调参数（`((...) -> ...)?`）在零前端/零 verifier 变更约束下不纳入 v0.9。

---

## C ABI v1.0 演进（进行中，零前端变更）

基于 `feature/c-abi-v09`（`16c4ae596`）继续推进，v1.0 聚焦测试有效性加固、公共测试 helper 去重、`c_abi_classify.rs` 瘦身与 Linux ELF CI 门禁修复：

1. **补齐 PR #1049 审阅的 3 项 P2 测试有效性修复（`0ebf3791c`）**：
   - 补回此前未随 #1049 squash-merge 合入 `main` 的 `7e54bd2d8`：运行时中止断言校验 `SIGABRT` 与精确 `AbortMessage::Text` `stderr`（同步修复 `bad_utf8_cb` 未遵守两阶段 `cap=0` 探测协议导致的假阳性）；未对齐指针探测改为 `_Alignas(T)` 基址加确定偏移；跨 ELF/Mach-O 使用 `BTreeSet` 精确比对完整导出符号白名单。
2. **抽取共享测试辅助模块并全面收敛符号白名单检查（`0d9353599`、`4b5ba2378`、`e5c22b90d`）**：
   - 新增 `crates/lang-cli/tests/support/c_library.rs`（`exported_global_symbols` + `assert_aborted_with`），覆盖 ELF/Mach-O 跨平台导出集合精确比对。
   - 先后将 `c_library_cli.rs` 与 7 个 `c_library_v08_*.rs`（`0d9353599`，净减 247 行）、`c_library_v06_dylib_symbols_cli.rs` 与 `c_library_v05_multi_handle_cli.rs` / `c_library_v05_combined_cli.rs`（`4b5ba2378`，同步消除后两者 `if let Ok(nm_out)` 静默跳过，净减 80 行），以及 `c_library_project_cli.rs` / `c_library_multi_project_cli.rs`（`e5c22b90d`，补齐 Linux ELF 兼容，净减 55 行）切换复用。
3. **Linux ELF CI 门禁修复（`098456311`）**：
   - 同步 `.github/workflows/c-abi-linux-elf.yml` 修复（枚举 `--test c_library_*` 并断言每个目标均执行非零测试，消除此前 `--tests c_library_` 误按函数名过滤导致 13 个 v0.8 目标 `running 0 tests` 的问题）。
4. **模块拆分（`bf7fe8a5c`）**：
   - 将 `c_abi_classify.rs` 中的可空与非空切片参数分类逻辑统一抽离至 `crates/lang-codegen/src/c_abi_classify_slice.rs`（151 行），`c_abi_classify.rs` 收敛至 **698 行**（由 837 行下降）。
5. **支持 `inout T?` 与 `inout S?` 可空标量/POD 结构体参数（零前端变更）**：
   - C 侧签名：`T *argN_val, bool *argN_present` / `S *argN_val, bool *argN_present`（`NullableScalarInOutPtr` / `NullablePodStructInOutPtr`）。
   - 入口校验 `val` 与 `present` 均非空；`present == false` 时不解引用 `val` 直接写入零初始化 `null`；`present == true` 时读取并按需执行 `Boolean` `i8 != 0 -> i1` 规范化或 `Char` Unicode 校验（含嵌套 POD 字段）。
   - 返回时按左到右顺序写回 `0/1` 至 `*present`，仅当输出 `present == true` 时写入 `*val`（为 `false` 时保持 `*val` 不变）。
   - 新增 `crates/lang-codegen/src/llvm/adapter/c_library_lowering_inout_opt.rs` 与端到端测试 `crates/lang-cli/tests/c_library_v10_inout_nullable_cli.rs`（覆盖 C11/C++17 `-Wall -Wextra -Werror -Wpedantic`、`Boolean`/`Char`/`Point?`/`FlagChar?`、5 项 `SIGABRT` 中止探针与共享库导出白名单），并更新既有 `c_abi_v03_tests` / `c_abi_v04_tests` / `c_library_v04_nullable_pod_cli` 断言。
6. **支持 `inout h: T?` 可空不透明句柄参数（零前端变更）**：
   - C 侧签名：`Koven_T **argN`（`NullableOpaqueHandleInOutPtr`，复用 `MutableHandlePtr` 槽位；外层 `argN == NULL` 运行时中止，`*argN == NULL` 表示输入或输出为 `null`）。
   - 新增端到端测试 `crates/lang-cli/tests/c_library_v10_inout_nullable_handle_cli.rs`，覆盖 `NULL -> NULL`、`NULL -> live`、`live -> live`、`live -> NULL`、外层 `NULL` `SIGABRT` 探针、C11/C++17 `-Wall -Wextra -Werror -Wpedantic` 与共享库精确导出白名单。

---

## 导出线收尾矩阵与验收口径（v1.0 Freeze）

按 2027-01-02 交接路线，第一代 **C ABI 库导出线**在此冻结能力矩阵并完成收尾准备，不再继续扩展非核心导出类型；后续工作转向独立推进线 **Koven 主动调用 C（导入）**（I0/FF0 合同复审与 I1 私有标量后端原型）。

### 最终支持 / 拒绝矩阵

| 类别 | 已支持（v0.1–v1.0） | 明确排除（不在首代导出合同内） |
| --- | --- | --- |
| 构建与产物 | 单文件 / Project / Workspace 显式白名单导出、`.a` / `.dylib` / `.so`、C11/C++17 头文件、`pkg-config`、ELF `--version-script`、Mach-O `-exported_symbols_list`、无合成 `main` DWARF、原子提交/回滚 | Windows/MSVC、Linux ARM64、macOS Intel、版本化 SONAME 分发门（E-07 独立后续） |
| 标量与可空标量 | 8 种定宽有符号/无符号整数、`Boolean`、`Char`、`Float`、`Double`、`Unit`；值参、`inout T`、`T?`、`inout T?`、直接返回、`T?` 返回、平台 `signext`/`zeroext` | 可变参数（variadics）、未列入标量 |
| `String` | 只读 UTF-8 视图（`NULL+0` 允许）、`String?` 视图参数（显式 `present` 区分 `null` 与 `""`）、固定缓冲输出（`0/1`）、`String?` 输出（`0/1/2`）、调用方缓冲 `inout String`（支持全部单返回值及 `0/1/2/3` 位掩码） | `inout String?`、隐式 NUL 结尾转换 |
| POD `value class` | 非空/非泛型 `Copyable` 结构体（含递归数值/`Boolean`/`Char` 字段）、`const S*`、`inout S*`、`S?`、`inout S?`、出参返回 `S`/`S?`、`_Static_assert`/`static_assert` 布局锁定 | 非 `Copyable`/含所有权字段值类、空结构体、泛型/递归值类 |
| 只读序列视图 | 固定元素标量/POD 的 `List`/`Array` 与 `List?`/`Array?` 只读视图（对齐、`bool 0/1` 与 `Char` Unicode 校验） | `MutableList`、`inout` 切片、拥有容器返回 |
| 不透明句柄 | 非泛型非 `boxed` 堆 `class`：`const Koven_T*`、`const Koven_T*`（nullable）、`Koven_T**`（`inout h: T`）、`Koven_T**`（`inout h: T?`，`*arg` 可为 `NULL`）、拥有返回 `Koven_T*` / nullable 与专属 `<T>_free`（`NULL` 安全） | 按值消费句柄参数、`Box<T>`/`Rc<T>`、泛型句柄 |
| 只读同步回调 | `(fn, user_data)` 非空同步借用回调，覆盖已支持标量/`String`/`String?`/切片/可空切片/POD/可空句柄参数及 `Unit`/标量/POD/`String`/`String?`/可空标量与 POD 返回 | 可空 callable `((...) -> ...)?`（SSA verifier 禁止）、`inout` 回调、异步/留存回调、捕获对象跨 ABI、跨 C 栈帧异常展开 |

### 方向声明：`ReverseImport` 不是用户语言 C 导入

- `crates/lang-codegen/src/c_abi.rs` 中的 `CCallSitePlan` / `CCallDirection::ReverseImport` 仅用于导出分类器与反向 C 夹具的对称性校验，**不代表 Koven 用户源码已支持调用外部 C 函数**。
- `docs/roadmap/v1.json` 中 `X10` 仍保持 `priority=v2 / status=deferred`，`extern` / `RawPtr` / `unsafe` 尚未对普通源码启用。

### 收尾门禁核销状态（E-01–E-06）

- **E-01（ELF 专项 CI 过滤修复）**：已修复 `.github/workflows/c-abi-linux-elf.yml` 为逐个枚举 `--test c_library_*` 并断言每个目标执行非零测试（`v09: 05e839270`、`v10: 098456311`），待推送分支取得真实 Linux CI 回执。
- **E-02（#1050 拆分收尾）**：代码拆分已核对无 P0/P1，待 `v09` 推送后的新 head CI 回执。
- **E-03（#1049 3 项 P2 测试有效性）**：已在 `v10`（`0ebf3791c`、`0d9353599`、`4b5ba2378`、`e5c22b90d`）全部补齐并统一复用 `crates/lang-cli/tests/support/c_library.rs`。
- **E-04（专项 CI 触发路径）**：已补齐 `.github/workflows/c-abi-linux-elf.yml` 全部直接依赖触发路径（`module_lowering.rs`、`llvm/runtime.rs`、`native/c_library.rs`、`ssa/unit_lower/c_library.rs`、`unit_build/c_library.rs`、`tests/support/c_library.rs`）。
- **E-05（内存安全定向验收）**：已在 macOS arm64 实测通过 C11 `-fsanitize=address,undefined` 宿主探针（`macos_asan_ubsan_host ok`），并同步加入 Linux ELF 工作流；**覆盖边界说明**：ASan/UBSan 仅插桩 C/C++ 宿主与 `malloc`/`free` 拦截器，Koven 生成的 LLVM IR 本身未开启 ASan/UBSan 插桩。
- **E-06（ADR-0052 状态）**：本文档保持 `proposed`，待推送并取得 Linux/macOS CI 回执及用户明确批准接受范围后转为 `accepted`。
