# SPEC-1595: IO-S3 文件元数据与目录创建

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：实施或评审 IO-S3（`File.metadata`、已打开流的 `metadata()`、`Directory.create`／`createAll`）时 · **唯一真源**：本片范围、五项已裁定决策、双平台验收例与实测结果；语义以 Guide 13 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-IO-S3` |
| 所属 Phase | 2–5 |
| 语言规范 | [Guide 13 文件元数据与目录创建](../../guide/13-program-runtime-standard-library.md#文件元数据与目录创建)、[Guide 15 v0.108 启用边界](../../guide/15-conformance-and-staging.md#v0108-启用边界)；基于 v0.107 的[Guide 13 便利文件读写](../../guide/13-program-runtime-standard-library.md#便利文件读写)、[文件读取流](../../guide/13-program-runtime-standard-library.md#文件读取流-filesource-与标准输入原始字节)；启用 Guide v0.108 |
| 批准依据 | 2026-12-31 Feick 对 [IO-S3 论证](../../proposals/io-s3-metadata-and-directories.md) §4 五项的裁定（见 §3.1）；同日用户审查 PR #1030 提出四项 P2 并确认 `createAll` 复核用 `stat`，要求写入草案后合入再启动实现 |
| 前置 Spec | [SPEC-1593](1593-file-sink.md)、[SPEC-1594](1594-file-source-and-host-info.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend` 文件原语授权；`lang-codegen` SSA 文件调用与文件 runtime；`lang-std` `koven/io/file.ko`；Guide 13、15 |
| 语言语义变更 | 否（只增加标准库 API，不改语法与类型规则） |

## 1. Goal

完成后，Koven 程序不经宿主脚本即可查询路径或已打开流的文件种类、大小与修改时间，并能创建单级目录或整条目录路径，
xsv index／partition 与 wc 去掉现有绕路。

## 2. 背景

《Koven V1 独立标准库能力开发交接》§5 把元数据与目录创建列为 IO-S3。SPEC-1594 交付的 `StreamInfo` 只覆盖标准流，
`Directory.list` 只给条目种类与普通文件大小，都不能回答「这个路径是否比那个新」「这个已打开的文件有多大」。
接口与宿主映射的论证见 [IO-S3 论证](../../proposals/io-s3-metadata-and-directories.md)；本 Spec 把用户的五项裁定写成合同。

## 3. 范围与需求

### 3.1 已裁定决策

| # | 裁定 | 合同 |
|---|---|---|
| R1 | 修改时间为 `Long?`，纪元纳秒，字段名 `modifiedTimeNanos` | 允许负值（1970 年以前）。宿主不提供时间，或 `秒 × 10⁹ + 纳秒` 的最终结果超出 Long 可表达范围时返回 null；换算在宽整数上完成乘加、最后检查范围（§3.4），禁止溢出回绕。`koven.io` 不依赖 `koven.time`／`koven.math` |
| R2 | 「已存在」归 `IoErrorKind.Other` | 不新增枚举 case，保持 V1 已有 `when` 的穷尽性；`IoError.description` 明确写出已存在（如 `"already exists"`、`"already exists and is not a directory"`）。错误字符串不是可编程判断的合同，Guide 写明不要匹配它 |
| R3 | `Directory.create` 已存在即失败；`createAll` 仅在已存在对象确实是目录时成功 | 普通文件、其他非目录对象、非目录的父节点都失败。并发创建时，每次 EEXIST 之后用 `stat` 复核对象类型再判定：跟随软链接，指向目录的链接算成功（同 `mkdir -p`），指向普通文件的链接与悬空链接仍失败；复核不消除路径竞态，也不承诺消除。不承诺多级创建失败后回滚已建成的上级目录 |
| R4 | 权限位与所有者暂缓 | 新目录按宿主默认 0777 受 umask 约束；本批不增加元数据的权限、所有者字段，也不提供权限修改 API |
| R5 | 已打开流的 `metadata()` 进入首批 | 对打开时得到的描述符做 `fstat`，只读借用接收者，不移动读写位置，不按路径重新查找。大小表示宿主此刻看到的文件状态，不承诺包含尚未 flush 的缓冲写入 |

### 3.2 公开表面（实现时以此为准）

| 接口 | 合同 |
|---|---|
| `File.metadata(path: String): Result<FileMetadata, IoError>` | `stat`，跟随末段链接，与便利文件读写一致 |
| `File.linkMetadata(path: String): Result<FileMetadata, IoError>` | `lstat`，末段是链接时 kind 为 Symlink |
| `FileSource.metadata()`、`FileSink.metadata()`：`Result<FileMetadata, IoError>` | R5 |
| `class FileMetadata(kind: DirectoryEntryKind, size: Long?, modifiedTimeNanos: Long?)` | 普通 MoveOnly class，同 `DirectoryEntry`；size 只对 File 有值；无权限、所有者字段（R4） |
| `File.isSameFile(a: String, b: String): Result<Boolean, IoError>` | 两次 `stat` 比较 `(st_dev, st_ino)`，不公开 inode 数字；检查与查询顺序见 §3.5 |
| `Directory.create(path: String): Result<Unit, IoError>` | 单级 `mkdir(path, 0777)`；R2、R3、R4 |
| `Directory.createAll(path: String): Result<Unit, IoError>` | 逐级 `mkdir`；R2、R3、R4 |

路径检查顺序（NUL 为 InvalidInput 且不访问宿主，空路径交给宿主）与宿主原因表沿用便利文件读写。
`operation` 分别为 `"File.metadata"`、`"File.linkMetadata"`、`"FileSource.metadata"`、`"FileSink.metadata"`、
`"File.isSameFile"`、`"Directory.create"`、`"Directory.createAll"`。

### 3.3 `createAll` 判定顺序（R3）

1. 路径含 NUL 时返回 InvalidInput，不访问宿主。
2. 空路径不切分，直接对空路径调用一次 `mkdir`，宿主返回 ENOENT，结果为 NotFound；逐级遍历不得因为没有任何一级而直接成功。
3. 其余路径按 `/` 切分，去掉重复分隔与末尾分隔；绝对路径从根开始，相对路径从当前目录开始。切分后没有剩余段的绝对路径
   （`/`、`//`）视为根目录本身：对 `/` 调用一次 `mkdir`，得 EEXIST 后按下一步复核为目录，结果 Ok。`.` 与 `..` 作为普通段交给宿主。
4. 对每一级前缀调用 `mkdir`，EINTR 重试：
   - 成功：继续下一级。
   - EEXIST：对同一前缀做一次 `stat`（跟随链接，与 `File.metadata` 默认一致）。是目录则继续；不是目录返回
     `Other` 与 `"already exists and is not a directory"`；`stat` 本身失败（对象在 EEXIST 之后被删除或替换）按宿主原因表
     分类返回，不重试 `mkdir`。
   - 其他错误：按宿主原因表分类返回（ENOTDIR、ENOENT 为 NotFound，EACCES 为 PermissionDenied）。
5. 失败时已建成的上级目录保留，不回滚，也不报告建到哪一级。

`Directory.create` 只做最后一级的 `mkdir`（NUL 与空路径同第 1、2 步；`create("/")` 得 EEXIST）；EEXIST 不论对象类型都返回 `Other` 与 `"already exists"`，不再 `stat`。

### 3.4 修改时间换算（R1）

Linux 取 `st_mtim`，Darwin 取 `st_mtimespec`，字段偏移取自构建时 `libc`（同 `Directory.list` 取 `st_mode`）。
`tv_nsec` 不在 `0..999_999_999` 时返回 null。否则把 `tv_sec`（64 位）与 `tv_nsec` 扩展到 128 位整数，计算
`tv_sec × 1_000_000_000 + tv_nsec`（128 位内不会溢出），再检查结果是否落在 `Long.MIN_VALUE..Long.MAX_VALUE`：在范围内原样
返回，否则返回 null。中间乘积超出 64 位不等于最终结果超出 Long，因此不得逐步做 64 位溢出检查。边界：

| `tv_sec` | `tv_nsec` | 结果 |
|---|---|---|
| 9223372036 | 854775807 | `Long.MAX_VALUE` |
| 9223372036 | 854775808 | null |
| −9223372037 | 145224192 | `Long.MIN_VALUE`（中间乘积 −9223372037000000000 已超出 Long） |
| −9223372037 | 145224191 | null |
| 0 | 1_000_000_000 | null（纳秒越界） |
精度由文件系统决定，不承诺纳秒精度，也不承诺单调。可表示范围约为 1677-09-21 到 2262-04-11。

### 3.5 `File.isSameFile` 检查顺序

1. 先检查 `a` 再检查 `b` 是否含 NUL，任一含 NUL 即返回 InvalidInput，`path` 为含 NUL 的那个实参，不访问宿主。
2. 先 `stat(a)`，失败即按宿主原因表返回，`path` 为 `a`，不再查询 `b`。
3. 再 `stat(b)`，失败即按宿主原因表返回，`path` 为 `b`。
4. 两次都成功时比较 `(st_dev, st_ino)`；两次查询之间的路径竞态不消除，结果只表示两次查询各自看到的对象。

## 4. 非目标

- 权限位、所有者、访问时间、创建时间、扩展属性、ACL（R4 暂缓，其余不做）。
- 新的 `IoErrorKind` case（R2）。
- `koven.time.Instant` 转换（R1 不让 `koven.io` 依赖 time；如需要，另在 `koven.time` 一侧提供，不在本片）。
- 同句柄 sync、定位、截断、改名与删除（IO-S4）；递归遍历与通配展开。
- 失败回滚（R3）。

## 5. 验收标准

下表的用例都已实现，在 Linux 本地运行，macOS 由 CI 运行；结果见 §10。权限类用例在 root 下按 root 的期望（越权成功）断言。

### 5.1 目录创建（R3，双平台正负例）

| # | 用例 | Linux 期望 | macOS 期望 |
|---|---|---|---|
| C+1 | 父目录存在，`create("d")` | Ok；`d` 是目录 | 同 Linux |
| C+2 | 三级都不存在，`createAll("a/b/c")` | Ok；三级都是目录 | 同 Linux |
| C+3 | `d` 已是目录，`createAll("d")`；`createAll("d/")`、`createAll("d//")` | 都 Ok，`d` 内容不变 | 同 Linux |
| C+4 | `link` 是指向目录的软链接，`createAll("link/x")` 与 `createAll("link")` | 都 Ok；`x` 建在链接目标内 | 同 Linux；另测经 `/tmp`（Darwin 上是指向 `/private/tmp` 的链接）的绝对路径 |
| C+5 | 两个线程同时 `createAll("p/q/r")`，各重复 200 次（每次换新根） | 两边都 Ok | 同 Linux |
| C+6 | 已存在 `dir`，`createAll("DIR")` | Ok；新建 `DIR`（大小写敏感） | 默认 APFS 大小写不敏感：Ok，且不新建（`DIR` 与 `dir` 是同一目录）；大小写敏感卷上同 Linux |
| C−1 | `d` 已是目录，`create("d")` | Err(Other, "already exists")；`d` 内容不变 | 同 Linux |
| C−2 | `f` 是普通文件，`create("f")` 与 `createAll("f")` | 都 Err(Other)；前者 "already exists"，后者 "already exists and is not a directory"；文件内容不变 | 同 Linux |
| C−3 | `f` 是普通文件，`createAll("f/x/y")` | Err(Other, "already exists and is not a directory")；不建任何目录，`f` 不变 | 同 Linux |
| C−4 | `create("missing/x")`（父不存在） | Err(NotFound)；不建 `missing` | 同 Linux |
| C−5 | `a` 已建且权限 0555，`createAll("a/b/c")` | Err(PermissionDenied)；`a/b` 不存在 | 同 Linux |
| C−5b | 注入：`createAll("n/m/k")` 中第二级 `mkdir` 返回 EIO | Err(Other)；新建的 `n` 保留，`n/m` 不存在（不回滚） | 同 Linux |
| C−6 | 注入：`createAll` 在某级 EEXIST 之后、`stat` 之前，另一线程把该路径换成普通文件 | Err(Other, "already exists and is not a directory") | 同 Linux（注入点同一个 runtime 钩子） |
| C−7 | 注入：EEXIST 之后对象被删除，`stat` 得 ENOENT | Err(NotFound)，不重试 mkdir | 同 Linux |
| C−8 | `link` 是指向普通文件的软链接，`createAll("link")`；悬空链接 `dangling`，`createAll("dangling")` | 前者 Err(Other, "already exists and is not a directory")；后者 Err(NotFound)（`stat` 失败），都不改链接 | 同 Linux |
| C−9 | 路径含 NUL；空路径 `create("")`、`createAll("")` | InvalidInput 且不访问宿主；空路径都是 NotFound，不因零级遍历而成功 | 同 Linux |
| C+7 | `createAll("/")`、`createAll("//")`、`createAll(".")` | 都 Ok，不改动任何目录 | 同 Linux |
| C−11 | `create("/")` | Err(Other, "already exists") | 同 Linux |
| C−10 | umask 022 下新建目录 | 权限 0755；元数据不含权限字段（R4，只由宿主工具观察） | 同 Linux |

### 5.2 已打开流的 `metadata()`（R5，双平台正负例）

| # | 用例 | Linux 期望 | macOS 期望 |
|---|---|---|---|
| M+1 | 10 字节文件，`File.source` 后读 3 字节，再 `metadata()` | Ok(File, size 10)；随后读得第 4 字节起的内容（位置不变） | 同 Linux |
| M+2 | 打开后把原路径改名，再在原路径建一个 99 字节的新文件，`metadata()` | 仍报原文件的 size 10（不按路径查找） | 同 Linux |
| M+3 | 打开后 `unlink` 原路径，`metadata()` | Ok(File, size 10) | 同 Linux |
| M+4 | 打开后经另一个 `File.sink(append)` 追加 5 字节并 close，`metadata()` | size 15（反映宿主当前状态） | 同 Linux |
| M+5 | `FileSink` 截断打开，`writeBytes` 7 字节后不 flush 即 `metadata()` | size 等于测试宿主随后对同一路径 `stat` 得到的真实大小（当前实现无库缓冲，应为 7）；合同只承诺宿主已看到的大小 | 同 Linux |
| M+6 | `MutableMap<String, FileSource>` 中经 `borrow val source = sources.requireValue(key)` 调用 `metadata()` | 编译通过并运行 Ok（只读借用，不取出 owner） | 同 Linux |
| M+6b | 上例之后不 close，让 Map 离开作用域 | Map 析构逐个关闭读流；`/proc/self/fd` 泄漏为 0 | 同 Linux，用 `/dev/fd` 计数 |
| M+6c | `sources.remove(key)` 取回 owner，再 `own close()` | 编译通过，close 返回 Ok | 同 Linux |
| M−1b | 对 `borrow val source = sources.requireValue(key)` 调用 `source.close()` | compile-fail L0133（不能从借用绑定移出 owner） | 同 Linux |
| M+7 | `File.source("/dev/null")` 的 `metadata()` | Ok(Other, size null)，修改时间按宿主 | 同 Linux |
| M+8 | 修改时间为 1960-01-01 的文件（`touch -t 196001010000`） | `modifiedTimeNanos` 为负值，与 `stat` 一致 | 同 Linux |
| M−1 | `close()` 之后调用 `metadata()`；活动借用期间 close | compile-fail L0131；L0135 | 同 Linux |
| M−2 | 注入：`fstat` 失败（EIO） | Err(Other, operation `"FileSource.metadata"`, path 为打开时原路径)；读流仍可读取与关闭 | 同 Linux |
| M−3 | 注入：`tv_sec` 使乘加溢出 | `modifiedTimeNanos` 为 null，其余字段正常，不回绕 | 同 Linux |
| M−4 | 读流 `metadata()` 前后各读一次 | `/proc/self/fdinfo`（Linux）位置不因 metadata 改变 | 用 `lseek(fd, 0, SEEK_CUR)` 测试钩子核对（Darwin 无 fdinfo） |

### 5.3 其余

- [x] `File.metadata`／`linkMetadata`／`isSameFile` 的普通路径、链接、硬链接、目录、不存在路径各一例（双平台）；`isSameFile` 另测 `a` 含 NUL、`b` 含 NUL、`a` 不存在（不查 `b`）、`b` 不存在四例，核对 `path` 归属（§3.5）。
- [x] 修改时间换算：§3.4 边界表五行全部作为 runtime 单元测试。
- [x] 隐私：`FileMetadata` 无公开构造器以外的可变入口；`isSameFile` 不暴露 inode（L0080 名称不可见）。
- [x] 不加载 `koven.time`／`koven.math`（R1）：`file.ko` 不新增 import，按需加载表不变，只导入 `koven.io` 的程序加载集合与 SPEC-1594 相同。
- [x] Guide 13 新增「文件元数据与目录创建」小节，写明 R2 的「不要匹配错误字符串」；Guide 15 v0.108 启用边界。
- [x] Architecture 已更新为实现后的事实。
- [x] 表面语法增量门禁：N/A（不改语法）。

## 6. 技术方案与边界

沿用 SPEC-1594 的分层：前端新增文件原语并只授权给 file 源；SSA `FileCall` 新变体；runtime 在
`llvm/runtime/file/` 新增 `metadata.rs`（`stat`／`lstat`／`fstat` 解码为与 `StreamInfo` 同形的打包结果）与
`directory_create.rs`（`mkdir` 与 3.3 的逐级判定）。修改时间的溢出检查在 runtime 内完成，Koven 侧只见 `Long?`。
C−5b、C−6、C−7、M−2、M−3 需要 runtime 测试钩子注入宿主结果，钩子只在测试构建可见。

## 7. 实施计划

1. [x] 前端原语与授权 → 验证：frontend 文件原语与隐私测试
2. [x] runtime `fstat`／`stat`／`lstat` 解码与时间换算 → 验证：M+1–M+8、M−1–M−4 与 §3.4 边界表
3. [x] `mkdir` 与 `createAll` 判定 → 验证：C+1–C+7、C−1–C−11（含 C−5b）
4. [x] `file.ko` 公开表面 → 验证：§5.3
5. [x] Guide 13／15、Architecture、Spec 验收记录 → 验证：check_docs

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 本草案与论证页状态 | `docs(spec): IO-S3 元数据与目录创建合同草案 (SPEC-1595)` |
| 2 | 实现、测试与 Guide v0.108 | `feat(std): 文件元数据与目录创建 (SPEC-1595)` |

## 9. 未决问题

- 无。`createAll` 复核用 `stat` 已于 2026-12-31 由用户在 PR #1030 审查中确认（见 R3）。

## 10. 验证记录

Linux x86_64（root），debug `kovenc`，基于 main `6f7825249`。macOS ARM64 只由 CI 覆盖；权限用例在 root 下按越权成功断言，非 root 的 PermissionDenied 由 CI 覆盖。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `cargo test -p lang-codegen --lib runtime::file::metadata`：§3.4 边界表五行另加 1960 与 `INT64_MAX` 秒、EINTR、描述符位置不变、改名与删除后 fstat、C+1–C+7、C−1–C−11、C−5b、C−6、C−7 | 1/1 | 注入桩改名 `fstatat`／`fstat`／`mkdir` |
| `cargo test -p lang-cli --test native_cli io_metadata`：路径元数据与 isSameFile、读写流 metadata（含 M+5 对比宿主大小、M+6–M+6c 与描述符泄漏 0）、改名与删除、目录创建（umask 027 为 0750、大小写不敏感卷）、两进程并发 createAll、编译期 L0131／L0133／L0164 | 6/6，两种入口 | C+5 用两个并发进程代替线程 |
| `cargo test -p lang-cli --test native_cli io_` | 66/66 | |
| `cargo test -p lang-frontend --lib` | 1383 通过 | |
| `cargo test -p lang-codegen --lib` | 4600 通过 | |
| `cargo test -p lang-cli --bin kovenc`、`standard_sources`、`lang-std` | 105、21、1 通过 | |
| 离线内核 `scripts/loan_kernel/phase2_replay` | 全部通过 | |
| `cargo clippy`（frontend、codegen、cli，all-targets）、`cargo fmt --check`、`scripts/check_docs.py` | 干净 | |
