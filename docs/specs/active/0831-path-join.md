# SPEC-0831：标准 Path.join 词法拼接

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实现或验证 Path.join 时 · **唯一真源**：本次实施，语言合同以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4、5 |
| 前置 Spec | [SPEC-0591](0591-result-process-entry.md)、[SPEC-0746](0746-active-result-string-clone.md) |
| 路线图 | [L6](../../roadmap/by-stage.md#p4-文本与-io) |
| 语言规范 | [Guide 13](../../guide/13-program-runtime-standard-library.md#pathjoin-词法拼接) |

## 实施

`crates/lang-std/koven/io/path.ko` 是经公共 driver 加载的 `koven.io` 标准源。
它负责公开 Path、IoError、IoErrorKind 的实现。可信文本原语由实际宿主 SourceId 授权，
逻辑路径碰撞使用现行标准源封闭授权规则。Path 的两个字节原语按宿主 SourceId 和既有
ExternalSymbolId 解析，同包普通声明仍按各自的文件和包绑定解析。词法算法扫描 UTF-8 字节，
以宽整数预检长度，再由已有 String 拼接路径构造独立结果。Err 保存错误输入的独立副本。

## 验收

- 固定 Linux 的目标原探针 `z07_io_path_join` 在开发前双入口首报 L0148。
- 同一候选的单文件和项目布局原样运行 z07，要求退出 0、stdout 八字节、stderr 为空。
- 公开对照核验错误类别、操作、原路径、NUL 的优先级、点段、反斜杠和 UTF-8。
  长度加法使用有界临界值对照。同路径用户源保持原文本准入。两宿主的同包项目回放
  同时验证普通函数保留原行为和合法 Path.join 输出。
- macOS 和固定 Linux 的同树候选通过原 z07 两入口，输出与原先登记的目标逐字节相符。
  独立 macOS 的标准源、Path、Text、Result 进程入口与标准资产共 60 项通过。使用生产
  长度加法进行了 6 项定值边界验收。实际超 2 GiB 字符串与正式 Linux sanitizer 待验。
