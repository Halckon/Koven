# SPEC-0960：koven.io.Directory.list

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `koven.io.Directory`、`DirectoryEntry`、`directoryLoad` 原语或其宿主 helper 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（标准源授权）、4/5（native 目录枚举） |
| 语言规范 | [Guide 13 同步 IO 与资源责任](../../guide/13-program-runtime-standard-library.md#同步-io-与资源责任)；错误归类与 kind 类型名待随 Guide v0.83 启用（见下文“Guide 草稿”） |
| 路线图 | [L6](../../roadmap/by-stage.md#p4-文本与-io) |
| 前置 | [SPEC-0926](../../archive/specs/0926-file-io.md)、[SPEC-0942](0942-stdin-read-line.md)、[SPEC-0946](0946-nullable-scalar-class-field.md) |

## 背景

Guide 13 已列出 `Directory.list(path: String, maxEntries: Int): Result<Array<DirectoryEntry>, IoError>`：
非递归，排除 `.` 与 `..`，超过显式非负上限报错，结果无顺序保证；DirectoryEntry 有 owned name、
kind（File／Directory／Symlink／Other）与 `size: Long?`，读取元信息不跟随链接，条目消失、不可读或
名字不可表示时整个调用失败。但 kind 的类型名、错误归类、`operation`／`path` 都没有写明，
`lang-std` 也没有实现。

## 用户决定（2026-12-14）

1. 新增公开 `enum class DirectoryEntryKind { File, Directory, Symlink, Other }`。
   `DirectoryEntry(name: String, kind: DirectoryEntryKind, size: Long?)` 是普通 MoveOnly class，
   字段公开只读，构造器公开（同 IoError 先例）；“size 只对普通文件存在”只由 `Directory.list` 保证。
2. 错误归类：
   - maxEntries 为负报 InvalidInput，不访问宿主；
   - 条目数超过上限报 LimitExceeded，不计 `.`、`..`，恰好等于上限合法；
   - 文件名不是严格 UTF-8 报 InvalidEncoding；
   - 宿主其余错误按[便利文件读写](../../guide/13-program-runtime-standard-library.md#便利文件读写)的宿主原因表
     分类，ENOTDIR 归 NotFound，EINTR 重试；
   - 宿主报告负的 st_size 归 Other。
3. `operation = "Directory.list"`，`path` 一律独立持有调用者传入的目录路径（含条目级错误）。
4. 检查顺序：path 含 NUL（InvalidInput）→ maxEntries 为负（InvalidInput）→ 宿主错误或超上限
   （按宿主枚举顺序首个失败生效）→ 非法 UTF-8 名字（InvalidEncoding）。结果无序，因此多个错误同时
   存在时报告哪一个跨运行不确定。
5. Guide 版本：v0.83 在 [#839](https://github.com/Halckon/koven/pull/839)（v0.82）合入 main 后另行启用；
   本分支先交付实现与测试，Guide 正文暂存于下文草稿。

## Guide 草稿（待随 v0.83 搬入 Guide 13 与 Guide 02）

> `koven.io.DirectoryEntryKind` 公开四个 case：File、Directory、Symlink、Other。普通 MoveOnly class
> `DirectoryEntry(name: String, kind: DirectoryEntryKind, size: Long?)` 提供同名公开只读字段与普通构造器；
> “size 只对普通文件存在”只由 `Directory.list` 保证，用户构造的值不受此约束。
>
> `koven.io.Directory` 是显式导入的标准单例，`list` 以 Borrow 读取实参。错误的 `operation` 为
> `Directory.list`，`path` 独立持有原 path（条目级错误亦然）。检查按以下顺序，任一失败即返回 Err：
>
> 1. path 含 NUL 时返回 InvalidInput，不访问宿主。
> 2. maxEntries 为负时返回 InvalidInput，不访问宿主。
> 3. 打开、枚举目录或读取条目元信息失败时按便利文件读写的宿主原因表分类（入口不是目录的
>    ENOTDIR 为 NotFound；条目在调用中消失为 NotFound）；EINTR 自动重试，不产生 Interrupted。
>    宿主报告负的普通文件大小为 Other。条目数（不计 `.`、`..`）超过 maxEntries 时返回 LimitExceeded，
>    等于上限仍合法。
> 4. 任一条目名不是严格 UTF-8 时返回 InvalidEncoding。
>
> 结果无顺序保证，因此多个条目同时满足第 3、4 步的失败条件时，报告哪一个跨运行不确定。
> 关闭目录句柄遵循便利文件 API 的关闭规则。

Guide 02 的 `koven.io` 行同步把“目录待对应实施 Spec 落地”改为已由 `file.ko` 提供
Directory、DirectoryEntry、DirectoryEntryKind。

## 设计

1. **标准源**：`Directory`、`DirectoryEntry`、`DirectoryEntryKind` 放在 `koven/io/file.ko`，复用已授权
   file 源的句柄原语 `fileLoadedSize`／`fileLoadedByte`／`fileRelease`，不新增第二套源授权。
   输入检查、负码到 `IoError` 的映射、UTF-8 检验、名字复制和 entry 构造都在 Koven 侧完成。
2. **新原语** `directoryLoad(path: String, maxEntries: Int): Long`（`FileOperation::DirectoryLoad`），
   追加在 `stdinReadLine` 之后，既有标准符号编号不变。成功返回与 `fileLoad` 同布局的句柄
   `{ i64 size, ptr data }`，data 为打包字节：

   ```text
   记录 0 … 记录 n-1 | offset 0 … offset n-1（u32 LE） | n（u32 LE）
   记录 = kind u8（0 File、1 Directory、2 Symlink、3 Other）
          [仅 File：size 8 字节 LE] | 名字字节（不含 NUL）
   ```

   名字结束于下一记录的 offset，末记录结束于 offset 表起点。偏移表使 Koven 侧 Array 构造 lambda
   只需捕获 Long 句柄即可随机访问第 i 条（lambda 捕获另一 Array 是既有缺口 f，见下文）。
   负码：-1/-2/-3/-5 同 File 分类，-4 条目数超过上限，-6 分配失败（adapter Abort），-8 负的
   st_size（Other），-9 打包结果超过 Int.MAX_VALUE 字节（LimitExceeded，见“剩余不确定性”）。
3. **宿主 helper** `koven.directory.load`（`llvm/runtime/file/directory.rs`）：复制 C 路径 →
   `opendir`（EINTR 重试）→ 循环 `errno = 0; readdir`，跳过 `.`／`..` → 已收条目数等于上限时返回 -4，
   不再读取元信息 → `fstatat(dirfd, name, AT_SYMLINK_NOFOLLOW)`（EINTR 重试）按 `S_IFMT` 定 kind，
   只有普通文件写 size → 追加记录与偏移。readdir 返回 NULL 且 errno 非 0 按分类失败。任一失败先
   `closedir`（结果丢弃，保留操作错误）再释放缓冲；操作成功而 `closedir` 失败时返回关闭错误；
   `closedir` 不重试。`dirent`／`stat` 字段偏移取自宿主 `libc` 定义（`offset_of!`）。
4. **Koven 侧构造**：先逐条取名字检验 UTF-8，任一非法即释放句柄并返回 InvalidEncoding，此时尚未
   创建任何 entry；再用 `Array<DirectoryEntry>(count, { i -> ... })` 逐条复制名字并构造 entry，最后释放句柄。

## 非目标

- Guide 版本提升（v0.83）及 Guide 02/13/15 正文修改，待 #839 合入后在本分支续做。
- 以下既有原生缺口（调研实测，均与本实现无关，本片不修）：
  - a：索引元素的字段作为调用实参（如 `println(entries[1].name)`）在所有权检查报内部错误
    `invalid compilation-unit argument place`，不是结构化诊断。
  - b：`val s = entries[1].size` 报 `ownership analysis contains deferred codegen facts`。
  - c：可空标量字段上的 Elvis（`e.size ?: -1L`）报 UnsupportedNode。
  - d：对标准库成员调用直接用 `?`（`Directory.list(...)?`，同 `File.readBytes(...)?`）报 UnsupportedNode；
    经普通函数原样返回后再用 `?` 可以运行。
  - f：Array 构造 lambda 捕获另一 Array（`offsets[k]`）报 `invalid compilation-unit argument place`。
  验收用例因此只用 for-in 加 helper 函数读取 entry。
- 递归枚举、排序、目录句柄 owner 与流式枚举。

## 验收

| 项 | 证据 | 结果 |
|---|---|---|
| 四种 kind、size 只对普通文件、悬空链接不跟随、非递归、排除 `.`／`..`、上限等于条目数合法与超限 LimitExceeded、`maxEntries = 0` 的空目录、公开构造 | `lang-cli/tests/native_cli/io_directory.rs`（单文件 + 项目） | 实现前 L0148（红），实现后 macOS arm64 通过 |
| 300 条目越过宿主缓冲初始容量 | 同上 | macOS arm64 通过 |
| NUL、负上限先于宿主访问；不存在与非目录 NotFound；path 原样 | 同上 | macOS arm64 通过 |
| mode-000 目录 PermissionDenied（root 时跳过） | 同上 | macOS arm64 通过（非 root，实际执行） |
| 非 UTF-8 名字 InvalidEncoding（仅 Linux，APFS 不允许创建） | 同上 | 本机 macOS 不编译该用例，依赖 Linux CI |
| 用户源码调用 `directoryLoad` 报 L0164 | 同上 | 通过 |
| 原语登记、签名与 Kani 枚举 | `type_checking` 单测与 `borrow_result_kernel_kani.rs`（32 个原语；Kani 本机未运行） | `type_checking` 116 项通过 |
| 回归（#839 head 9d4e6c7d3 上，macOS arm64） | `cargo fmt --check`；clippy `-D warnings`（frontend、codegen、cli 全 target）；尺寸护栏；`lang-frontend` `type_checking` 116 项；`lang-std`；`lang-codegen --lib file` 49 项与 `verify_operation` 2 项；`kovenc` `standard_sources` 17 项；`native_cli io_` 23 项（`--test-threads=2`）；`check_docs` | 通过。`lang-codegen` 全量（4215 项）与 `lang-cli` 全量本机因负载过高未跑完，依赖 CI；默认并发下 io 用例曾因 10 秒启动超时失败，降并发后全部通过 |

## 剩余不确定性

- -9（打包结果超过 Int.MAX_VALUE 字节）需要约 800 万个条目才会触发，本片按 LimitExceeded 报告，
  未经用户单独确认，也没有原生用例。
- “条目在调用中消失”无法在测试中确定性复现，只由宿主分类覆盖，没有原生验证。
- glibc 2.33 之前不导出 `fstatat` 符号；ADR-0026 未规定 glibc 下限，CI 的 Ubuntu 26.04 满足。
