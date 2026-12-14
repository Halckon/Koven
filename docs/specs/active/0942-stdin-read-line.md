# SPEC-0942：koven.io.stdin.readLine

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `koven.io.stdin`、`stdinReadLine` 原语或其宿主 helper 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（标准源授权）、4/5（native 读取） |
| 语言规范 | [Guide v0.82 标准流与便利文件](../../guide/13-program-runtime-standard-library.md#标准流与便利文件)，[启用账本](../../archive/migrations/v0.82-enablement.md) |
| 路线图 | [L6](../../roadmap/by-stage.md#p4-文本与-io) |
| 前置 | [SPEC-0926](../../archive/specs/0926-file-io.md) |

## 背景

Guide 13 已列出 `stdin.readLine(maxBytes: Int): Result<String?, IoError>`，并规定 EOF 前无字节为 null、
空行为空 String、LF／CRLF 去终止符、EOF 的剩余字节仍返回一行、上限按终止符之前的原始字节计。
但 `lang-std` 没有实现，`import koven.io.stdin` 报 L0148；错误归类也没有写明。

## 用户决定（2026-12-12）

错误归类按推荐方案，随 Guide v0.82 写入 Guide 13（v0.78–v0.81 先后由 SPEC-0938 #808、SPEC-0927 #828、SPEC-0930 #822、SPEC-0956 占用并合入）：

- maxBytes 为负报 InvalidInput，不读取 stdin。
- 终止符之前的原始字节超过 maxBytes 报 LimitExceeded，不返回截断行。
- 行内容不是严格 UTF-8 报 InvalidEncoding。
- 宿主读失败按 File 的 errno 表分类；无进展的 EINTR 自动重试，因此不产生 Interrupted。
- `operation` 为 `stdin.readLine`，`path` 为 null。
- 超额或编码错误后 stdin 读位置不恢复（Guide 13 原文）。

## 设计

1. **标准源**：`public object stdin` 放在 `koven/io/file.ko`。它复用 File 的句柄原语
   `fileLoadedSize`/`fileLoadedByte`/`fileRelease`，而这组原语只授权给 file 源；同处一源免去第二套源授权。
   输入检查、负码到 `IoError` 的映射、UTF-8 检验与复制都在 Koven 侧完成。
2. **新原语** `stdinReadLine(maxBytes: Int): Long`（`FileOperation::ReadLine`，追加在原语表末尾，
   既有标准符号编号不变）。成功返回与 `fileLoad` 同布局的句柄；负码：-1/-2/-3/-5 同 File 分类，
   -4 超过 maxBytes，-6 分配失败（adapter Abort），-7 EOF 前没有任何字节。
3. **宿主 helper** `koven.stdin.read_line`（`llvm/runtime/file/read_line.rs`）：无库缓冲，每次
   `read(0, &byte, 1)`，只消费到 LF，不预读下一行。缓冲最多 `maxBytes + 1` 字节，多出的一字节只能是
   随后遇 LF 时去除的 CR；否则立即判为超限，不再继续读取。EOF 前的孤立 CR 计入内容。

## 非目标

- `Directory.list`：`DirectoryEntry` 含 `size: Long?`，而“类带可空标量字段”的构造与读取在原生编译时
  报 UnsupportedNode（refine 范围的既有缺口，E3），本片不触及。
- 直接对标准库调用用 `?`（如 `stdin.readLine(n)?`）在原生编译时报 UnsupportedNode，与
  `File.readText(...)?` 同属既有 refine 缺口；经普通函数原样返回后再用 `?` 可以运行。
- 显式流 owner、stdin 缓冲与非阻塞读取。

## 验收

| 项 | 证据 | 结果 |
|---|---|---|
| LF／CRLF 去终止符、空行、行内孤立 CR、EOF 剩余字节成行、EOF 后为 null | `lang-cli/tests/native_cli/io_stdin.rs`（单文件 + 项目） | 实现前 L0148（红），实现后通过 |
| 空输入首次与再次读取都为 null | 同上 | 通过 |
| 上限只计终止符前字节（CRLF 的 CR 不计）；超限 LimitExceeded；EOF 前孤立 CR 计入；`maxBytes = 0` 读空行 | 同上 | 通过 |
| 负上限 InvalidInput 且不消费输入；非法 UTF-8 为 InvalidEncoding；错误 path 为 null | 同上 | 通过 |
| 原语登记、签名与 Kani 枚举 | `type_checking` 单测与 `borrow_result_kernel_kani.rs`（27 个原语；Kani 本机未运行） | 单测通过 |
| 回归（main 23b10a286 上） | fmt、clippy `-D warnings`、尺寸护栏、`lang-frontend`/`lang-codegen` 全量、`lang-cli` 全量（含 native_cli 391 项）、`check_docs` | 通过 |
| 合入 main（v0.78）并升 v0.79 后（已作废，v0.79 被 #828 先占用） | `check_docs`、check_docs 单测 41 项、conformance 门禁 181/182 程序 10/10 regression 0、`native_cli io_` 18 项 | 通过 |
| 合入 main（v0.79，含 SPEC-0927 net 原语）并升 v0.80 后 | `stdinReadLine` 改在 net 符号之后登记（既有编号不变，Kani tag 30，共 31 个原语）；clippy、`type_checking` 单测 116 项、`native_cli io_` 18 项、`check_docs` 及其单测 41 项、conformance 181/182 程序 10/10 regression 0 | 通过 |
| 合入 main（v0.81，SPEC-0956 已占）并改为 v0.82 后 | v0.81 快照清单摘要 ec1e8c50…；`type_checking` 单测 116 项、所有权内核单测 5 项、`check_docs` 及其单测、fmt 通过 | 通过；native 测试本机因首次启动扫描超时，依赖 CI |
