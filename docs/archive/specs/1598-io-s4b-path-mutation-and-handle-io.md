# SPEC-1598: IO-S4B 删除、改名、排他创建与同一句柄的定位读和 sync

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：实施或评审 IO-S4B（`File.remove`、`File.rename`、`File.create`、`FileSource.readAt`、`FileSink.sync`、原因 `AlreadyExists`／`NotSeekable`）时 · **唯一真源**：本片范围、已裁定与默认决策、验收例与实测结果；语义以 Guide 13 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-IO-S4B` |
| 所属 Phase | 2–5 |
| 语言规范 | [Guide 13 文件删除、改名与排他创建](../../guide/13-program-runtime-standard-library.md#文件元数据与目录创建)、[Guide 15 v0.110 启用边界](../../guide/15-conformance-and-staging.md#v0110-启用边界)；启用 Guide v0.110 |
| 批准依据 | 2027-01-01 Feick 上传《Koven V1 独立标准库／系统能力交接清单（2027-01-01）》§4 B1／B2；同日对 B1、B2 设计草案裁定「除 B1-3、B1-4 两点外全部按推荐执行」，并裁定 B1-3、B1-4 与两个新原因（见 D1–D3） |
| 前置 Spec | [SPEC-1593](1593-file-sink.md)、[SPEC-1594](1594-file-source-and-host-info.md)、[SPEC-1595](1595-io-s3-file-metadata-and-directories.md)、[SPEC-1597](1597-io-s4a-error-reasons-and-awaitable-stdin.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend` 文件原语；`lang-codegen` SSA 文件调用（第二条路径借用）、文件 runtime；`lang-std` `koven/io/path.ko`、`koven/io/file.ko`；Guide 13、15 |
| 语言语义变更 | 否（不改语法与类型规则）；`IoErrorReason` 增加两个 case（SPEC-1597 D5 已预告），目录创建遇到已存在对象的原因由 Unspecified 改为 AlreadyExists |

## 1. Goal

完成后，Koven 程序能按路径删除一个非目录条目、原子改名（可选择不替换已存在的目标）、排他创建输出文件，并能对打开时的同一对象做定位读与 fsync；
目标已存在与对象不可定位可以按稳定原因判断。

## 2. 背景

交接清单 §4 记录：WAL（beanstalkd 复写）七代写入后留下 13 段，旧段回收没有删除 API；bbolt 与 pigz 的输出冲突保护靠目录枚举与 `isSameFile`，
检查后出现的同名对象（含悬空链接）仍会被写穿；xsv 的 csv-index 侧车只为读末尾 8 字节就整份读入，受整读上限约束。
草案见 `koven/proposals/2027-01-01-io-s4b-b1-path-operations-draft.md` 与 `…-b2-open-handle-draft.md`。

## 3. 范围与需求

### 3.1 决策

| # | 决策 | 来源 | 合同 |
|---|---|---|---|
| D1 | 不替换改名在宿主或文件系统不支持时明确失败 | 用户裁定 B1-3 | 不做非原子降级（不先检查再 rename），不因此提高 Koven 的运行门槛。Linux 经 `syscall(SYS_renameat2, …, RENAME_NOREPLACE)` 调用，不链接 C 库的 `renameat2` 符号（旧 C 库照常链接运行）；内核 < 3.15 报 ENOSYS，文件系统不支持报 EINVAL，均为 Other |
| D2 | `remove` 严格拒绝目录；`rename` 直接采用宿主原子改名语义，允许目录 | 用户裁定 B1-4 | `rename` 不为拒绝目录而先 stat（避免竞态）。macOS `unlink` 对目录报 EPERM，只在失败后以 `lstat` 复核是否目录，复核只影响失败分类 |
| D3 | `IoErrorReason` 加 `AlreadyExists`、`NotSeekable`，IoErrorKind 不变 | 用户裁定 | EEXIST（含 `File.create`、不替换改名、`Directory.create`／`createAll` 遇到已存在的对象）为 Other/AlreadyExists；ESPIPE 为 Other/NotSeekable |
| D4 | `File.rename(from, to, replace: Boolean)` 单函数 | 推荐 B1-2 | 调用处显式写出覆盖策略 |
| D5 | `File.create(path): Result<FileSink, IoError>` 新函数 | 推荐 B1-5 | `O_WRONLY｜O_CREAT｜O_EXCL｜O_CLOEXEC`，0666 受 umask 约束；已存在（含悬空链接）即失败，失败不留下文件；`File.sink` 签名不变 |
| D6 | 不提供 `Directory.remove`、递归删除、复制、链接创建、权限参数、跨文件系统移动 | 推荐 B1-6 | 跨文件系统改名 EXDEV 为 Other，不做复制＋删除 |
| D7 | 定位读为 `FileSource.readAt(offset, maxBytes)`（pread），不移动 `read` 的读取位置 | 推荐 B2-1 | 负 offset、负 maxBytes 为 InvalidInput；maxBytes 为 0 返回空数组且不访问宿主；offset 处或之后没有字节返回 null（含越过末尾，推荐 B2-4）；单次不超过 1 MiB，不循环读满（推荐 B2-5）；offset + maxBytes 超出 Long 时按可表示范围截短 |
| D8 | `FileSink.sync()`（fsync）与 readAt 同批；`writeAt`、`truncate`、`seek` 暂不做 | 推荐 B2-2 | 同步打开时的同一对象，路径之后被改名或替换也不影响；不同步父目录，不承诺掉电语义 |
| D9 | 改名失败时 IoError 的 `path` 是 from | 默认 | 两条路径只能带一条；from 含 NUL 时报 from，to 含 NUL 时报 to（InvalidInput） |
| D10 | 目标是非空目录为 Other，描述 "destination is a non-empty directory" | 默认 | 宿主报 ENOTEMPTY，或替换模式下 POSIX 允许的 EEXIST，统一为内部码 -23，原因 Unspecified（替换模式的 EEXIST 不表示「目标已存在」） |

### 3.2 公开表面

| 接口 | 合同 |
|---|---|
| `enum class IoErrorReason { …, AlreadyExists, NotSeekable }` | D3；SPEC-1597 D5：穷尽 `when` 应保留 else 分支 |
| `File.remove(path: String): Result<Unit, IoError>` | D2；末段链接删链接本身；硬链接只删这个名字；目录为 Other "path is a directory"、原因 Unspecified |
| `File.rename(from: String, to: String, replace: Boolean): Result<Unit, IoError>` | D1、D2、D4、D9、D10；链接按自身移动；已打开的句柄不受影响 |
| `File.create(path: String): Result<FileSink, IoError>` | D5 |
| `FileSource.readAt(offset: Long, maxBytes: Int): Result<Array<UByte>?, IoError>` | D7；不可定位对象为 Other/NotSeekable |
| `FileSink.sync(): Result<Unit, IoError>` | D8 |

### 3.3 宿主码（在 SPEC-1597 §3.3 表上追加）

| errno／情形 | 内部码 | 分类 | 原因 |
|---|---|---|---|
| EEXIST | -19 | Other | AlreadyExists |
| ESPIPE | -20 | Other | NotSeekable |
| 不替换改名：ENOSYS、ENOTSUP、EOPNOTSUPP | -21 | Other | Unspecified |
| 不替换改名：EINVAL（文件系统不支持，或把目录移进自身，宿主不区分） | -22 | Other | Unspecified |
| 改名目标是非空目录（D10） | -23 | Other | Unspecified |
| 删除目标是目录（Linux EISDIR；macOS EPERM 且复核为目录） | -11 | Other | Unspecified |
| 目录创建遇到已存在的对象（S3 的 -12／-13） | 不变 | Other | AlreadyExists |

## 4. 非目标

- D6 所列操作；`FileSink.writeAt`、`truncate`、`FileSource.seek`；事务、掉电安全、mmap、通用原始描述符、异步 I/O。
- 「宿主不支持不替换改名」的独立原因（本片为 Unspecified，只有描述文字；需要时另议）。
- 改变 `File.sink`、`File.writeBytes` 等既有写入的覆盖语义。

## 5. 验收标准

### 5.1 仓库内测试（Linux 本地；macOS 由 CI）

- [x] runtime 驱动 `mutation_tests`（unlink、rename、不替换改名、fstatat、fsync、pread 改名为注入桩）：删除 EINTR 重试；Linux 真实目录 EISDIR 为 -11；注入 EPERM 时复核为目录才报 -11，普通文件或复核失败仍为 -2，EISDIR、EACCES 不复核；末段链接只删链接。替换改名 EINTR 重试，ENOTEMPTY／EEXIST 为 -23，EXDEV、EINVAL 为 -5；不替换改名核对 syscall 号、AT_FDCWD 与 RENAME_NOREPLACE，目标已存在 -19 且不动目标，目录放行且不调用 stat，ENOSYS、ENOTSUP、EOPNOTSUPP 为 -21 且不回退调用 rename，EINVAL 为 -22。`handle_sync` EINTR 重试、EIO／ENOSPC 为 -5、EBADF 与已关闭为 -18。`read_at` 传入偏移、不移动共享位置、短读原样交付、末尾与越过末尾为 -7、EINTR 重试、ESPIPE 与真实管道为 -20、已关闭为 -18。排他打开已存在与悬空链接为 -19 且不创建链接目标。
- [x] `native_cli io_file_mutation`（两种入口，每次运行后由测试检查目录与文件字节）：删除普通文件、指向目录的链接、悬空链接、硬链接的一个名字（另一名字内容与链接数正确）；目录、缺失、父段不是目录、NUL 各自失败且无副作用。改名不替换成功、目标已存在（普通文件与悬空链接）为 AlreadyExists 且目标不变、替换成功、目录改名、目录替换空目录成功、替换非空目录失败、链接按自身移动、缺失、父路径缺失、两侧 NUL；失败时 path 为 from（to 含 NUL 时为 to）。排他创建已存在与悬空链接为 AlreadyExists 且不写穿；打开后把路径改名，写入与 `sync` 仍作用于同一文件。readAt 不移动 read 的位置、短读、越过末尾与 Long 上限为 null、零上限空数组、负参数 InvalidInput、打开后删除并重建路径仍读原对象、经 `/dev/stdin` 打开的管道为 NotSeekable 且之后仍可顺序读。
- [x] `io_error_reasons` 的目录创建已存在两例改为 AlreadyExists；既有 `io_` 与 `std_errors_display` 回归不退化。

### 5.2 真实程序（Koven-Benchmarks PR #2 头 `aa8a263`，Linux x86_64）

程序补丁只作验收证据，不提交到本仓库。结果见 §10。

- [x] WAL（beanstalkd 复写，对照 beanstalkd `25085c5f`）：以 `File.remove` 回收不再被活任务引用的旧段前缀（同上游，只收前缀、不收当前段）。v7 交替与单写端四组各七代，每代只留 2 段、最后 1 段，与上游一致；改前的 Koven 在第 3 代仍留两段旧段。Koven 自己回收第 1 段后留下的孤立删除记录，两个读取端都接受；上游写出的已回收前缀与迁移后缀由 Koven 读取，保留段逐字节不变。
- [x] bbolt（对照 bbolt `eeed89ec` CLI）：输出改为排他创建。8 条写出命令与改前逐字节一致（compact 的结果改前改后都与 Go 不同，其余 3 条流与 Go 一致）；已存在、悬空链接、指向他处的链接、目录、FIFO 五种冲突以 output exists 拒绝且无副作用，去掉程序自己的检查、只靠 `File.create` 时同样拒绝；改前的程序去掉检查后全部写穿、报错或阻塞。
- [x] pigz：非强制输出与 `--bytes-to` 改为排他创建（`-f` 仍截断）。`gzip_checks.py` 的 28 项冲突、11 项直接与透传全部通过；五种冲突在两种输出方式下同上。
- [x] xsv（对照 xsv `2b4cbaa0`）：count／frequency 只以 readAt 读索引末尾。文件用例 31/31、分块目录 11/11、索引时间与畸形拆分、频次与索引 51/51、分块（长文件名 20/20、写入副作用 14/14）一致；68 MB 索引（超过原 64 MiB 整读上限）计数与上游一致。
- [ ] WAL 的 v5 写端（beanstalkd 1.4.6）与依赖它的进程中断套件：1.4.6 需要 libevent 1.x，本环境不能构建，未运行。

## 6. 技术方案与边界

- runtime：`file/mutation.rs` 定义 `koven.file.remove`、`koven.file.rename`、`koven.file.handle_sync`；`file/source.rs` 的分块读取抽出共用体，新增 `koven.file.read_at`（pread）；`file/sink.rs` 的打开模式 2 为排他创建；`classify` 追加 EEXIST、ESPIPE。
- 前端：新原语 `fileRemove(path)`、`fileRename(from, to, replace)`、`fileSourceReadAt(handle, offset, maxBytes)`、`fileHandleSync(handle)`，只授权给 file 源，符号追加在末尾。
- SSA：`FileCall::Remove`、`Rename`（第二条 String 路径借用 `target`，按 path、target、bytes、凭据的顺序列入借用）、`SourceReadAt`、`HandleSync`；verifier 对两条路径都要求共享 String 借用，所有权检查对两条路径都要求 String 视图。
- 标准源：`path.ko` 的两个新 case；`file.ko` 的 `hostReason`、`hostOtherDescription`、五个新接口与目录创建原因。

## 7. 实施计划

1. [x] runtime 与注入测试
2. [x] 前端／SSA 接线
3. [x] 标准源表面与端到端测试
4. [x] 真实程序验收 → §5.2、§10
5. [x] Guide 13／15 与 v0.110 启用

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 实现、测试、Guide v0.110 与本 Spec | `feat(std): 删除、改名、排他创建与同句柄定位读和 sync (SPEC-1598)` |

## 9. 未决问题

- 无。D1–D3 已裁定；D4–D8 按草案推荐执行；D9、D10 为默认决策，列在 PR 说明供审查。

## 10. 验证记录

Linux x86_64（root），基于 main `eb62755ab`。macOS ARM64 只由 CI 覆盖（含 `renamex_np` 与目录 EPERM 的真实路径）。

- 仓库内：`mutation_tests` 1/1；`native_cli` 的 `io_`、`std_errors`、`system_`、`environment` 87/87（含 `io_file_mutation` 4 项两种入口）；codegen 文件相关 59/59；frontend lib 1389/1389；clippy 无告警；check_docs 与 test_check_docs 41/41 通过。
- 真实程序：见 §5.2；收据与补丁在项目文件 `koven/reviews/2027-01-01-io-s4b-acceptance/`（不在本仓库）。
