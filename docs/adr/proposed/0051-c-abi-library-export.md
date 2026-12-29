# ADR-0051：Koven 静态库、动态库导出与双向 C ABI（v0.1）

> **性质**：架构决策记录 · **状态**：proposed · **读取时机**：设计、实现或扩展 Koven 静态库（`.a`）、动态库（`.dylib`/`.so`）导出、公开 C 头文件生成与双向 C ABI 边界时 · **唯一真源**：本 ADR 的 v0.1 C ABI 最小合同、符号白名单规则与原子产物提交契约

## 状态

proposed

## 接受依据

不适用（`proposed`）。本 ADR 基于独立提案与 `main@69654e12d`（相对复核基线 `127ac7f78` 在 11 个关键基线文件上为 0 diff）起草并完成隔离分支 `feature/c-abi-library-export` 原型实现与 macOS arm64 端到端验证，须经用户明确确认后转为 `accepted`。

## 背景

Koven 现有原生构建链以可执行文件（隐式/显式进程入口 `main`）为默认目标：对象发射与 DWARF 调试计划依赖单一入口函数，链接器封装只输出可执行产物，且尚无稳定的跨语言 C ABI 边界。

与此同时，Koven 的 V1 Refine/SSA 主路径收敛与 V2 所有权内核接管（[ADR-0050](0050-lang-frontend-kernel-production-takeover.md)）正在独立推进。为了在不干扰主路径的前提下支持将 Koven 算法与核心逻辑以 `.a`/`.dylib`/`.so` 形式提供给 C/C++ 及外部宿主调用，需要一套最小、明确、可验证且与内部 `KovenNative` 调用约定严格解耦的 C ABI v0.1 合同。

## 决策

### 1. 冻结的 v0.1 最小合同

- **目标平台**：`x86_64-unknown-linux-gnu`（ELF / SysV AMD64）与 `aarch64-apple-darwin`（Mach-O / AAPCS64 Darwin）。
- **允许的参数类型**：定宽有符号/无符号整数 `Byte`（`int8_t`）、`UByte`（`uint8_t`）、`Short`（`int16_t`）、`UShort`（`uint16_t`）、`Int`（`int32_t`）、`UInt`（`uint32_t`）、`Long`（`int64_t`）、`ULong`（`uint64_t`）。
- **允许的返回类型**：上述定宽整数，以及 `Unit`（映射为 C `void`）。
- **允许的函数形态**：显式白名单中的顶层单态函数，固定参数个数，无可变参数。
- **默认借用参数桥接**：Koven 常规顶层函数参数默认为只读共享借用（`ParameterMode::Borrow` / `LoanKind::Shared`）。在定宽标量参数上，C ABI 导出层按值接收 C 整数，wrapper 在入口块分配局部栈槽（`alloca` + `store`）后传给内部 `KovenNative` 函数；独占可变借用（`inout` / `LoanKind::Exclusive`）与裸 `Place` 参数继续在编译期硬拒绝。
- **明确排除（Non-Goals for v0.1）**：内部 `String`、资源对象、闭包、聚合按值传参/返回、借用/carrier 返回、多返回值、裸指针/句柄生命周期协议、用户级 `extern` 导入语法、回调函数与跨 C 栈帧异常展开。

### 2. 分层 C ABI 模型与对称验证

- 在 `crates/lang-codegen/src/c_abi.rs` 建立与 LLVM 对象解耦的纯分类模型（`AbiFamily`、`CTarget`、`CScalarType`、`CArgExtension`、`CFnAbiPlan`、`CCallSitePlan`、`CLibraryExportPlan`），导出包装与反向 C 导入夹具共用同一套分类规则，窄整数（`<32` 位）显式标注 `signext` / `zeroext`。
- 内部 `KovenNative` 实现保持内部链接（`Linkage::Internal`），仅导出包装函数使用 `Linkage::External` 和逐字 C 符号名，杜绝自动改名兜底，并保证两个独立 Koven `.a` 静态库共链时不会因同名内部辅助函数发生符号冲突。

### 3. 符号白名单与硬拒绝规则

编译期硬拒绝以下情形：
1. 空导出白名单；
2. 重复的公开 C 导出符号名；
3. 与进程入口 `main` 冲突；
4. 与 Koven 运行时（`koven_*` / `__koven_*`）、生成头文件宏（`KOVEN_API` 与防碰撞头文件保护宏 `KOVEN_<LIB>_<FNV1A64>_H`）、`<stdint.h>`/`<stddef.h>` 类型别名及标准宏（含 `intmax_t`/`uintmax_t`/`int_least*_t`/`int_fast*_t` 与 `INT*_MIN`/`INT*_MAX`/`UINT*_MAX`/`INT*_C`/`UINT*_C`/`SIZE_MAX`/`PTRDIFF_*`/`NULL` 等）或保留 libc/外部符号冲突；
5. 非法 C11 标识符或 C11/C++17 关键字（含 C++ 替代运算符）；
6. 超出 v0.1 合同的参数或返回类型。

### 4. 独立库调试单元与原子产物提交

- 库模式通过 `DebugPlan::build_for_library` 以首个导出函数为 CU 根生成 DWARF 调试信息，不依赖也不伪造 `main`，不关闭调试输出。
- `crates/lang-cli/src/linker/c_library.rs` 的 `package_c_library` 将 `.h` 与 `.a`/`.dylib`/`.so` 生成在临时 staging 目录，并将链接器导出控制文件（Linux ELF `exports.map` / macOS Mach-O `exports.lst`，均通过 `-Xlinker` 传递以兼容含逗号路径）隔离在独立子目录 `control/` 下，彻底避免自定义 `--header-name exports.lst`/`exports.map` 被覆盖；提交阶段通过 Unix 目录 `flock` 对同一 `output_dir` 串行提交（零额外锁文件），先校验目标头文件与库产物路径均非目录并备份已有头文件，若第二次库文件 `rename` 失败则自动回滚恢复旧头文件（或清理新写入的头文件），保证同名库并发构建不交错且任意失败下目标目录配套头文件与库产物保持一致。

### 5. CLI 参数合同

单文件与多文件项目库构建均复用 `kovenc build`，在出现任意库构建专用选项（`--lib-kind`、`--lib-name`、`--export`、`--header-name`、`--out-dir`，含 `=` 形式）时分派到独立库编排路径（漏传 `--lib-kind` 时直接报 `missing --lib-kind` 而非可执行用法错误，原有可执行 `build`/`run` 零改动）：

```text
kovenc build <source.ko> [--source-root <dir>] --lib-kind <static|shared> \
  --lib-name <name> --export <fn[:c_name]>... [--header-name <name.h>] --out-dir <dir>

kovenc build --project <project.toml> --lib-kind <static|shared> \
  --lib-name <name> --export <qualified-name[:c_name]>... [--header-name <name.h>] --out-dir <dir>

kovenc build --workspace <project.toml> --member <name> --lib-kind <static|shared> \
  --lib-name <name> --export <qualified-name[:c_name]>... [--header-name <name.h>] --out-dir <dir>
```

补充约束：
- 所有长选项均支持 `--flag <value>` 与 `--flag=<value>` 两种传参形式（含 `--project=`、`--workspace=`、`--member=`、`--source-root=`、`--lib-kind=`、`--lib-name=`、`--header-name=`、`--out-dir=`、`--export=`），空位置源码路径与空值（含空格分隔的 `--project ""` / `--workspace ""` / `--member ""` / `--source-root ""` / `--out-dir ""` / `-o ""`）及混用重复参数均在 CLI 解析阶段立即拒绝。
- `--lib-name` 须以 ASCII 字母、数字或 `_` 开头，其余字符仅允许 ASCII 字母、数字、`_`、`-`（禁止以 `-` 开头以免注入链接器参数；生成头文件保护宏 `KOVEN_<NAME>_<FNV1A64_HEX>_H` 时携带原始库名的 64 位 FNV-1a 十六进制指纹，保证 `foo-bar` 与 `foo_bar` 在同一翻译单元中共含不互相屏蔽）；`--header-name` 须为不含路径分隔符、空白及 `..` 且不以 `-`/`.` 开头、不以 `.` 或 `.ko`（大小写不敏感）结尾的普通文件名，默认回退为 `<lib_name>.h`，且禁止与生成的库产物文件名（`lib<name>.a`/`.dylib`/`.so`，大小写不敏感）同名冲突；`-o` 可作为 `--out-dir` 别名；单值参数禁止重复指定；若 `--out-dir` 指向已存在的普通文件（含指向文件的符号链接）、存在普通文件祖先路径或为悬空符号链接，或目标头文件/库产物路径指向已存在的目录（含指向目录的符号链接），则在编译前立即报错；单文件、项目与工作区模式均禁止头文件或库产物路径覆盖已有源码或 manifest 文件。
- 公开 C 导出符号合法性（合法非关键字 C11/C++17 标识符、禁止 `main`/`koven_*`/`__koven_*`/`KOVEN_API`/`<stdint.h>`/`<stddef.h>` 类型别名与宏/生成头文件保护宏 `KOVEN_<LIB>_<FNV1A64_HEX>_H` 与保留 libc 符号）及重复公开 C 符号检测同时在 CLI 解析阶段前置校验，非法调用在触碰磁盘与前端编译前即以退出码 `2` 快速失败。
- `stdout` 输出的 `link:` 建议命令对含空格、单引号或特殊字符的输出路径自动施加 POSIX 单引号转义（常规安全路径保持无引号简洁输出），对以 `-` 开头的相对输出目录自动规范为 `./-…` 以防被 `ar`/`cc` 误判为命令行选项，且当 `--out-dir` 含逗号（`,`）时自动改用 `-Xlinker -rpath -Xlinker <path>`，可直接原样交由 `/bin/sh -c` 执行。
- 生成的公开 `.h` 头文件以 `#ifndef KOVEN_API` 保护可见性宏定义，支持在同一 C11/C++17 编译单元内重复包含与多库头文件并存，并允许宿主通过 `-DKOVEN_API=...` 覆写。
- 支持将同一 Koven 顶层函数通过多条 `--export <fn>:<c_alias>` 导出为多个独立 C 符号；`--project` 与 `--workspace --member` 模式下，`--export` 仅允许导出当前根项目（不含传递依赖包）中非 `private` 且带函数体的顶层函数，带包限定符（含 `.`）的导出必须显式提供 `:<c_name>`，不自动改名，且头文件与库产物路径均受项目输入/manifest 重叠保护；生成的 `.h` 头文件严格按 `--export` 声明顺序输出函数原型。
- 同时支持基础单元（对齐 `final_types` 最终类型准入见证）与单文件/多文件项目含 `const val` 的常量单元，并保持单文件、项目与工作区模式下 `--message-format=json` 前端诊断退出码 `1`、JSON Lines 输出及失败保留已有产物一致。

### 6. 验证矩阵与实测状态

- **macOS arm64（LLVM 21，已实测全通过）**：
  - 核心单元与 IR 验证：`lang-codegen-kernel` 边界绑定、`lang-codegen` 分类器/目标三元组/全 8 标量跨平台对称性/头文件与符号脚本确定性、LLVM IR 窄整数 `signext`/`zeroext` 扩展、共享借用 `alloca`+`store` 桥接、多别名包装与无 `main` 库 DWARF。
  - CLI 与宿主端到端验证：单文件、`--source-root`（含包路径校验与内部辅助函数符号隐藏）、漏传 `--lib-kind` 的库参数分派与空位置源码/空路径值前置拒绝、`--project`+`--source-root` 及空 `--workspace`/`--member`（空格与 `=` 两种形式）冲突拒绝、自定义 `--header-name`（含 `exports.lst`/`exports.map` 动态库构建与 C11/C++17 宿主实测、`.ko` 扩展名大小写不敏感与末尾 `.` 前置拒绝、与库产物大小写不敏感同名冲突拒绝、目标头文件/产物为已有目录或指向目录的符号链接的前置拒绝、第二次 `rename` 失败自动回滚恢复旧头文件或清理新头文件、悬空符号链接原子替换及单文件源码覆盖保护）、相对/`--out-dir=.`/尾部斜杠/符号链接 `--out-dir`（含指向普通文件的符号链接、文件祖先路径与悬空符号链接前置拒绝、只读 `--out-dir` 重建保留旧产物及只读父目录无法创建输出目录的干净失败）、并发多进程并行构建至同一共享 `--out-dir`（含同名库并发多版本提交串行化不交错）无 staging 冲突与静动态共链、同名库静/动态产物共存于同一 `--out-dir` 并分别由 C11 静态与 C++17 动态宿主消费、`--flag=value` 语法（含 `--workspace=`/`--member=`）、含空格/单引号/逗号/括号、以 `-` 开头相对输出目录及 Unicode 非 ASCII 路径（源码/输出/宿主目录）的 `stdout` 原样 `link:` 链接命令执行（含 `-Xlinker -rpath`）、`--project` 多文件（含跨包位运算/`when`/`while` 控制流及跨包 `const val` 常量项目）、`--workspace --member`（含 3 层传递依赖 `app -> mid -> leaf`、禁止直接导出依赖成员函数、依赖符号隐藏与 `--message-format=json` 诊断保留旧产物）、静态 `.a` 与动态 `.dylib`、`@rpath` install_name 及删除原构建目录后重定位可移植性、`dwarfdump` 无伪造 `main`、严格 `-Wpedantic -Wstrict-prototypes -Wmissing-prototypes -Wconversion -Wsign-conversion -Wshadow -Werror` C11/C++17 双重包含、多库头文件共含（含 `foo-bar` 与 `foo_bar` 同翻译单元共含无保护宏碰撞）、C11+C++17 跨翻译单元共含同一头文件无 ODR 冲突及 `-DKOVEN_API=` 覆写、非 ASCII C 符号与 C++17 关键字/`KOVEN_API`/`<stdint.h>`/`<stddef.h>` 类型名与宏（如 `intmax_t`/`INT32_MAX`/`UINT64_C`/`SIZE_MAX`/`NULL`）/生成头文件保护宏冲突前置拒绝、头文件按 `--export` 声明保序与 UTF-8/Unicode 注释兼容、数字开头库名（如 `2d_math`）宏保护、双独立静态库、双独立项目静态库及 C++17 静动态库混链、全 8 标量极值与 10 参数栈溢出、递归/互递归/零参导出与窄整型负值符号扩展、`dlopen`/`dlsym` + 8 线程并发压测、重复构建头文件逐字节一致性与 `nm -gU` 导出符号表确定性、原地重建原子替换与缺失/私有/诊断失败保留旧产物且无 staging 残留，以及原有可执行 `build`/`run` 零退化。
- **Linux x86_64（待 Linux CI / 宿主补跑）**：
  - 已完成 `x86_64-unknown-linux-gnu` 分类器对称性、ELF `--version-script` 生成与独立 C 半边夹具验证；真实 Linux 宿主机上的 `kovenc` ELF `.so` 端到端链接与 `dlopen` 回归待在 Linux CI 环境补跑。

## 替代方案

### 方案 A：直接承诺内部 `KovenNative` 调用约定为跨版本稳定 ABI

放弃。内部 `KovenNative` 仍随借用返回、carrier、closure 与优化演进，冻结内部 ABI 会锁死编译器演进并泄露内部内存布局。

### 方案 B：在库构建中自动合成空 `main` 或关闭 DWARF 调试信息

放弃。伪造 `main` 会污染宿主链接符号表，关闭 DWARF 会破坏库侧原生调试能力；采用独立库 CU 根可以零侵入地同时满足两者。

## 后果

收益：

- 在完全不触碰 V1 Refine/SSA 主路径与 V2 内核接管的前提下，提供从 `.ko` 源码直出 `.a`/`.dylib`/`.so` 与 C11/C++ 兼容 `.h` 的端到端能力。
- 严格的符号白名单、内部链接隔离与原子 staging 提交降低了 C 宿主集成和增量重建的破坏风险。

代价与风险：

- v0.1 刻意将表面收缩至定宽整数与 `Unit`，字符串、聚合与句柄生命周期需在后续独立 ADR 中设计。
- 当前端到端实测已在 macOS arm64（LLVM 21）完成；Linux x86_64 侧已完成独立 C 半边夹具验证，仍需在 Linux CI/宿主上补跑真实 `kovenc` ELF `.so` 端到端测试。

## 关联

- 相关 Spec：无
- 相关提案：[evolution-07-concurrency-async-io-ffi.md](../../proposals/evolution-07-concurrency-async-io-ffi.md)
- 取代的 ADR：无
- 被以下 ADR 取代：无
