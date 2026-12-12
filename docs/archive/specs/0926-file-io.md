# SPEC-0926：koven.io.File 便利文件读写

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护 `koven.io.File`、文件原语或其宿主 helper 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 2（标准源授权）、4/5（native 读写） |
| 语言规范 | [Guide 13 便利文件读写](../../guide/13-program-runtime-standard-library.md#便利文件读写)（v0.75） |
| 启用账本 | [v0.75](../migrations/v0.75-enablement.md) |
| 路线图 | [L6](../../roadmap/by-stage.md#p4-文本与-io) |
| 前置 | [SPEC-0842](../../specs/active/0842-unbuffered-stdout.md)、[SPEC-0878](../../specs/active/0878-unbuffered-stderr.md) |

## 背景

Guide 13 定义了 `File.readBytes`、`readText`、`writeBytes`、`writeText`，但 `lang-std` 没有实现，
`import koven.io.File` 报 L0148。这是写真实命令行程序的最大缺口。v0.74 未规定错误分类，用户确认的
合同写入 Guide v0.75。`Directory.list` 不在本片范围。

## 设计

1. **标准源** `koven/io/file.ko` 声明 `public object File`。NUL 检查、负上限检查、分类码到 `IoError` 的映射，
   以及 readText 的 UTF-8 检验与复制都在 Koven 侧完成；宿主只交换句柄与负分类码（-1 NotFound、
   -2 PermissionDenied、-3 宿主 LimitExceeded、-4 内容超过 maxBytes、-5 Other）。
2. **五个宿主原语** `StandardPrimitiveKind::File(FileOperation)`，只授权给宿主加载的 file 源
   （该源同时获文本原语授权）：

   | 原语 | 签名 | 作用 |
   |---|---|---|
   | `fileLoad` | `(String, Int): Long` | 读满并返回正句柄，失败为负分类码 |
   | `fileLoadedSize` | `(Long): Int` | 已读字节数 |
   | `fileLoadedByte` | `(Long, Int): UByte` | 逐字节读取，越界 Abort |
   | `fileRelease` | `(Long): Int` | 释放句柄 |
   | `fileWrite` | `(String, Array<UByte>): Int` | 创建或截断后写满 |

   句柄是宿主指针，Koven `Int` 只有 32 位，因此用 `Long`。readBytes 以
   `Array<UByte>(size) { fileLoadedByte(handle, it) }` 构造结果后释放句柄；writeText 先复制为字节数组。
3. **SSA** 新增单一变体 `Operation::File(FileCall<LoanId, ValueId>)`（refine 层为 `ROp::File(FileCall<Slot, Slot>)`）；
   verifier 检查路径为 shared String loan、写入字节为 shared `Array<UByte>` loan、句柄为 i64、上限与索引为 Koven Int。
4. **runtime**（`llvm/runtime/file.rs`）：`load` 复制出 NUL 结尾路径后 `open(O_RDONLY|O_CLOEXEC)`，EINTR 重试；
   缓冲从 64 KiB（或 `maxBytes + 1` 中较小者）开始倍增，最多读 `maxBytes + 1` 字节以判定超限，不按上限一次性分配；
   成功时先 close 再交出 `{size, data}` 句柄。`write` 以 `O_WRONLY|O_CREAT|O_TRUNC|O_CLOEXEC`、0666 打开，复用
   stdout/stderr 的 write-all helper（新增 `StandardStream::Descriptor` 变体，描述符由参数传入），沿用其短写续写、
   EINTR 重试与 SIGPIPE/SIGXFSZ 处理。操作错误优先于 close 错误，close 不重试。
   路径复制、读缓冲、扩容与句柄块的分配失败返回内部码 -6，adapter 在 `fileLoad`/`fileWrite` 调用点按现行
   Abort 合同以 `allocation failed` 终止，不成为 IoError（独立审查指出的合同偏差，已修正）。

## 非目标

- `Directory.list`、`stdin.readLine` 与显式流 owner（close 幂等、drop 尽力清理）。
- 原子替换、fsync 与路径规范化；Windows 宿主。

## 验收

| 验收项 | 检查 | 结果 |
|---|---|---|
| 先红 | `cargo test -p lang-cli --test native_cli io_file` | 实现前 `UnsupportedNode`（标准源接入后） |
| 读写往返与边界 | `io_file::file_round_trip_limits_and_truncation_in_both_entries` | 单文件与项目入口：UTF-8 往返、上限等于长度成功、少一字节 LimitExceeded、截断覆盖、空文件 |
| 错误分类 | `io_file::file_errors_follow_the_classification_contract_in_both_entries` | NotFound（文件与父目录）、NUL 与负上限 InvalidInput、目录 Other、非法 UTF-8 InvalidEncoding，`path` 均为原路径 |
| 倍增路径 | `io_file::file_reads_grow_past_the_initial_buffer_in_both_entries` | 200 000 字节文件：上限相等成功、少一字节超限、`Int.MAX_VALUE` 上限只按需分配 |
| 权限 | `io_file::file_permission_denied_is_classified_in_both_entries` | 0000 文件为 PermissionDenied；进程能读该文件（root）时跳过 |
| 授权 | `io_file::user_sources_cannot_call_file_primitives`、`source_identity_tests` | 用户源调用文件原语报 L0164；同键用户源不获 file/文本原语授权 |
| 前端签名 | `file_primitive_signatures_exchange_only_scalars_and_borrowed_inputs`、Kani 签名证明扩展到 26 个原语 | 待补 |
| 回归 | 前端、codegen、CLI、clippy、conformance、check_docs | 待补 |
