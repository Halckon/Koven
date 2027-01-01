# SPEC-1597: IO-S4A 稳定错误原因与可等待的标准输入

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：实施或评审 IO-S4A（`IoError.reason`、`IoErrorReason`、`stdin.awaitBytes`）时 · **唯一真源**：本片范围、已裁定与默认决策、验收例与实测结果；语义以 Guide 13 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-IO-S4A` |
| 所属 Phase | 2–5 |
| 语言规范 | [Guide 13 同步 IO 与资源责任](../../guide/13-program-runtime-standard-library.md#同步-io-与资源责任)、[非阻塞标准输入的等待读取](../../guide/13-program-runtime-standard-library.md#文件读取流-filesource-与标准输入原始字节)、[Guide 15 v0.109 启用边界](../../guide/15-conformance-and-staging.md#v0109-启用边界)；启用 Guide v0.109 |
| 批准依据 | 2027-01-01 Feick 上传《Koven V1 独立标准库／系统能力交接清单（2027-01-01）》§3 并要求继续开发；同日裁定 D1（给 IoError 加第五个公开字段 `reason`，接受构造器由 4 参改为 5 参）。其余决策按默认值写入，列在 PR 说明供审查 |
| 前置 Spec | [SPEC-1593](1593-file-sink.md)、[SPEC-1594](1594-file-source-and-host-info.md)、[SPEC-1595](1595-io-s3-file-metadata-and-directories.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend` 文件原语授权；`lang-codegen` SSA 文件调用、文件 runtime 与标准流写入 runtime；`lang-std` `koven/io/*.ko`、`koven/system/environment.ko`；Guide 13、15 |
| 语言语义变更 | 否（不改语法与类型规则）；标准库公开构造器 `IoError(...)` 由 4 参改为 5 参（D1） |

## 1. Goal

完成后，Koven 程序能按稳定原因区分「不存在」「父路径某段不是目录」「链接环」「名称过长」「暂时不能读写」与「句柄不可用」，
并能在非阻塞的继承标准输入上等到数据，而不是报错退出或空转。

## 2. 背景

交接清单 §3 记录了三类真实程序的差异（Koven-Benchmarks PR #2，macOS ARM64，Koven `89e1a4145`）：minigrep 经指向普通文件的软链再取子路径，
Rust 报 ENOTDIR 而 Koven 只能给 NotFound（4 例 2 致）；cat／tsort 的循环链接与指向超长分量的链接只能给通用诊断（cat 0/2）；countwords 在非阻塞
管道上 0/5（临时无数据与读只写端都是 Other，程序只能退出）。Guide 13 的七个 IoErrorKind 与「ENOENT／ENOTDIR 同归 NotFound、EAGAIN 归 Other」
不变，需要另一个受审接口补充原因，并给出不偷换现有 read 的等待合同。

## 3. 范围与需求

### 3.1 决策

| # | 决策 | 来源 | 合同 |
|---|---|---|---|
| D1 | 原因按实例放在 `IoError` 的第五个公开字段 `reason: IoErrorReason` | 用户 2027-01-01 裁定 | Koven 无默认参数、重载与继承，按实例携带只能加字段；构造器由 4 参改为 5 参，std 与用户自建 IoError 须补实参。`toString()` 不变（不含原因） |
| D2 | `IoErrorReason` 七个 case：Unspecified、NotFound、NotADirectory、LinkLoop、NameTooLong、WouldBlock、BadHandle | 默认 | 分别对应 ENOENT、ENOTDIR、ELOOP、ENAMETOOLONG、EAGAIN／EWOULDBLOCK、EBADF；不公开 errno 数值，不承诺与 libc 一一对应 |
| D3 | 原因补充分类，不改分类 | 清单硬约束 | 七个 IoErrorKind、穷尽 `when`、既有分类与错误优先顺序不变：NotADirectory 仍是 NotFound，LinkLoop／NameTooLong／WouldBlock／BadHandle 仍是 Other |
| D4 | 库自身检查与表外宿主原因为 Unspecified | 默认 | NUL、负上限、超过 maxBytes、InvalidEncoding、「已存在」（S3 R2）、EISDIR、ENOSPC、EIO、EACCES 等 |
| D5 | `IoErrorReason` 之后可能增加 case | 默认 | Guide 写明穷尽 `when` 应保留 else 分支；本片不把枚举标成封闭 |
| D6 | 等待合同是新读操作 `stdin.awaitBytes(maxBytes)` | 默认 | 只在读取报告 WouldBlock 时 poll(POLLIN) 等待（无超时、EINTR 重试）后再读一次；不改描述符阻塞标志，永久错误照常返回；阻塞 stdin 上等同 readBytes。现有 `readBytes`／`readLine` 不等待 |
| D7 | 首批只覆盖继承 stdin | 默认 | `File.source` 阻塞打开，FileSource 不会遇到 EAGAIN（除非外部改了共享打开描述的标志），不提供等待读；超时、取消、readLine 的等待版本都留作后续 |
| D8 | 标准输出、标准错误写入也给出 WouldBlock、BadHandle；三个标准流的 `info()` 按 §3.3 同一映射给出原因 | 默认；2027-01-01 PR #1045 审查后补全 info 映射 | 标准流写 runtime 另加内部码 4、5；分类仍为 Other。fstat 实际只会遇到 BadHandle 一类，测试覆盖三个流各自关闭时的 BadHandle |

### 3.2 公开表面

| 接口 | 合同 |
|---|---|
| `enum class IoErrorReason { Unspecified, NotFound, NotADirectory, LinkLoop, NameTooLong, WouldBlock, BadHandle }` | D2、D5 |
| `class IoError(kind, operation, path, description, reason: IoErrorReason)` | D1；字段公开只读，普通构造器 |
| `stdin.awaitBytes(maxBytes: Int): Result<Array<UByte>?, IoError>` | D6；`operation = "stdin.awaitBytes"`，`path = null` |

### 3.3 宿主原因映射（runtime 内部码）

文件 runtime 的 `classify` 对 errno 另给独立负码，Koven 侧 `hostReason` 把码转成原因、各 `*StatusError` 保持原分类：

| errno | 内部码 | 分类 | 原因 |
|---|---|---|---|
| ENOENT | -1 | NotFound | NotFound |
| ENOTDIR | -14 | NotFound | NotADirectory |
| ELOOP | -15 | Other | LinkLoop |
| ENAMETOOLONG | -16 | Other | NameTooLong |
| EAGAIN／EWOULDBLOCK | -17 | Other | WouldBlock |
| EBADF | -18 | Other | BadHandle |
| EACCES、EPERM | -2 | PermissionDenied | Unspecified |
| EFBIG、EDQUOT | -3 | LimitExceeded | Unspecified |
| 其余 | -5 | Other | Unspecified |

标准流写入 runtime（`stdout_write/native.rs`）沿用正码：1 权限、2 超限、3 其他，新增 4（EAGAIN／EWOULDBLOCK）、5（EBADF）。
errno 常量取自构建时 `libc`（与既有分类一致），Linux 与 macOS 的数值差异由构建目标决定。

### 3.4 `stdin.awaitBytes` 判定顺序

1. maxBytes 为负返回 InvalidInput，为 0 返回空数组，均不访问宿主。
2. 做一次与 readBytes 相同的读取（EINTR 重试）。
3. 若结果是 WouldBlock：调用 `koven.stream.wait_readable(0)`，即 `poll({0, POLLIN}, 1, -1)`，EINTR 重试；poll 返回正数（可读、挂断或错误）后回到第 2 步；poll 自身失败按宿主原因表返回。
4. 其余结果（字节、EOF、其他错误）原样返回。

第 3 步只在读取确实报告 WouldBlock 后进入，poll 阻塞到事件发生，因此不空转；挂断与错误由随后那次读取给出真实结果（EOF 或 BadHandle 等）。

## 4. 非目标

- 新的 IoErrorKind case；公开 errno 或描述符数字。
- FileSource 的等待读取、readLine 的等待版本、等待超时与取消、通用事件循环、异步 I/O。
- Socket（`koven.net`）的错误与等待，职责不变。
- 描述文字的可编程合同；「已存在」的原因（B1 设计另议）。

## 5. 验收标准

### 5.1 仓库内测试（Linux 本地；macOS 由 CI）

- [x] `native_cli io_error_reasons`（两种入口）：软链指向普通文件再取子路径为 NotFound/NotADirectory（readText、metadata、linkMetadata、source、Directory.list、writeText、create）；真正缺失为 NotFound/NotFound；循环链接与指向 300 字节名称的链接为 Other/LinkLoop、Other/NameTooLong，linkMetadata 对链接本身成功；目录为 Other/Unspecified；`File.sync` 对循环链接为 LinkLoop；`createAll` 遇到非目录仍为 Other/Unspecified（S3 语义不变）。
- [x] 库检查为 Unspecified（NUL、超过 maxBytes、已存在）；用户五参构造、`toString()` 不含原因。
- [x] 非阻塞管道五种写入节奏（空等后 EOF、空等后数据、初始部分数据、UTF-8 标量跨写、多次停顿）结果与阻塞管道一致；阻塞管道上 awaitBytes 同 readBytes。
- [x] 父子进程显式同步（逐行读取子进程输出，有界超时）：尚未写入任何字节时 readBytes 为 Other/WouldBlock，awaitBytes 负上限 InvalidInput、零上限空数组；随后子进程停在 awaitBytes，1.5 秒后仍存活且未输出，CPU 时间 < 500 ms（不空转）；写入后输出 bytes，关闭写端后 eof，退出码 0、stderr 为空。两种入口都覆盖，8 个满载进程下复跑通过。
- [x] stdin 为管道写端：readBytes、awaitBytes 都是 Other/BadHandle 且立即返回；stdin 已关闭：两者与 `stdin.info()` 都是 BadHandle。
- [x] stdout 写入写满的非阻塞管道为 Other/WouldBlock；stdout 已关闭为 Other/BadHandle。
- [x] runtime 驱动：fstat 已关闭描述符为 -18；标准输出关闭为 5、写满非阻塞管道为 4；`wait_readable` 以注入的 poll 核对 pollfd 按宿主 `alignof(struct pollfd)` 对齐、字段为 (fd, POLLIN, 0)、EINTR 重试两次、EBADF 为 -18、其余为 -5，生成的 IR 为 `alloca { i32, i16, i16 }, align 4`。
- [x] stdout、stderr 各自关闭时 `info()` 为 Other/BadHandle（stdin 见上条）。
- [x] 既有 `io_` 与 `std_errors_display` 回归不退化。

### 5.2 真实程序（Koven-Benchmarks PR #2 头 `aa8a263`，Linux x86_64）

程序改用 `reason` 与 `awaitBytes` 的补丁只作验收证据，不提交到本仓库；真实程序的修改仍归复写线。补丁除这四个程序外只动 `wc.ko` 两处 `IoError(...)` 构造（补第五个实参，D1 的影响面在 28 个程序中仅此两处）。

- [x] countwords `countwords_checks.py --nonblocking --limits`：非阻塞五例与 Go 完全一致（输出、退出状态、stderr）；原有 22/22、扩展 21/21、目录 stdin、只写端、套接字 EOF、偏移、四组打开管道全部一致。
- [x] minigrep `minigrep_checks.py` direct 23/23、bridge 23/23、library 14/14、adapted 14/14；`minigrep_paths.py` 路径 24/24、别名 3/3、环境 6/6；清单「软链目标」四例（指向 input/child、ghost/child，直接与追加 /leaf）4/4。
- [ ] cat、tsort 的 `cat_paths.py`、`cat_large.py`、`tsort_paths.py`：需要上游 sbase，本环境不能访问 git.suckless.org，未运行。已手测 Koven 侧诊断文字为 strerror 形式（Too many levels of symbolic links、File name too long、Not a directory、No such file or directory、Resource temporarily unavailable），未与 sbase 对照。

## 6. 技术方案与边界

- runtime：`llvm/runtime/file.rs` 的 `classify` 增加五个互斥选择；新增 `file/ready.rs` 定义 `koven.stream.wait_readable`（`struct pollfd` 大小与偏移、`nfds_t` 位宽取自构建时 `libc`）。
- 前端：新原语 `streamWaitReadable(stream: Int): Int`，只授权给 file 源，符号追加在文件原语末尾。
- SSA：`FileCall::StreamWaitReadable`，值操作数与 `StreamIsTerminal` 相同；verifier、refine build、LLVM adapter 对应接线。
- 标准源：`path.ko` 声明 `IoErrorReason` 与第五个字段；`file.ko` 的 `hostReason`、`hostOtherDescription` 与各状态映射；`stdout.ko`／`stderr.ko` 写入与 info；`environment.ko` 补实参。

## 7. 实施计划

1. [x] runtime 原因码与 poll 等待 → 验证：runtime 驱动、`io_error_reasons`
2. [x] 前端／SSA 原语接线 → 验证：frontend 原语表测试、codegen
3. [x] 标准源表面与映射 → 验证：§5.1
4. [x] Guide 13／15 与 v0.109 启用 → 验证：check_docs
5. [x] 真实程序验收 → §5.2

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 实现、测试、Guide v0.109 与本 Spec | `feat(std): IO 错误原因与可等待的标准输入 (SPEC-1597)` |

## 9. 未决问题

- 无。D1 已裁定；D2–D8 为默认决策，列在 PR 说明供审查。

## 10. 验证记录

见 PR 说明；Linux x86_64（root），基于 main `b6ee3f146`。macOS ARM64 只由 CI 覆盖。
