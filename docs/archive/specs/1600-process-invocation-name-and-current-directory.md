# SPEC-1600：进程调用名与当前工作目录（SYS-02）

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `koven.system.invocationName`／`currentDirectory` 的合同决策、实现分层与验收时 · **唯一真源**：本片范围、决策与实测结果；语义以 Guide 13 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 2–5 |
| 规范 | [Guide 13 Conventional `main`](../../guide/13-program-runtime-standard-library.md#conventional-main)、[标准流信息与环境变量](../../guide/13-program-runtime-standard-library.md#标准流信息与环境变量)；启用 Guide v0.109（[v0.109 启用边界](../../guide/15-conformance-and-staging.md#v0109-启用边界)） |
| 批准依据 | 2027-01-01 Feick 交付《Koven V1 独立标准库／系统能力交接清单（2027-01-01）》并要求继续做其中缺陷；SYS-02 实现，合同按交接窄合同与稳妥默认起草，决策随 PR 交用户审查，合入即启用 |
| 依赖 | [SPEC-1594](1594-file-source-and-host-info.md)（`getenv`、environment 源、`IoError` 用法、句柄解码）、[SPEC-1591](1591-standard-sources-on-demand.md)（按需加载） |
| 影响范围 | `lang-frontend` 一个新原语与授权；`lang-codegen` SSA 文件调用、校验、runtime 与 native `main` wrapper；`lang-cli` 按需加载判定；`lang-std` `koven/system/environment.ko` |

## 背景

交接清单 §5：jq 四种程序名直接运行只有 60/96 一致，复写版靠 `--host-program` 注入 argv[0]，另有 `--host-cwd` 等适配；
rg 的祖先忽略规则靠 `--host-cwd` 解析绝对路径。现行 Guide 13 规定 `main(args)` 不含可执行文件名，
`koven.system` 只有 `exitProcess` 与 `getenv`，程序无法得知调用名与工作目录。

上游事实（jq 1.7.1 `src/main.c`）：`if (argc) progname = argv[0];`，用法与全部诊断按原样打印 `progname`；
`JQ_ORIGIN` 取 `dirname(argv[0])`，`PROGRAM_ORIGIN` 对 `-f` 文件目录做 realpath（依赖当前工作目录）。
两者都不读取真实可执行文件路径。ripgrep 用当前工作目录解析相对路径与祖先忽略文件，同样不需要可执行文件路径。

## 公开表面

| 公开接口 | 合同 |
|---|---|
| `koven.system.invocationName(): Result<String?, IoError>` | 进程启动时收到的原始 argv[0]；argc 为 0 或进程不是由 Koven 入口启动时为 null |
| `koven.system.currentDirectory(): Result<String, IoError>` | 宿主 `getcwd` 报告的当前工作目录绝对路径 |

## 合同决策

| # | 决策 | 理由 |
|---|---|---|
| D1 | 新增 `invocationName` 与 `currentDirectory` 两个 `koven.system` 顶层函数，须显式 import，与 `getenv` 同在 `koven/system/environment.ko` | 同属只读进程环境；复用已有按需源、`koven.io` 依赖与授权，不新开源文件 |
| D2 | `main(args)` 合同不变：args 仍排除 argv[0]，入口前 UTF-8 预检仍只查 argv[1..]；argv[0] 非 UTF-8 不阻止进入 main | 交接要求保持原合同；把 argv[0] 编码错误留给查询时报告，不改变既有程序的启动行为 |
| D3 | `invocationName` 返回调用者传入 exec 的 argv[0] 原字节：不取 basename、不按 PATH 查找、不解析链接、不转绝对路径，不等同于可执行文件路径或工作目录 | jq 按原样打印 argv[0]；交接要求区分三者，不能互相替代 |
| D4 | argc 为 0（宿主允许时）或 argv[0] 为空指针时返回 `Ok(null)`；argv[0] 为空串时返回 `Ok("")` | 与 jq `if (argc)` 一致；null 与空串是宿主可区分的两种事实 |
| D5 | 进程不是由 Koven native `main` wrapper 启动（例如 C ABI 导出库被宿主程序调用）时返回 `Ok(null)`，不读宿主私有全局（`program_invocation_name`、`__libc_argv`、`_NSGetArgv`）或 `/proc` | 只承诺 Koven 入口亲手收到的 argv；不引入平台私有来源 |
| D6 | argv[0] 不是严格 UTF-8 时返回 `InvalidEncoding`，不替换字节；长度超过 Int.MAX_VALUE 返回 `LimitExceeded`（现行宿主 ARG_MAX 远小于此，仅为完整定义）；`operation = "invocationName"`、`path = null` | 沿用 getenv 与 argv 的严格 UTF-8 与 String 上限合同 |
| D7 | 每次调用返回新的独立 String owner；wrapper 只记录宿主 argc／argv 指针，不复制、不修改宿主数组，也不公开它 | 调用间结果相同；Koven 无修改 argv 的接口 |
| D8 | 只有程序实际调用 `invocationName`（其原语进入 SSA）时，runtime 才定义 argc／argv 全局与调用名 helper，wrapper 才记录 argc／argv；零参数 `main()` 此时也按 `main(int, char**)` 生成。只调用 `currentDirectory` 的程序入口与全局都不变 | 不用调用名的程序生成的 wrapper 与现状相同（审查 P2：两类查询须在 SSA 中区分） |
| D9 | `currentDirectory` 调用宿主 `getcwd`，返回宿主报告的绝对路径（通常已解析符号链接），不读 `PWD` 环境变量，不做规范化 | 与 jq realpath、rg `current_dir`（Rust 也走 getcwd）一致；`PWD` 可被调用者随意设置 |
| D10 | 缓冲从 4096 字节起，ERANGE 时倍增，超过 Int.MAX_VALUE 前返回 `LimitExceeded`；其余失败按宿主原因表分类：工作目录已被删除（ENOENT）为 NotFound，祖先不可读（EACCES）为 PermissionDenied，其余 Other；非严格 UTF-8 为 `InvalidEncoding`；`operation = "currentDirectory"`、`path = null` | 不假设 PATH_MAX；沿用七个 `IoErrorKind` 与分类表，不新增 case |
| D11 | 不提供 chdir、修改环境、可执行文件路径、pid、用户／主机名等其他进程信息 | 交接明确不加 chdir 与环境修改；其余无真实程序证据 |
| D12 | `executablePath` 本片只评审不实现（见后续） | jq、rg 均不需要；Linux `/proc/self/exe` 与 macOS `_NSGetExecutablePath` 语义不同，需要单独裁决 |
| D13 | 两个宿主原语 `processInvocationName(unused: Int): Long` 与 `processCurrentDirectory(unused: Int): Long`，只授权给 environment 源，结果用既有句柄布局交给 `fileLoadedSize/Byte`、`fileRelease` 解码；调用名不存在返回 -7 | SSA 以两种形态区分两类查询，requirements 只按调用名决定是否改 wrapper；复用 SPEC-1594 句柄解码 |
| D14 | 按需加载：用户源引用 `koven.system.getenv`／`invocationName`／`currentDirectory`（精确导入、别名导入或限定名）或 `import koven.system.*` 时追加 environment 源并带上 `koven.io`；只导入 `exitProcess` 不加载 | 延续 SPEC-1594 D24 |

## 实现

- **前端**：`FileOperation::{ProcessInvocationName, ProcessCurrentDirectory}`（各为 `(Int): Long`，Int 为占位实参）追加在末尾，
  只授权 environment 源。
- **SSA**：`FileCall::{InvocationName, CurrentDirectory}`，verifier 要求占位实参为 Koven Int。
- **runtime**：`koven.system.current_directory` 以增长缓冲调用 `getcwd`，随文件 runtime 定义；`koven.system.invocation_name`
  与 internal 全局 `koven.process.argc`／`koven.process.argv`（初值 0／null）只在 requirements 发现 `InvocationName` 时定义。
- **wrapper**：同一条件下 `main` 以 `(i32, ptr)` 生成并在入口先存 argc／argv；否则 wrapper 不变。
- **标准源**：`environment.ko` 新增两个公开函数，共用私有句柄解码。
- **按需加载**：`demand.rs` 的 environment 判定扩展到三个名字。

## 验收

交接 §5 的本机可自动化部分，`cargo test -p lang-cli --test native_cli sys_invocation`，单文件与项目两入口：

| 场景 | 覆盖 | 位置 |
|---|---|---|
| jq 式程序名：绝对路径、`./name`、PATH 中的裸名、PATH 中的符号链接别名、绝对别名路径（目录名含空格） | 调用名逐字节等于调用者写法，args 不含它 | `invocation_name_keeps_the_callers_spelling_*` |
| 自定义 argv[0]、工作目录与可执行文件所在目录不同；空串；`jq\xff` | 原样、`[]`、InvalidEncoding 且 `path` 为 null；main 照常进入，args 不变 | `invocation_name_is_neither_*` |
| 经符号链接进入的目录且 `PWD` 指向链接；`PWD` 指向不存在的路径 | 都是 getcwd 的物理路径 | `current_directory_comes_from_the_host_*` |
| 30 级、每级 200 字节、超过 6000 字节的工作目录（Linux） | 完整返回（经 ERANGE 扩容） | `a_current_directory_longer_than_*` |
| 启动后工作目录被删除（Linux） | NotFound currentDirectory，`path` 为 null | `a_removed_current_directory_*` |
| 零参数 `Result` 入口；`?` 传出 InvalidEncoding | 查询成功；错误经入口以退出码 1 结束 | `zero_argument_and_result_entries_*` |
| 用户源调用 `processInvocationName` 或 `processCurrentDirectory`；只导入 `exitProcess` 时调用 `invocationName` | L0164；名称不可见 | `process_info_primitive_is_private_*` |

LLVM IR（`cargo test -p lang-codegen --lib process_info`，审查 P2 回归）：只调用工作目录查询的零参数入口保持 `define i32 @main()`，模块中没有
`koven.process.argc`／`argv` 与调用名 helper；只调用调用名查询时入口为 `main(i32, ptr)`，在入口恰有两次存储写入这两个全局。

按需加载：`standard_packages_are_demanded_by_imports_and_qualified_names` 增加 `invocationName` 精确导入、`currentDirectory`
限定名与别名导入（均追加 environment 源与 `koven.io`）以及不触发的 `invocationNameX`。

真实程序（[Koven-Benchmarks](https://github.com/koven-lang/Koven-Benchmarks) PR #2 `aa8a263`，含交接基线 `c88fb56`；Linux x86_64，
release `kovenc`；原版 jq 1.7.1（Ubuntu 24.04 包 `1.7.1-3ubuntu0.24.04.3`）、ripgrep 16.0.0（官方 musl 发布包））。候选只在本地改动、
未推送到该仓库：jq 在未给 `--host-program` 时以 `invocationName()` 作程序名；rg 在未给 `--host-cwd` 时以 `currentDirectory()` 作工作目录，
两者原有宿主参数仍优先。

| 驱动 | 未改版 | 改用新接口 |
|---|---|---|
| `jq_atom_checks.py` 生成的 24 条回执 | 24/24，摘要 `d34cb7cd…` 与驱动固定值一致 | 同左 |
| `jq_program_name.py` 四种程序名（`jq`、`/opt/probe/bin/jq`、`alias-jq`、原版绝对路径）直接一致 | 60/96（仅前缀不同 36） | **96/96** |
| 同驱动的 `--host-program` 对照、标准输入原子、分隔符、诊断 | 96/96、24/24、16/16、5/5 | 同左 |
| 同驱动的字节边界 | 45/54 | 45/54（与程序名无关，Linux 上既有差异） |
| jq 文件、文件错误、错误、转义顺序、过滤顺序、诊断、字面量、十进制、十进制比较、排序 | 75、15、585、169、37、71、158、212、54、6267 全部一致 | 同左 |
| `rg_path_checks.py` 目录过滤 | 72/72 | 72/72 |
| `rg_mode_checks.py`（字节模式、混合、控制、行尾、替换） | 344/344 | 344/344 |
| `rg_unicode_checks.py`、`rg_byte_checks.py` | 88/88、143/143 | 同左 |
| 父目录锚定忽略规则（`.ignore`、仓库根 `.gitignore`、子目录查看、`--ignore-file ../rules`、经符号链接进入；三种调用形态，共 21 项，本片补充的对照脚本） | 6/21 | **21/21** |

未运行：`jq_line_checks.py` 在本机原版上不满足驱动自带的参照前提（原版包与驱动记录的 macOS 构建行为不同），两版同样报错，未计入；
macOS ARM64 只由 CI 覆盖；工作目录祖先不可读的 PermissionDenied 在 Linux 上无法构造（内核 getcwd 不检查祖先权限），只由宿主原因表保证。

## 本地实测

Linux x86_64，debug `kovenc`，基于 main `b6ee3f146`：

| 项 | 结果 |
|---|---|
| `cargo test -p lang-cli --test native_cli sys_invocation` | 7/7 |
| `cargo test -p lang-cli --test native_cli io_` | 66/66 |
| `cargo test -p lang-frontend --lib` | 1389 通过 |
| `cargo test -p lang-codegen --lib` | 4709 通过 |
| `cargo test -p lang-cli --bin kovenc` | 106 通过 |
| phase2 回放中载入标准源的 `general_standard`、`general_carrier_calls`、`general_carrier_results`、`general_receiver` | 14 通过；其余 127 个测试目标因本机磁盘配额未跑，交 CI |
| `cargo clippy --all-targets`（frontend、codegen、cli）、`cargo fmt --check`、`scripts/check_docs.py`、`scripts/tests/test_check_docs.py` | 干净、干净、通过、41 通过 |
| `cargo test -p lang-cli --lib` | 32 通过；2 项不可读目录用例失败：本机以 root 运行，chmod 000 的目录对 root 仍可读，与本改动无关，交 CI 的非 root 环境 |

## 后续

- `executablePath`：需要时再评审。候选：Linux `readlink("/proc/self/exe")`（已解析链接；可执行文件被删除时带 ` (deleted)` 后缀），
  macOS `_NSGetExecutablePath` 后 `realpath`；须裁决链接、删除、非 UTF-8 与「不可用」的表示。
- jq 的 `--host-home`、`--host-locale` 可改用已有 `getenv("HOME")`、`getenv("LC_ALL"／"LANG")`；由复写线移除适配。
- 复写线移除 jq 的 `--host-program`、`--host-origin`（可由 `dirname(invocationName)` 得到，与上游 `JQ_ORIGIN` 一致）与 rg 的 `--host-cwd` 适配，按上表复验。
