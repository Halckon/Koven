# SPEC-1598: IO-S4B 文件路径操作、同一句柄读写与 #1052 File 部分的审查修复

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：实施或评审 IO-S4B 与 #1052 的 File 部分（删除、改名、排他创建、定位读、sync、符号链接、FileId、FileMapping、Path 词法查询与八个原因）时 · **唯一真源**：本片范围、已裁定与默认决策、验收例与实测结果；语义以 Guide 13 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-IO-S4B` |
| 所属 Phase | 2–5 |
| 语言规范 | [Guide 13 文件删除、改名与排他创建](../../guide/13-program-runtime-standard-library.md#文件元数据与目录创建)、[Guide 15 v0.110 启用边界](../../guide/15-conformance-and-staging.md#v0110-启用边界)；启用 Guide v0.110 |
| 批准依据 | 2027-01-01 Feick 上传《Koven V1 独立标准库／系统能力交接清单（2027-01-01）》§4 B1／B2，同日裁定 B1、B2 草案（D1–D3）；2027-01-02 #1052 先行合入同批 API 后，Feick 要求「review 一下已经实现的，如果当前还有用的，或者有问题的，就合入或者修复一下」 |
| 前置 Spec | [SPEC-1593](1593-file-sink.md)、[SPEC-1594](1594-file-source-and-host-info.md)、[SPEC-1595](1595-io-s3-file-metadata-and-directories.md)、[SPEC-1597](1597-io-s4a-error-reasons-and-awaitable-stdin.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend` 文件原语（FileMapping 两个原语删去、切片原语改为借用凭据）；`lang-codegen` 文件 SSA、runtime（mutate、mapping）；`lang-std` `koven/io/file.ko`；Guide 13、15 |
| 语言语义变更 | 否（不改语法与类型规则）；#1052 已给 `IoErrorReason` 增加八个 case（SPEC-1597 D5 已预告）；本片把目录创建已存在、读流与映射打开目录的原因改为 AlreadyExists／IsDirectory，`FileMapping` 的构造器改为要求私有释放凭据 |

## 1. Goal

完成后，Koven 程序能按路径删除一个非目录条目、原子改名（可选择不替换已存在的目标）、排他创建输出文件，能对打开时的同一对象做定位读与 fsync，并有符号链接读写、文件身份、只读切片读取与 Path 词法查询；
这些能力写入 Guide，原因稳定一致，且任何用户代码都不能借标准库类型触达宿主内存。

## 2. 背景

交接清单 §4 记录：WAL（beanstalkd 复写）旧段回收没有删除 API；bbolt 与 pigz 的输出冲突保护靠检查，检查后出现的同名对象仍会被写穿；xsv 的索引侧车只为读末尾 8 字节就整份读入。
本线按 D1–D3 实现并验收后，#1052（`376239548`）以另一实现先行合入同批 API 及更多能力（STD-PATH、STD-ID、STD-ERR、STD-MAP、readLink、createSymbolicLink），但没有写入 Guide。
本片审查 #1052 的 File 部分，保留其已在 main 上的公开选择（内部码、改名错误路径），修复发现的问题并补 Guide。Process 与 Terminal 由 System 线审查。

## 3. 范围与需求

### 3.1 决策

| # | 决策 | 来源 | 合同 |
|---|---|---|---|
| D1 | 不替换改名在宿主或文件系统不支持时明确失败 | 用户裁定 B1-3 | 不做非原子降级，不提高运行门槛。Linux 经 `syscall(SYS_renameat2, …, RENAME_NOREPLACE)`（整数实参按 64 位传入），macOS `renamex_np(RENAME_EXCL)`；ENOSYS、ENOTSUP、EOPNOTSUPP 为 -27，EINVAL 为 -28，均为 Other、原因 Unspecified，描述说明不受支持或被拒绝，不回退调用 rename |
| D2 | `remove` 严格拒绝目录；`rename` 采用宿主原子改名，允许目录 | 用户裁定 B1-4 | `rename` 不先 stat。Linux 目录报 EISDIR；macOS 报 EPERM，只在失败后以不跟随链接的 fstatat 复核，是目录才报 IsDirectory |
| D3 | 原因 AlreadyExists、NotSeekable 加入，IoErrorKind 不变 | 用户裁定 | #1052 另加 IsDirectory、NoSpace、ReadOnlyFilesystem、CrossDevice、DirectoryNotEmpty、BrokenPipe，保留 |
| D4 | 保留 #1052 的内部码（-19 ESPIPE、-20 EEXIST、-21..-26）与改名错误 `path` 为 to | 已在 main | 本线原先的默认（path 为 from）不再采用，避免改动已合入的公开行为 |
| D5 | `FileMapping` 不可伪造、无宿主地址 | 审查修复（P1） | #1052 的 `FileMapping(slot: Long, path)` 可由用户代码构造，`FileMapping(4096L, "x").size()` 使进程 SIGSEGV；改为 `FileMapping(handle: FileHandle, length: Long, path)`，描述符由私有释放凭据持有（析构或 close 至多关闭一次，也不再泄漏），切片以 pread 读满，不调用 mmap（交接清单 §4「不引入 mmap」），外部截断返回 Other 而非 SIGBUS；公开方法与签名不变 |
| D6 | 目录创建已存在为 AlreadyExists，读流与映射打开目录为 IsDirectory | 审查修复 | 与 `File.create`、`File.readText` 等同类失败的原因一致 |
| D7 | `readAt` 的 offset 接近 Long 上限时 runtime 把读取长度截到可表示范围内再询问宿主（offset 为上限时以 0 字节询问） | 审查修复 | #1052 此时把宿主 EINVAL 报为 Other；不可定位对象仍先报 NotSeekable，可定位对象在上限处为 null（#1059 私审 P2） |
| D8 | 删除与改名 EINTR 重试 | 审查修复 | 与 sync、pread 一致 |
| D9 | 不提供目录删除、递归、复制、权限参数、跨文件系统移动、同句柄定位写、截断与 seek | 推荐 B1-6、B2-2 | EXDEV 为 Other/CrossDevice |

### 3.2 公开表面（均在 main 上已存在，本片写入 Guide 13）

| 接口 | 合同 |
|---|---|
| `File.remove`、`File.rename(from, to, replace)`、`File.create` | D1、D2、D4、D8 |
| `FileSource.readAt(offset, maxBytes)`、`FileSink.sync()` | D7；不可定位对象为 Other/NotSeekable |
| `File.readLink`、`File.createSymbolicLink`、`FileId`、`File.fileId`／`linkFileId`、`FileSource.fileId()`／`FileSink.fileId()` | #1052 原样 |
| `File.mapping`、`FileMapping.size()`／`readSlice`／`close` | D5 |
| `Path.isAbsolute`／`parent`／`fileName`／`extension` | #1052 原样，纯词法 |

### 3.3 宿主码（在 SPEC-1597 §3.3 表上追加）

| errno／情形 | 内部码 | 分类 | 原因 |
|---|---|---|---|
| ESPIPE／EEXIST／EISDIR／ENOSPC／EROFS／EXDEV／ENOTEMPTY／EPIPE | -19／-20／-21／-22／-23／-24／-25／-26 | Other | 同名原因 |
| 删除目标是目录（macOS EPERM 且复核为目录） | -21 | Other | IsDirectory |
| 替换改名遇到 EEXIST（POSIX 允许用于非空目录目标） | -25 | Other | DirectoryNotEmpty |
| 不替换改名：ENOSYS、ENOTSUP、EOPNOTSUPP／EINVAL | -27／-28 | Other | Unspecified |
| 映射切片读不满（文件打开后变短） | -7 | Other | Unspecified |

## 4. 非目标

- D9 所列操作；事务、掉电安全、mmap、通用原始描述符、异步 I/O。
- Process、Terminal（System 线）。

## 5. 验收标准

### 5.1 仓库内测试（Linux 本地；macOS 由 CI）

- [x] runtime 驱动 `mutate_tests`（unlink、rename、不替换改名、fstatat、fsync、pread 改名为注入桩）：删除 EINTR 重试、Linux 目录 -21、注入 EPERM 时复核为目录才报 -21、EISDIR 与 EACCES 不复核；替换改名 EINTR 重试、ENOTEMPTY 与 EEXIST 为 -25、EXDEV 为 -24；不替换改名核对 syscall 号、AT_FDCWD 与标志，已存在 -20 且不动目标、目录放行且不调用 stat、ENOSYS 等为 -27 且不回退、EINVAL 为 -28；sync EINTR 重试、ENOSPC -22、EBADF -18；定位读不移动位置、短读原样交付、EOF -7、ESPIPE 与真实管道 -19，offset 为上限时以 0 字节询问宿主、近上限时截短请求长度，管道在上限处仍为 -19；映射切片逐字节短读也读满、变短为 -7、EINTR 重试、已关闭为 -18；排他创建已存在与悬空链接为 -20。
- [x] `native_cli`：`io_mapping` 新增用户代码伪造 `FileMapping` 编译失败两例（核对 L0121 与「expected FileHandle, found Long」诊断）与未 close 的映射重复 3000 次、前后 `/dev/fd` 条目数不变；`io_read_at_sync` 新增普通文件 Long 上限两例为 null、FIFO 同样两例仍为 NotSeekable；`io_error_reasons` 的目录创建已存在与读流打开目录改为新原因；其余 #1052 与既有 `io_`、`std_errors`、`sys_`、`environment` 回归不退化。

### 5.2 真实程序（Koven-Benchmarks PR #2 头 `aa8a263`，Linux x86_64）

程序补丁只作验收证据，不提交到本仓库。结果见 §10。

- [x] WAL（对照 beanstalkd `25085c5f`）：以 `File.remove` 回收旧段前缀，v7 交替与单写端四组各七代的段数与上游一致。
- [x] bbolt（对照 bbolt `eeed89ec` CLI）与 pigz：输出改为 `File.create`，既有输出逐字节不变，五种冲突只靠 `File.create` 也拒绝且无副作用；`gzip_checks.py` 全部通过。
- [x] xsv（对照 xsv `2b4cbaa0`）：count／frequency 只以 readAt 读索引末尾，各用例与上游一致，68 MB 索引计数一致。
- [ ] WAL 的 v5 写端（beanstalkd 1.4.6）与依赖它的进程中断套件：需要 libevent 1.x，本环境不能构建，未运行。

## 6. 技术方案与边界

- runtime：`file/mutate.rs` 的 remove、rename 换为带 EINTR 重试与复核的实现；`file/mapping.rs` 打开后返回描述符，切片为 pread 循环；`mapping_size`、`mapping_close` 删去。
- 前端与 SSA：`fileMappingSize`、`fileMappingClose` 删去；`fileMappingReadSlice(handle: FileHandle, offset, count)` 改为共享借用凭据，verifier 与适配层按 `SourceReadAt` 处理。
- 标准源：`file.ko` 的 FileMapping、`readAt` 截短、两处 IsDirectory、目录创建 AlreadyExists 与 -27／-28 描述。

## 7. 实施计划

1. [x] 审查 #1052 的 File 部分（Linux 测试、边界探针）
2. [x] 修复与测试
3. [x] 真实程序复验 → §5.2、§10
4. [x] Guide 13／15 与 v0.110 启用

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 修复、测试、Guide v0.110 与本 Spec | `fix(std): FileMapping 不可伪造并补齐 #1052 File 部分的原因与文档 (SPEC-1598)` |

## 9. 未决问题

- FileMapping 是否保留为公开 API（交接清单 §4 不引入 mmap；现为 pread 实现，与 readAt 能力重叠），留给用户决定。

## 10. 验证记录

Linux x86_64（root），基于 main `ea8f96a89`。macOS ARM64 只由 CI 覆盖（含 `renamex_np` 与目录 EPERM 的真实路径）。

- 审查前 main：`native_cli` io/std_errors/sys_other 100/100，file runtime 7/7；探针发现 D5–D7。
- 修复后：`mutate_tests` 1/1 与 file runtime 8/8；`native_cli` 的 `io_`、`std_errors`、`sys_`、`environment` 全部通过（见 PR #1059，含伪造、Long 上限、析构与映射后截短用例）；codegen 文件与 verifier 198/198；frontend lib 1389/1389；clippy 无告警；check_docs 与 test_check_docs 41/41 通过。
- 真实程序（修复后 release 编译器）：WAL 四组七代段数与 beanstalkd 一致；bbolt 8 条输出与改前逐字节一致、冲突 20 例均拒绝；pigz 冲突 20 例拒绝、`gzip_checks.py` 28 项冲突与 11 项直接通过；xsv 31/31、11/11、51/51、分块（20/20、14/14）与 68 MB 索引计数一致。
- 真实程序：见 §5.2；收据与补丁在项目文件 `koven/reviews/2027-01-01-io-s4b-acceptance/`（不在本仓库）。
